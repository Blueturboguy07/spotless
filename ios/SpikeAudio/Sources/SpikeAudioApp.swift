import AVFoundation
import SwiftUI
import UIKit

// Temporary (branch ci/fade-proof, never merged): host for spike-audio/src/fade.rs.
func emit(_ line: String) { print(line); fflush(stdout) }

/// The repair as it stands in PlaybackBridge.swift.
enum SessionGuard {
    static func install() {
        let sel = NSSelectorFromString("setActive:withOptions:error:")
        guard let method = class_getInstanceMethod(AVAudioSession.self, sel) else { return }
        typealias SetActive = @convention(c) (AVAudioSession, Selector, Bool, UInt, UnsafeMutableRawPointer?) -> Bool
        let original = unsafeBitCast(method_getImplementation(method), to: SetActive.self)
        let block: @convention(block) (AVAudioSession, Bool, UInt, UnsafeMutableRawPointer?) -> Bool = { session, on, options, error in
            on ? original(session, sel, on, options, error) : true
        }
        method_setImplementation(method, imp_implementationWithBlock(block))
    }
}

/// No mpv: does switching the session off stop a sound that this app plays?
func plainCheck() {
    let engine = AVAudioEngine()
    var frames = 0
    let fmt = engine.outputNode.inputFormat(forBus: 0)
    let node = AVAudioSourceNode { _, _, n, _ in frames += Int(n); return noErr }
    engine.attach(node); engine.connect(node, to: engine.mainMixerNode, format: fmt)
    do { try engine.start() } catch { emit("FADE_PLAIN engine: \(error)"); return }
    Thread.sleep(forTimeInterval: 1)
    let a = frames; Thread.sleep(forTimeInterval: 1); let b = frames
    var err = "none"
    do { try AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) } catch { err = "\((error as NSError).code)" }
    Thread.sleep(forTimeInterval: 0.5)
    let c = frames; Thread.sleep(forTimeInterval: 1); let d = frames
    emit("FADE_PLAIN rate=\(fmt.sampleRate) frames/s before=\(b - a) after=\(d - c) error=\(err) running=\(engine.isRunning)")
    engine.stop()
    try? AVAudioSession.sharedInstance().setActive(true)
}

@main
struct SpikeAudioApp: App {
    @State private var started = false
    var body: some Scene {
        WindowGroup { Text("fade").onAppear { if !started { started = true; start() } } }
    }

    func start() {
        let env = ProcessInfo.processInfo.environment
        let nc = NotificationCenter.default
        nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in emit("FADE_STATE background") }
        nc.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in emit("FADE_STATE foreground") }
        nc.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: nil) { n in emit("FADE_INTERRUPTION \(n.userInfo ?? [:])") }
        nc.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: nil) { n in emit("FADE_ROUTE reason=\(n.userInfo?[AVAudioSessionRouteChangeReasonKey] ?? "?")") }
        if env["FADE_GUARD"] == "1" { SessionGuard.install() }
        emit("FADE_START guard=\(env["FADE_GUARD"] ?? "0") iOS \(UIDevice.current.systemVersion)")
        let s = AVAudioSession.sharedInstance()
        do {
            try s.setCategory(.playback, mode: .default, policy: .longFormAudio)
            try s.setActive(true)
            emit("FADE_SESSION ok route=\(s.currentRoute.outputs.map(\.portType.rawValue))")
        } catch { emit("FADE_SESSION error \(error)") }
        let dir = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].appendingPathComponent("fade").path
        DispatchQueue.global(qos: .userInitiated).async {
            if env["FADE_PLAIN"] == "1" { plainCheck() }
            spike_fade(dir)
        }
    }
}
