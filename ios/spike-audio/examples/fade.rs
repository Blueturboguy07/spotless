fn main() {
    spike_audio::fade::run(&std::env::args().nth(1).unwrap());
    std::process::exit(0);
}
