//! Temporary (branch ci/fade-proof, never merged): the crossfade of the real `Player` on the real
//! audio output, driven the way the app drives it. A case PLAYS when the position keeps moving.
use player::{Player, PlayerEvent};
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;

fn tone(path: &Path, hz: f64, secs: f64) {
    let frames = (secs * RATE as f64) as u32;
    let bytes = frames * 4;
    let mut d = Vec::with_capacity(bytes as usize + 44);
    d.extend_from_slice(b"RIFF");
    d.extend_from_slice(&(bytes + 36).to_le_bytes());
    d.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    d.extend_from_slice(&RATE.to_le_bytes());
    d.extend_from_slice(&(RATE * 4).to_le_bytes());
    d.extend_from_slice(b"\x04\0\x10\0data");
    d.extend_from_slice(&bytes.to_le_bytes());
    for i in 0..frames {
        let v = ((std::f64::consts::TAU * hz * i as f64 / RATE as f64).sin() * 6000.0) as i16;
        d.extend_from_slice(&v.to_le_bytes());
        d.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, d).unwrap();
}

#[derive(Clone, Copy, PartialEq)]
enum Act {
    None,
    Pause,
    Skip,
    Seek,
    SkipBefore,
    QueueEdit,
    RepeatOne,
    DeadNext,
    Off,
}

struct Case {
    name: &'static str,
    fade: f64,
    a: &'static str,
    b: &'static str,
    act: Act,
    watch: f64,
}

const LEN: f64 = 40.0;

fn case(c: &Case, dir: &str, url: &str, lead: f64) -> bool {
    let src = |s: &str| match s.strip_prefix("http:") {
        Some(f) => format!("{url}/{f}.wav"),
        None => format!("{dir}/{s}.wav"),
    };
    let mut p = Player::new(&format!("{dir}/cache")).unwrap();
    let mut rx = p.take_events().unwrap();
    if let Ok(ao) = std::env::var("FADE_AO") {
        p.raw_mpv().set_property("ao", ao.as_str()).unwrap();
    }
    p.set_volume(40).unwrap();
    p.set_crossfade((c.act != Act::Off).then_some(c.fade));
    p.set_loop_file(c.act == Act::RepeatOne).unwrap();
    let start = LEN - c.fade - lead;
    p.load(&src(c.a), &HashMap::new(), None, Some(start), false).unwrap();
    p.play().unwrap();
    let t0 = Instant::now();
    while p.clock().map_or(true, |x| x < start + 0.3) && t0.elapsed().as_secs_f64() < 15.0 {
        std::thread::sleep(Duration::from_millis(50));
    }
    let next = if c.act == Act::DeadNext { format!("{dir}/none.wav") } else { src(c.b) };
    p.enqueue(&next).unwrap();
    let ao = p.raw_mpv().get_property::<String>("current-ao").unwrap_or_default();
    // Everything below counts from the moment that matters: the start of the fade, or (cases
    // without one) 1.5 s from here.
    let before = matches!(c.act, Act::SkipBefore | Act::QueueEdit);
    let began = Instant::now();
    let (mut zero, mut acted, mut log) = (None::<Instant>, false, Vec::<String>::new());
    let (mut last, mut last_move, mut moved, mut stop_at) = (p.clock().unwrap_or(-1.0), Instant::now(), 0.0, None);
    let mut ended = 0;
    loop {
        std::thread::sleep(Duration::from_millis(100));
        while let Ok(e) = rx.try_recv() {
            let at = zero.map_or(0.0, |z| z.elapsed().as_secs_f64());
            match e {
                PlayerEvent::TrackEnded => {
                    ended += 1;
                    log.push(format!("next@{at:.1}"));
                    if zero.is_none() {
                        zero = Some(Instant::now());
                        (moved, last_move) = (0.0, Instant::now());
                    }
                    // The app primes the song after the next one here.
                    if ended <= 2 {
                        p.enqueue(&src(if ended == 1 { "c" } else { "a" })).unwrap();
                    }
                }
                PlayerEvent::Playing(b) => log.push(format!("playing={b}@{at:.1}")),
                PlayerEvent::Looped => log.push(format!("looped@{at:.1}")),
                PlayerEvent::TrackFailed(m) => log.push(format!("FAILED {m}@{at:.1}")),
                PlayerEvent::LookaheadFailed(_) => log.push(format!("next failed@{at:.1}")),
                PlayerEvent::AudioDeviceLost => log.push(format!("DEVICE LOST@{at:.1}")),
                _ => {}
            }
        }
        if zero.is_none() && (before || matches!(c.act, Act::DeadNext | Act::RepeatOne)) && began.elapsed().as_secs_f64() > 1.5 {
            zero = Some(Instant::now());
            (moved, last_move) = (0.0, Instant::now());
        }
        let Some(z) = zero else {
            if began.elapsed().as_secs_f64() > lead + c.fade + 20.0 {
                log.push("NO FADE".into());
                break;
            }
            continue;
        };
        let t = z.elapsed().as_secs_f64();
        let mid = if before { 0.0 } else { (c.fade / 2.0).min(2.0) };
        if !acted && t >= mid {
            acted = true;
            match c.act {
                Act::Pause => {
                    p.pause().unwrap();
                    std::thread::sleep(Duration::from_millis(1000));
                    p.play().unwrap();
                    last_move = Instant::now();
                }
                Act::Skip | Act::SkipBefore => {
                    p.clear_playlist().unwrap();
                    p.load(&src("c"), &HashMap::new(), None, None, false).unwrap();
                    p.play().unwrap();
                }
                Act::Seek => p.seek(15.0).unwrap(),
                Act::QueueEdit => p.clear_playlist().unwrap(),
                _ => {}
            }
        }
        let pos = p.clock().unwrap_or(-1.0);
        let d = pos - last;
        if d > 0.01 {
            if d < 1.0 {
                moved += d;
            }
            last_move = Instant::now();
        } else if stop_at.is_none() && last_move.elapsed().as_secs_f64() > 1.5 {
            stop_at = Some(t - last_move.elapsed().as_secs_f64());
        }
        last = pos;
        if t > c.watch {
            break;
        }
    }
    let ok = stop_at.is_none() && moved > c.watch * 0.6;
    let mut again = String::new();
    if !ok {
        let _ = p.pause();
        std::thread::sleep(Duration::from_millis(300));
        let _ = p.play();
        std::thread::sleep(Duration::from_millis(500));
        let x = p.clock().unwrap_or(-1.0);
        std::thread::sleep(Duration::from_millis(2000));
        again = format!(" pause+play_helps={}", p.clock().unwrap_or(-1.0) - x > 1.0);
    }
    println!(
        "FADE_CASE {:<22} {} ao={ao} watched={:.0}s moved={moved:.1}s stopped_after={} [{}]{again}",
        c.name,
        if ok { "PLAYS" } else { "STOPS" },
        c.watch,
        stop_at.map_or("-".into(), |s: f64| format!("{s:.1}s")),
        log.join(" "),
    );
    let _ = p.stop();
    std::thread::sleep(Duration::from_millis(500));
    ok
}

