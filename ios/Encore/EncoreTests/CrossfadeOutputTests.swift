import Libmpv
import XCTest
@testable import Encore

/// A crossfade plays two songs on two mpv outputs, and mpv closes the first when the fade is over.
/// The second song has to play on. (It stopped: PlaybackBridge.keepSessionActive.)
final class CrossfadeOutputTests: XCTestCase {
    @MainActor func testTheNextSongPlaysOnWhenTheFadeIsOver() async throws {
        PlaybackBridge.configureSession()
        let wav = FileManager.default.temporaryDirectory.appendingPathComponent("silence-\(UUID().uuidString).wav")
        try silence(seconds: 20).write(to: wav)
        defer { try? FileManager.default.removeItem(at: wav) }
        let old = try play(wav), next = try play(wav)
        defer { mpv_terminate_destroy(old); mpv_terminate_destroy(next) }
        try await waitFor("both songs play") { self.position(old) > 0.3 && self.position(next) > 0.3 }

        XCTAssertEqual(mpv_command_string(old, "stop"), 0)
        try await waitFor("the old song's output is closed") { self.string(old, "current-ao") == nil }
        let at = position(next)
        try await Task.sleep(for: .seconds(2))
        XCTAssertGreaterThan(position(next), at + 1, "the next song stopped with the old one")
    }

    private func play(_ file: URL) throws -> OpaquePointer {
        let mpv = try XCTUnwrap(mpv_create())
        for (key, value) in [("vid", "no"), ("ao", "audiounit"), ("audio-exclusive", "yes"), ("idle", "yes")] {
            XCTAssertEqual(mpv_set_option_string(mpv, key, value), 0, key)
        }
        XCTAssertEqual(mpv_initialize(mpv), 0)
        XCTAssertEqual(mpv_command_string(mpv, "loadfile \"\(file.path)\""), 0)
        return mpv
    }

    private func string(_ mpv: OpaquePointer, _ key: String) -> String? {
        guard let c = mpv_get_property_string(mpv, key) else { return nil }
        defer { mpv_free(c) }
        return String(cString: c)
    }

    private func position(_ mpv: OpaquePointer) -> Double { string(mpv, "time-pos").flatMap(Double.init) ?? -1 }

    @MainActor private func waitFor(_ what: String, _ ready: () -> Bool) async throws {
        for _ in 0..<200 where !ready() { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertTrue(ready(), what)
    }

    /// 16-bit stereo at 48 kHz.
    private func silence(seconds: Int) -> Data {
        let bytes = UInt32(seconds * 48_000 * 4)
        var wav = Data("RIFF".utf8)
        func add<T: FixedWidthInteger>(_ v: T) { withUnsafeBytes(of: v.littleEndian) { wav.append(contentsOf: $0) } }
        add(bytes + 36)
        wav.append(contentsOf: "WAVEfmt ".utf8)
        add(UInt32(16)); add(UInt16(1)); add(UInt16(2)); add(UInt32(48_000)); add(UInt32(192_000)); add(UInt16(4)); add(UInt16(16))
        wav.append(contentsOf: "data".utf8)
        add(bytes)
        wav.append(Data(count: Int(bytes)))
        return wav
    }
}
