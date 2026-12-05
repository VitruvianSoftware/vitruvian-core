// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import Darwin
import Foundation
import Testing
@testable import VitruvianSpeakerCore

// The AI voice's kept clips (`SpokenClipStore`): each announcement's audio
// as received and as rendered, its record and playback timeline, trimming
// to the newest 20, and "That one sounded wrong". Everything runs in
// scratch folders; nothing plays or reaches a server.

private func scratch() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("clips-\(UUID().uuidString.prefix(8))", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// A clock that moves only when told to.
private final class ManualClock: @unchecked Sendable {
    private let lock = NSLock()
    private var time: Date
    init(_ start: Date) { time = start }
    var now: Date { lock.withLock { time } }
    func advance(_ seconds: TimeInterval) { lock.withLock { time += seconds } }
    var clock: AIVoiceClock {
        AIVoiceClock(now: { self.now }, sleep: { seconds in
            self.advance(seconds)
            await Task.yield()
        })
    }
}

/// Plays each piece "at once": it tells the observer the buffer was heard
/// and what it rendered, `secondsPerPiece` of clock later.
private final class ObservedPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var observer: PlaybackObserving?
    private var _pieces: [Data] = []
    let clock: ManualClock
    let secondsPerPiece: TimeInterval
    var pieces: [Data] { lock.withLock { _pieces } }
    init(clock: ManualClock, secondsPerPiece: TimeInterval) {
        self.clock = clock
        self.secondsPerPiece = secondsPerPiece
    }
    func observe(_ observer: PlaybackObserving) { lock.withLock { self.observer = observer } }
    func enqueue(_ pcm: Data) throws {
        lock.withLock { _pieces.append(pcm) }
        clock.advance(secondsPerPiece)
        let o = lock.withLock { observer }
        o?.rendered(pcm)
        o?.bufferPlayed(frames: pcm.count / AIVoiceAudio.bytesPerSample)
    }
    func finish() async throws {}
    func stop() {}
}

private struct Streamer: AIVoiceStreaming {
    let pieces: [Data]
    var failing: Error?
    func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        let pieces = pieces, failing = failing
        return AIVoiceAudioStream(AsyncThrowingStream { c in
            for p in pieces { c.yield(p) }
            if let failing { c.finish(throwing: failing) } else { c.finish() }
        })
    }
}

private struct ModelsServer: AIVoiceHTTP {
    var loaded: [AIVoiceModel]
    func send(_ request: URLRequest) async throws -> (Data, Int) {
        (try JSONSerialization.data(withJSONObject: ["object": "list", "data": loaded.map { ["id": $0.id] }]), 200)
    }
}

private final class NoLaunch: AIVoiceLaunching, @unchecked Sendable {
    func launchSupervisor(arguments: [String]) throws {}
}

private func liveRuntime(_ root: URL) throws -> (AIVoiceRuntime, LiveLock) {
    let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
    let held = try LiveLock.hold(at: layout.supervisorLock)
    let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date())
    try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
    return (AIVoiceRuntime(layout: layout, supported: true, http: ModelsServer(loaded: [.stock]),
                           launcher: NoLaunch(), home: root, environment: [:]), held)
}

private func tone(_ samples: Int, value: Int16 = 1000) -> Data {
    var d = Data(count: samples * 2)
    d.withUnsafeMutableBytes { raw in
        for i in 0..<samples { raw.storeBytes(of: value.littleEndian, toByteOffset: i * 2, as: Int16.self) }
    }
    return d
}

private func le32(_ d: Data, _ at: Int) -> Int {
    Int(d[at]) | Int(d[at + 1]) << 8 | Int(d[at + 2]) << 16 | Int(d[at + 3]) << 24
}

private func le16(_ d: Data, _ at: Int) -> Int { Int(d[at]) | Int(d[at + 1]) << 8 }

/// One recorded clip, written.
private func record(_ store: SpokenClipStore, clock: ManualClock, text: String = "Hello there.",
                    outcome: SpokenClipRecord.Outcome = .finished) -> String {
    let r = store.begin(text: text, voiceID: "aiden", voiceName: "Aiden", model: "m", source: "Test", clock: clock.clock)
    r.received(tone(240))
    r.finish(outcome)
    clock.advance(1)
    return r.id
}

@Suite struct SpokenClipStoreTests {
    let start = Date(timeIntervalSince1970: 1_796_453_000)

    @Test func aFinishedClipIsThreeFilesWithTrueWavHeaders() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let r = store.begin(text: "Exactly this.", voiceID: "narrator-1", voiceName: "Narrator", model: "qwen-4bit",
                            source: "Claude Code", clock: clock.clock)
        r.received(tone(24_000))   // 1 s from the server
        r.received(tone(12_000))   // and half a second more
        r.rendered(tone(48_000))   // 2 s rendered: silence where it ran short
        r.firstAudio(after: 0.4, serverRate: 4.9)
        r.paused()
        clock.advance(3)
        r.finish(.finished)