pub fn run(dir: &str) {
    let _ = std::fs::create_dir_all(format!("{dir}/cache"));
    for (n, hz, s) in [("a", 440.0, LEN), ("b", 660.0, LEN), ("c", 880.0, LEN), ("short", 550.0, 5.0)] {
        tone(Path::new(&format!("{dir}/{n}.wav")), hz, s);
    }
    let url = std::env::var("FADE_URL").unwrap_or_default();
    let only = std::env::var("FADE_ONLY").unwrap_or_default();
    let lead = std::env::var("FADE_LEAD").ok().and_then(|v| v.parse().ok()).unwrap_or(3.0);
    let c = |name, fade, a, b, act, watch| Case { name, fade, a, b, act, watch };
    let cases = [
        c("crossfade-off", 4.0, "a", "b", Act::Off, 8.0),
        c("natural-4s", 4.0, "a", "b", Act::None, 10.0),
        c("natural-12s", 12.0, "a", "b", Act::None, 18.0),
        c("next-shorter-than-fade", 12.0, "a", "short", Act::None, 14.0),
        c("pause-in-fade", 4.0, "a", "b", Act::Pause, 9.0),
        c("skip-in-fade", 4.0, "a", "b", Act::Skip, 9.0),
        c("seek-in-fade", 4.0, "a", "b", Act::Seek, 9.0),
        c("skip-before-fade", 4.0, "a", "b", Act::SkipBefore, 6.0),
        c("queue-edit-before-fade", 8.0, "a", "b", Act::QueueEdit, 6.0),
        c("repeat-one", 4.0, "a", "b", Act::RepeatOne, 12.0),
        c("next-song-dead", 4.0, "a", "b", Act::DeadNext, 4.0),
        c("file-to-stream", 4.0, "a", "http:b", Act::None, 10.0),
        c("stream-to-file", 4.0, "http:a", "b", Act::None, 10.0),
        c("stream-to-stream", 4.0, "http:a", "http:b", Act::None, 10.0),
    ];
    let mut stops = 0;
    for x in cases.iter().filter(|x| only.is_empty() || only.split(',').any(|o| o == x.name)) {
        if (x.a.starts_with("http:") || x.b.starts_with("http:")) && url.is_empty() {
            continue;
        }
        stops += !case(x, dir, &url, lead) as u32;
    }
    println!("FADE_DONE stops={stops}");
}

/// # Safety
/// `dir` is a NUL-terminated string.
#[no_mangle]
pub unsafe extern "C" fn spike_fade(dir: *const std::ffi::c_char) {
    run(std::ffi::CStr::from_ptr(dir).to_str().unwrap());
}