        let folder = root.appendingPathComponent(r.id)
        let received = try Data(contentsOf: folder.appendingPathComponent("received.wav"))
        let output = try Data(contentsOf: folder.appendingPathComponent("output.wav"))
        for (wav, samples) in [(received, 36_000), (output, 48_000)] {
            #expect(wav.prefix(4) == Data("RIFF".utf8))
            #expect(wav.subdata(in: 8..<12) == Data("WAVE".utf8))
            #expect(le16(wav, 22) == 1, "mono")
            #expect(le32(wav, 24) == 24_000, "24 kHz")
            #expect(le16(wav, 34) == 16, "16-bit")
            #expect(le32(wav, 40) == samples * 2, "data size")
            #expect(le32(wav, 4) == 36 + samples * 2, "RIFF size")
            #expect(wav.count == 44 + samples * 2)
        }

        let json = try #require(JSONSerialization.jsonObject(
            with: Data(contentsOf: folder.appendingPathComponent("clip.json"))) as? [String: Any])
        for key in ["id", "text", "voice_id", "voice_name", "model", "source", "started", "first_audio_seconds",
                    "server_rate", "received_seconds", "rendered_seconds", "done_after_seconds", "pauses",
                    "outcome", "timeline"] {
            #expect(json[key] != nil, "clip.json has \(key)")
        }
        #expect(json["text"] as? String == "Exactly this.")
        #expect(json["source"] as? String == "Claude Code")
        #expect(json["model"] as? String == "qwen-4bit")
        #expect(json["outcome"] as? String == "finished")
        #expect(json["received_seconds"] as? Double == 1.5)
        #expect(json["rendered_seconds"] as? Double == 2)
        #expect(json["done_after_seconds"] as? Double == 3)
        #expect(json["pauses"] as? Int == 1)
        #expect(json["flagged_at"] == nil)
    }

    @Test func onlyTheNewestTwentyAreKeptAndFlaggedOnesAreNeverTrimmed() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let first = record(store, clock: clock, text: "the first")
        guard case .flagged = try store.flagNewest(now: clock.now) else { Issue.record("not flagged"); return }
        var ids: [String] = []
        for i in 0..<25 { ids.append(record(store, clock: clock, text: "clip \(i)")) }
        #expect(store.list().map(\.id) == Array(ids.suffix(20)))
        #expect(store.flagged().map(\.id) == [first], "the flagged one outlives the trimming")
        #expect(store.flagged().first?.text == "the first")
    }

    @Test func aWriteFailureIsLoggedAndNeverThrown() throws {
        let root = try scratch()
        // The clips folder's place is taken by a file: nothing can be written.
        let blocked = root.appendingPathComponent("spoken-clips")
        try Data("x".utf8).write(to: blocked)
        let logged = EventLog()
        let store = SpokenClipStore(root: blocked, log: { logged.add($0) })
        let clock = ManualClock(start)
        let r = store.begin(text: "x", voiceID: "aiden", voiceName: "Aiden", model: nil, source: nil, clock: clock.clock)
        r.received(tone(10))
        r.finish(.finished)  // does not throw
        r.finish(.failed)    // and writes once
        #expect(logged.events.count == 1)
        #expect(logged.events.first?.contains("could not keep the spoken clip") == true)
        #expect(store.list().isEmpty)
    }

    @Test func flaggingTakesTheNewestOnceAndSaysWhenThereIsNone() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        #expect(try store.flagNewest(now: clock.now) == .nothing)
        #expect(!store.hasClips)
        _ = record(store, clock: clock, text: "older")
        let newest = record(store, clock: clock, text: "newest")
        #expect(store.hasClips)
        let flaggedAt = clock.now
        guard case .flagged(let r, let folder) = try store.flagNewest(now: flaggedAt) else {
            Issue.record("not flagged"); return
        }
        #expect(r.id == newest)
        #expect(r.flaggedAt == flaggedAt)
        #expect(folder.deletingLastPathComponent().lastPathComponent == "flagged")
        for name in ["clip.json", "received.wav", "output.wav"] {
            #expect(FileManager.default.fileExists(atPath: folder.appendingPathComponent(name).path))
        }
        #expect(store.list().map(\.text) == ["older"], "moved out of the trimmed set")
        // Pressed again, it does not flag the one before.
        guard case .alreadyFlagged(let again, _) = try store.flagNewest(now: clock.now) else {
            Issue.record("flagged the older one"); return
        }
        #expect(again.id == newest)
        #expect(store.list().map(\.text) == ["older"])
        // A newer announcement is flagged as the newest.
        let later = record(store, clock: clock, text: "later")
        guard case .flagged(let third, _) = try store.flagNewest(now: clock.now) else { Issue.record("not flagged"); return }
        #expect(third.id == later)
    }

    @Test func theCommandLineFlagFlagsAndSaysSo() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        #expect(AIVoiceCommand.parse(["--sounded-wrong"]) == .success(.soundedWrong))
        guard case .failure = AIVoiceCommand.parse(["--sounded-wrong", "x"]) else { Issue.record("took an argument"); return }
        let none = AIVoiceCommands.soundedWrong(clips: store)
        #expect(none.exitCode != 0)
        #expect(none.stderr.joined().contains("No AI-voice announcement has been recorded yet"))
        let clock = ManualClock(start)
        _ = record(store, clock: clock)
        let out = AIVoiceCommands.soundedWrong(clips: store)
        #expect(out.exitCode == 0)
        #expect(out.stdout.joined().contains("Flagged the last AI-voice announcement"))
        #expect(store.flagged().count == 1)
        #expect(AIVoiceCommand.usageLines.contains("--sounded-wrong"))
    }
}

@Suite struct SpokenClipRecordingTests {
    let start = Date(timeIntervalSince1970: 1_796_453_000)

    @Test func playbackRecordsWhatCameInAndATimelineOnTheClock() async throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        // Each 0.1 s piece takes 2 s to be heard: a stretched playback.
        let player = ObservedPlayer(clock: clock, secondsPerPiece: 2)
        let recorder = store.begin(text: "Stretched.", voiceID: "aiden", voiceName: "Aiden", model: "m",
                                   source: "Claude Code", clock: clock.clock)
        let pieces = [tone(2_400), Data([1]), tone(2_400).dropFirst(1), tone(2_400)]
        try await AIVoiceSpeaker.play(
            AIVoiceAudioStream(AsyncThrowingStream { c in for p in pieces { c.yield(Data(p)) }; c.finish() }),
            makePlayer: { player }, text: "Stretched.", started: { _ in }, log: { _ in },
            pacing: .fixedPrebuffer, clock: clock.clock, recorder: recorder)
        recorder.finish(.finished)
        let saved = try #require(store.list().first)
        #expect(saved.receivedSeconds == 0.3, "every byte as received")
        #expect(saved.renderedSeconds == 0.3)
        #expect(saved.firstAudioSeconds != nil)
        // The timeline shows audio heard far slower than the clock.
        let last = try #require(saved.timeline.last)
        #expect(abs(last.audio - 0.3) < 1e-9)
        #expect(last.at >= 2 * Double(saved.timeline.count) - 1e-9)
        #expect(saved.timeline.map(\.audio) == saved.timeline.map(\.audio).sorted())
        let raw = try Data(contentsOf: root.appendingPathComponent(saved.id).appendingPathComponent("received.wav"))
        #expect(raw.dropFirst(44) == pieces.reduce(Data(), { $0 + Data($1) }))
    }

    @Test func speakingKeepsAClipWithTheSourceAndOutcome() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root)
        defer { held.release() }
        let clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
        let clock = ManualClock(start)
        let player = ObservedPlayer(clock: clock, secondsPerPiece: 0.1)
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: Streamer(pieces: [tone(12_000), tone(12_000)]), makePlayer: { player },
            log: { _ in }, clips: clips)
        try await SpokenClipContext.$source.withValue("Courier") {
            try await speaker.speak("Hello there.", voiceID: "aiden") { _ in }
        }
        let saved = try #require(clips.list().first)
        #expect(saved.text == "Hello there.")
        #expect(saved.source == "Courier")
        #expect(saved.voiceID == "aiden")
        #expect(saved.model == AIVoiceModel.stock.id)
        #expect(saved.outcome == .finished)
        #expect(saved.receivedSeconds == 1)
        #expect(!saved.timeline.isEmpty)
    }

    @Test func aBrokenStreamIsKeptAsInterrupted() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root)
        defer { held.release() }
        let clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
        let clock = ManualClock(start)
        let speaker = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: Streamer(pieces: [tone(12_000)], failing: AIVoiceError.server("gone")),
            makePlayer: { ObservedPlayer(clock: clock, secondsPerPiece: 0.1) },
            pacing: .fixedPrebuffer, log: { _ in }, clips: clips)
        await #expect(throws: AIVoiceError.self) { try await speaker.speak("Hi.", voiceID: "aiden") { _ in } }
        let saved = try #require(clips.list().first)
        #expect(saved.outcome == .interrupted)
        #expect(saved.message?.contains("gone") == true)
    }

    @Test func aTimeOutIsKeptAsTimedOut() {
        #expect(AIVoiceSpeaker.outcome(of: .timedOut, playing: true) == .timedOut)
        #expect(AIVoiceSpeaker.outcome(of: .interrupted("x"), playing: true) == .interrupted)
        #expect(AIVoiceSpeaker.outcome(of: .server("x"), playing: false) == .failed)
        #expect(AIVoiceSpeaker.outcome(of: .server("x"), playing: true) == .interrupted)
    }

    @Test func theProfileKeepsClipsInItsOwnDataFolder() throws {
        let data = try scratch()
        let profile = VitruvianSpeakerProfile.extension(dataFolder: data, toolFolder: nil)
        #expect(SpokenClipStore(profile: profile).root == data.appendingPathComponent("spoken-clips", isDirectory: true))
        #expect(AIVoiceSpeaker(profile: profile).clips?.root == data.appendingPathComponent("spoken-clips", isDirectory: true))
    }
}
