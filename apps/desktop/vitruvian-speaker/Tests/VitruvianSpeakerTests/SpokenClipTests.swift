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

import AVFoundation
import Darwin
import Foundation
import Testing
@testable import VitruvianSpeakerCore

// The AI voice's kept clips (`SpokenClipStore`): a record from the first
// moment of every attempt, the audio as received, the playback timeline,
// ordering by sequence, atomic saves, trimming and sweeping, flagging
// (also while playing), permissions and the setting. Everything runs in
// scratch folders; nothing plays or reaches a server.

private func scratch() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("clips-\(UUID().uuidString.prefix(8))", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// A clock that moves only when told to, either way.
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
    /// The same time, but a sleep does not move it: it ends once something
    /// else has (here the stand-in server and player). So a speaker's
    /// first-audio wait and speech time limit pass only as the test's audio
    /// plays, never because a busy Mac ran the test slowly. Short polls
    /// still pass in real time. A stand-in stream that stalls and never
    /// ends would leave the speaker waiting until the target's timeout, so
    /// every stream here ends.
    var standing: AIVoiceClock {
        AIVoiceClock(now: { self.now }, sleep: { seconds in
            if seconds <= 0.1 {
                try await Task.sleep(for: .seconds(max(0, seconds)))
                return
            }
            let until = self.now.addingTimeInterval(seconds)
            while self.now < until { try await Task.sleep(for: .milliseconds(5)) }
        })
    }
}

/// Plays each piece "at once": the observer hears the buffer played
/// `secondsPerPiece` of clock later.
private final class ObservedPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var observer: PlaybackObserving?
    let clock: ManualClock
    let secondsPerPiece: TimeInterval
    init(clock: ManualClock, secondsPerPiece: TimeInterval) {
        self.clock = clock
        self.secondsPerPiece = secondsPerPiece
    }
    func observe(_ observer: PlaybackObserving) { lock.withLock { self.observer = observer } }
    func enqueue(_ pcm: Data) throws {
        clock.advance(secondsPerPiece)
        lock.withLock { observer }?.bufferPlayed(frames: pcm.count / AIVoiceAudio.bytesPerSample)
    }
    func finish() async throws {}
    func stop() {}
}

private struct Streamer: AIVoiceStreaming {
    let pieces: [Data]
    var failing: Error?
    /// When set, each piece takes `secondsPerPiece` of this clock to come,
    /// as a server's do, as it is read; otherwise all are there at once. On
    /// a clock that stands still, pieces that took no time at all would make
    /// the server infinitely fast, a rate the clip cannot be saved with.
    var clock: ManualClock?
    var secondsPerPiece: TimeInterval = 0.05

    /// The same pieces, each taking time on `clock` to come.
    func on(_ clock: ManualClock) -> Streamer {
        var timed = self
        timed.clock = clock
        return timed
    }

    func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        let pieces = pieces, failing = failing
        guard let clock else {
            return AIVoiceAudioStream(AsyncThrowingStream { c in
                for p in pieces { c.yield(p) }
                if let failing { c.finish(throwing: failing) } else { c.finish() }
            })
        }
        let next = NextPiece(), seconds = secondsPerPiece
        return AIVoiceAudioStream(AsyncThrowingStream(unfolding: {
            let at = next.take()
            guard at < pieces.count else {
                if let failing { throw failing }
                return nil
            }
            clock.advance(seconds)
            return pieces[at]
        }))
    }
}

private final class NextPiece: @unchecked Sendable {
    private let lock = NSLock()
    private var next = 0
    func take() -> Int { lock.withLock { defer { next += 1 }; return next } }
}

private struct ModelsServer: AIVoiceHTTP {
    var loaded: [AIVoiceModel]
    func send(_ request: URLRequest) async throws -> (Data, Int) {
        (try JSONSerialization.data(withJSONObject: ["object": "list", "data": loaded.map { ["id": $0.id] }]), 200)
    }
}

private struct NoServer: AIVoiceHTTP {
    func send(_ request: URLRequest) async throws -> (Data, Int) { throw URLError(.cannotConnectToHost) }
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

private func mode(_ url: URL) -> Int {
    ((try? FileManager.default.attributesOfItem(atPath: url.path))?[.posixPermissions] as? NSNumber)?.intValue ?? -1
}

/// One finished clip, written; returns its folder name.
@discardableResult
private func record(_ store: SpokenClipStore, clock: ManualClock, text: String = "Hello there.",
                    outcome: SpokenClipRecord.Outcome = .finished, audio: Data = tone(240)) -> String {
    let r = store.begin(text: text, voiceID: "aiden", source: "Test", clock: clock.clock)
    r.received(audio)
    r.finish(outcome)
    clock.advance(1)
    return r.id
}

@Suite struct SpokenClipStoreTests {
    let start = Date(timeIntervalSince1970: 1_796_453_000)

    @Test func aFinishedClipIsItsRecordAndATrueWav() throws {
        let root = try scratch().appendingPathComponent("spoken-clips")
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let r = store.begin(text: "Exactly this.", voiceID: "narrator-1", source: "Claude Code", clock: clock.clock)
        r.describe(voiceName: "Narrator", model: "qwen-4bit")
        r.received(tone(24_000))
        r.received(tone(12_000))
        r.firstAudio(after: 0.4, serverRate: 4.9)
        r.paused()
        clock.advance(3)
        r.finish(.finished)

        let folder = root.appendingPathComponent(r.id)
        let wav = try Data(contentsOf: folder.appendingPathComponent("received.wav"))
        #expect(wav.prefix(4) == Data("RIFF".utf8))
        #expect(wav.subdata(in: 8..<12) == Data("WAVE".utf8))
        #expect(le16(wav, 22) == 1, "mono")
        #expect(le32(wav, 24) == 24_000, "24 kHz")
        #expect(le16(wav, 34) == 16, "16-bit")
        #expect(le32(wav, 40) == 72_000, "data size")
        #expect(le32(wav, 4) == 36 + 72_000, "RIFF size")
        #expect(wav.count == 44 + 72_000)
        #expect(!FileManager.default.fileExists(atPath: folder.appendingPathComponent("output.wav").path))

        let json = try #require(JSONSerialization.jsonObject(
            with: Data(contentsOf: folder.appendingPathComponent("clip.json"))) as? [String: Any])
        for key in ["id", "sequence", "status", "text", "voice_id", "voice_name", "model", "source", "started",
                    "first_audio_seconds", "server_rate", "received_seconds", "kept_seconds", "truncated",
                    "done_after_seconds", "pauses", "outcome", "timeline"] {
            #expect(json[key] != nil, "clip.json has \(key)")
        }
        #expect(json["status"] as? String == "done")
        #expect(json["text"] as? String == "Exactly this.")
        #expect(json["source"] as? String == "Claude Code")
        #expect(json["voice_name"] as? String == "Narrator")
        #expect(json["model"] as? String == "qwen-4bit")
        #expect(json["outcome"] as? String == "finished")
        #expect(json["received_seconds"] as? Double == 1.5)
        #expect(json["kept_seconds"] as? Double == 1.5)
        #expect(json["truncated"] as? Bool == false)
        #expect(json["done_after_seconds"] as? Double == 3)
        #expect(json["pauses"] as? Int == 1)
        #expect(json["flagged_at"] == nil)
    }

    @Test func theRecordIsWrittenTheMomentAnAttemptBegins() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let r = store.begin(text: "Still speaking.", voiceID: "aiden", source: "Codex", clock: clock.clock)
        let playing = try #require(store.list().last)
        #expect(playing.id == r.id)
        #expect(playing.status == .playing)
        #expect(playing.text == "Still speaking.")
        #expect(playing.outcome == nil)
        #expect(store.hasClips)
        r.finish(.finished)
        #expect(store.list().map(\.status) == [.done])
        #expect(store.list().count == 1, "the same folder, finished")
    }

    @Test func filesAreOnlyTheOwnersToRead() throws {
        let root = try scratch().appendingPathComponent("spoken-clips")
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let id = record(store, clock: clock)
        let folder = root.appendingPathComponent(id)
        #expect(mode(root) == 0o700)
        #expect(mode(folder) == 0o700)
        #expect(mode(folder.appendingPathComponent("clip.json")) == 0o600)
        #expect(mode(folder.appendingPathComponent("received.wav")) == 0o600)
        _ = try store.flagNewest(now: clock.now)
        #expect(mode(store.flaggedRoot) == 0o700)
        #expect(mode(store.flaggedRoot.appendingPathComponent(id)) == 0o700)
        #expect(mode(store.flaggedRoot.appendingPathComponent(id).appendingPathComponent("clip.json")) == 0o600)
    }

    @Test func orderIsTheSequenceNotTheClock() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, keep: 3, log: { _ in })
        let clock = ManualClock(start)
        record(store, clock: clock, text: "first")
        clock.advance(-7_200)   // the clock steps back two hours
        record(store, clock: clock, text: "second")
        clock.advance(-7_200)
        record(store, clock: clock, text: "third")
        #expect(store.list().map(\.text) == ["first", "second", "third"])
        #expect(store.list().map(\.sequence) == [1, 2, 3])
        record(store, clock: clock, text: "fourth")
        #expect(store.list().map(\.text) == ["second", "third", "fourth"], "the oldest made goes, not the oldest time")
        guard case .flagged(let flagged, _) = try store.flagNewest(now: clock.now) else { Issue.record("not flagged"); return }
        #expect(flagged.text == "fourth")
    }

    @Test func theSequenceGoesOnPastDeletedAndFlaggedClips() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        record(store, clock: clock)
        record(store, clock: clock)
        _ = try store.flagNewest(now: clock.now)   // 2 moves to flagged/
        try FileManager.default.removeItem(at: root.appendingPathComponent(".sequence"))
        record(store, clock: clock, text: "after")
        #expect(store.list().last?.sequence == 3, "never reuses a number still in flagged/")
    }

    @Test func onlyTheNewestTwentyAreKeptAndFlaggedOnesSurviveTrimming() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        record(store, clock: clock, text: "the first")
        guard case .flagged = try store.flagNewest(now: clock.now) else { Issue.record("not flagged"); return }
        var ids: [String] = []
        for i in 0..<25 { ids.append(record(store, clock: clock, text: "clip \(i)")) }
        #expect(store.list().map(\.id) == Array(ids.suffix(20)))
        #expect(store.flagged().map(\.text) == ["the first"], "the flagged one outlives the trimming")
    }

    @Test func onlyTheNewestHundredFlaggedAreKept() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        for i in 0..<101 {
            record(store, clock: clock, text: "flag \(i)", audio: Data())
            _ = try store.flagNewest(now: clock.now)
        }
        #expect(SpokenClipStore.keepFlagged == 100)
        #expect(store.flagged().count == 100)
        #expect(store.flagged().first?.text == "flag 1", "the oldest flagged goes")
    }

    @Test func aSaveThatFailsPartWayLeavesNoHalfFolderAndIsSweptLater() throws {
        let root = try scratch()
        let failing = SpokenClipStore(root: root, log: { _ in }, beforeWrite: { name in
            if name == "received.wav" { throw POSIXError(.ENOSPC) }
        })
        let clock = ManualClock(start)
        let logged = EventLog()
        let r = SpokenClipStore(root: root, log: { logged.add($0) }, beforeWrite: failing.beforeWrite)
            .begin(text: "Full disk.", voiceID: "aiden", source: nil, clock: clock.clock)
        r.received(tone(240))
        r.finish(.finished)
        #expect(logged.events.contains { $0.contains("could not keep the spoken clip") })
        // The clip's folder is still the whole "playing" record, never half a finished one.
        let kept = try #require(failing.list().first)
        #expect(kept.status == .playing)
        let folder = root.appendingPathComponent(kept.id)
        #expect(!FileManager.default.fileExists(atPath: folder.appendingPathComponent("received.wav").path))
        // The half-written temporary folder is there until it is an hour old.
        let names = try FileManager.default.contentsOfDirectory(atPath: root.path)
        let temp = try #require(names.first { $0.hasPrefix(".tmp-") })
        let tempURL = root.appendingPathComponent(temp)
        let ok = SpokenClipStore(root: root, log: { _ in })
        record(ok, clock: clock)
        #expect(FileManager.default.fileExists(atPath: tempURL.path), "a fresh one is left: it may be in use")
        // An hour on, and a numbered folder with no record, are swept.
        let old = Date().addingTimeInterval(-2 * SpokenClipStore.staleAfter)
        try FileManager.default.setAttributes([.modificationDate: old], ofItemAtPath: tempURL.path)
        let orphan = root.appendingPathComponent("0000009999")
        try FileManager.default.createDirectory(at: orphan, withIntermediateDirectories: true)
        try FileManager.default.setAttributes([.modificationDate: old], ofItemAtPath: orphan.path)
        record(ok, clock: clock)
        #expect(!FileManager.default.fileExists(atPath: tempURL.path))
        #expect(!FileManager.default.fileExists(atPath: orphan.path))
    }

    @Test func aWriteFailureIsLoggedAndNeverThrown() throws {
        let root = try scratch()
        // The clips folder's place is taken by a file: nothing can be written.
        let blocked = root.appendingPathComponent("spoken-clips")
        try Data("x".utf8).write(to: blocked)
        let logged = EventLog()
        let store = SpokenClipStore(root: blocked, log: { logged.add($0) })
        let clock = ManualClock(start)
        let r = store.begin(text: "x", voiceID: "aiden", source: nil, clock: clock.clock)
        r.received(tone(10))
        r.finish(.finished)  // does not throw
        r.finish(.cancelled) // and writes once
        #expect(logged.events.count == 2, "one for the start, one for the save: \(logged.events)")
        #expect(store.list().isEmpty)
    }

    @Test func aStrayLastByteIsLeftOutOfTheWav() {
        let wav = SpokenClipStore.wav(tone(120) + Data([7]))
        #expect(le32(wav, 40) == 240, "whole samples only")
        #expect(le32(wav, 4) == 36 + 240)
        #expect(wav.count == 44 + 240)
    }

    @Test func pastTenMinutesTheAudioIsCountedButNotKept() throws {
        #expect(SpokenClipStore.maxBytes == 24_000 * 2 * 600, "ten minutes")
        let root = try scratch()
        let store = SpokenClipStore(root: root, maxBytes: 4_801, log: { _ in })   // just over 0.1 s
        let clock = ManualClock(start)
        let r = store.begin(text: "Long.", voiceID: "aiden", source: nil, clock: clock.clock)
        r.received(tone(2_000))
        r.received(tone(2_000))
        r.finish(.finished)
        let saved = try #require(store.list().first)
        #expect(saved.receivedSeconds == 4_000.0 / 24_000)
        #expect(saved.keptSeconds == 2_400.0 / 24_000, "what received.wav holds")
        #expect(saved.truncated)
        let wav = try Data(contentsOf: root.appendingPathComponent(saved.id).appendingPathComponent("received.wav"))
        #expect(le32(wav, 40) == 4_800)
    }

    @Test func flaggingTakesTheNewestOnceAndSaysWhenThereIsNone() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        #expect(try store.flagNewest(now: clock.now) == .nothing)
        #expect(!store.hasClips)
        record(store, clock: clock, text: "older")
        let newest = record(store, clock: clock, text: "newest")
        let flaggedAt = clock.now
        guard case .flagged(let r, let folder) = try store.flagNewest(now: flaggedAt) else {
            Issue.record("not flagged"); return
        }
        #expect(r.id == newest)
        #expect(r.flaggedAt == flaggedAt)
        #expect(folder.deletingLastPathComponent().lastPathComponent == "flagged")
        #expect(store.list().map(\.text) == ["older"], "moved out of the trimmed set")
        guard case .alreadyFlagged(let again) = try store.flagNewest(now: clock.now) else {
            Issue.record("flagged the older one"); return
        }
        #expect(again.id == newest)
        #expect(store.list().map(\.text) == ["older"])
        let later = record(store, clock: clock, text: "later")
        guard case .flagged(let third, _) = try store.flagNewest(now: clock.now) else { Issue.record("not flagged"); return }
        #expect(third.id == later)
    }

    @Test func flaggedWhilePlayingItIsKeptWhenItEnds() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        record(store, clock: clock, text: "the one before")
        let playing = store.begin(text: "A long one.", voiceID: "aiden", source: "Claude Code", clock: clock.clock)
        let pressed = clock.now
        guard case .willFlag(let marked) = try store.flagNewest(now: pressed) else { Issue.record("did not wait for it"); return }
        #expect(marked.id == playing.id)
        #expect(store.flagged().isEmpty, "the one before is not flagged")
        guard case .alreadyFlagged = try store.flagNewest(now: clock.now) else { Issue.record("flagged twice"); return }
        playing.received(tone(240))
        clock.advance(30)
        playing.finish(.finished)
        let flagged = try #require(store.flagged().first)
        #expect(flagged.id == playing.id)
        #expect(flagged.flaggedAt == pressed)
        #expect(flagged.flagPendingAt == nil)
        #expect(flagged.status == .done)
        #expect(store.flagged().count == 1)
        #expect(store.list().map(\.text) == ["the one before"])
        #expect(FileManager.default.fileExists(
            atPath: store.flaggedRoot.appendingPathComponent(playing.id).appendingPathComponent("received.wav").path))
    }

    @Test func theCommandLineFlagFlagsAndSaysSo() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        #expect(AIVoiceCommand.parse(["--sounded-wrong"]) == .success(.soundedWrong))
        guard case .failure = AIVoiceCommand.parse(["--sounded-wrong", "x"]) else { Issue.record("took an argument"); return }
        let none = AIVoiceCommands.soundedWrong(clips: store)
        #expect(none.exitCode != 0)
        #expect(none.stderr.joined().contains("No AI-voice announcement has been kept yet"))
        record(store, clock: ManualClock(start))
        let out = AIVoiceCommands.soundedWrong(clips: store)
        #expect(out.exitCode == 0)
        #expect(out.stdout.joined().hasPrefix("Flagged the announcement from "))
        #expect(store.flagged().count == 1)
        #expect(AIVoiceCommand.usageLines.contains("--sounded-wrong"))
    }
}

@Suite struct SpokenClipRecordingTests {
    let start = Date(timeIntervalSince1970: 1_796_453_000)

    @Test func playbackRecordsWhatCameInAndATimelineFromThePlayedBackCallbacks() async throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        // Each 0.1 s piece takes 2 s to be heard: a stretched playback.
        let player = ObservedPlayer(clock: clock, secondsPerPiece: 2)
        let recorder = store.begin(text: "Stretched.", voiceID: "aiden", source: "Claude Code", clock: clock.clock)
        let pieces = [tone(2_400), Data([1]), tone(2_400).dropFirst(1), tone(2_400)]
        try await AIVoiceSpeaker.play(
            AIVoiceAudioStream(AsyncThrowingStream { c in for p in pieces { c.yield(Data(p)) }; c.finish() }),
            makePlayer: { player }, text: "Stretched.", started: { _ in }, log: { _ in },
            pacing: .fixedPrebuffer, clock: clock.clock, recorder: recorder)
        recorder.finish(.finished)
        let saved = try #require(store.list().first)
        #expect(saved.receivedSeconds == 0.3, "every byte as received")
        #expect(saved.firstAudioSeconds != nil)
        let last = try #require(saved.timeline.last)
        #expect(abs(last.audio - 0.3) < 1e-9)
        #expect(last.at >= 2 * Double(saved.timeline.count) - 1e-9, "heard far slower than the clock")
        #expect(saved.timeline.map(\.audio) == saved.timeline.map(\.audio).sorted())
        let raw = try Data(contentsOf: root.appendingPathComponent(saved.id).appendingPathComponent("received.wav"))
        #expect(raw.dropFirst(44) == pieces.reduce(Data(), { $0 + Data($1) }))
    }

    /// Counts what is played, and whether the stream had been closed by the
    /// time playback was told to finish.
    private final class Tally: @unchecked Sendable {
        private let lock = NSLock()
        private var _played = 0
        private var _terminated = false
        private var _terminatedAtFinish: Bool?
        var played: Int { lock.withLock { _played } }
        var terminated: Bool { lock.withLock { _terminated } }
        var terminatedAtFinish: Bool? { lock.withLock { _terminatedAtFinish } }
        func play(_ bytes: Int) { lock.withLock { _played += bytes } }
        func terminate() { lock.withLock { _terminated = true } }
        func finishing() { lock.withLock { _terminatedAtFinish = _terminated } }
    }

    private final class TallyPlayer: PCMStreamPlaying, @unchecked Sendable {
        let tally: Tally
        init(_ tally: Tally) { self.tally = tally }
        func enqueue(_ pcm: Data) throws { tally.play(pcm.count) }
        func finish() async throws { tally.finishing() }
        func stop() {}
    }

    /// Like the server's stream: 0.1 s pieces made by a producer of its own
    /// for as long as the stream is open (up to `pieces`, then it ends), and
    /// an `onTermination` that says when it was closed.
    private func producing(_ tally: Tally, pieces: Int) -> AIVoiceAudioStream {
        AIVoiceAudioStream.make { c in
            c.onTermination = { _ in tally.terminate() }
            Thread {
                for _ in 0..<pieces {
                    guard case .enqueued = c.yield(tone(2_400)) else { return }
                    usleep(2_000)
                }
                c.finish()
            }.start()
        }
    }

    private final class Lines: @unchecked Sendable {
        private let lock = NSLock()
        private var _all: [String] = []
        var all: [String] { lock.withLock { _all } }
        func add(_ line: String) { lock.withLock { _all.append(line) } }
    }

    /// Audio that ends exactly at the limit may be the server's own stop at
    /// `max_tokens`, or the end of the words: it is said to have reached the
    /// limit, and kept as finished, not as having run on.
    @Test func audioThatEndsAtTheLimitIsAFinishThatReachedIt() async throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let tally = Tally()
        let lines = Lines()
        let recorder = store.begin(text: "Full.", voiceID: "aiden", source: "Claude Code", clock: clock.clock)
        try await AIVoiceSpeaker.play(
            producing(tally, pieces: 5), makePlayer: { TallyPlayer(tally) }, text: "Full.", started: { _ in },
            log: { lines.add($0) }, pacing: .fixedPrebuffer, runOnLimit: 0.5, clock: clock.clock, recorder: recorder)
        recorder.finish(.finished)
        #expect(lines.all.contains("AI voice: reached its length limit at 0.5 s."), "\(lines.all)")
        #expect(!lines.all.contains { $0.contains("more audio came") })
        let saved = try #require(store.list().first)
        #expect(saved.outcome == .finished)
        #expect(saved.message == nil)
        #expect(tally.played == 24_000, "all 0.5 s was played")
    }

    /// More audio than the limit: playback stops there, and the stream is
    /// closed then (its `onTermination` runs before playback finishes), which
    /// for the server's stream hangs up so it stops making audio.
    @Test func audioPastTheLimitIsCutThereAndTheStreamClosed() async throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let tally = Tally()
        let lines = Lines()
        let recorder = store.begin(text: "Ran on.", voiceID: "aiden", source: "Claude Code", clock: clock.clock)
        let stream = producing(tally, pieces: 100_000)
        try await AIVoiceSpeaker.play(
            stream, makePlayer: { TallyPlayer(tally) }, text: "Ran on.", started: { _ in },
            log: { lines.add($0) }, pacing: .fixedPrebuffer, runOnLimit: 0.52, clock: clock.clock, recorder: recorder)
        recorder.finish(.finished)
        #expect(tally.played == 24_960, "0.52 s played, the rest of the piece that crossed it dropped")
        #expect(tally.terminatedAtFinish == true, "the stream was closed at the cut, not left to its producer")
        #expect(lines.all.contains("AI voice: more audio came past its length limit; cut at 0.5 s."), "\(lines.all)")
        let saved = try #require(store.list().first)
        #expect(saved.outcome == .ranOn)
        #expect(saved.message == "more audio came past its length limit; cut at 0.5 s")
        withExtendedLifetime(stream) {}
    }

    /// Audio that ends short of the limit is the text, said in full.
    @Test func audioShortOfTheLimitIsAPlainFinish() async throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let tally = Tally()
        let lines = Lines()
        let recorder = store.begin(text: "Fine.", voiceID: "aiden", source: "Claude Code", clock: clock.clock)
        try await AIVoiceSpeaker.play(
            producing(tally, pieces: 5), makePlayer: { TallyPlayer(tally) }, text: "Fine.", started: { _ in },
            log: { lines.add($0) }, pacing: .fixedPrebuffer, runOnLimit: 0.54, clock: clock.clock, recorder: recorder)
        recorder.finish(.finished)
        #expect(!lines.all.contains { $0.contains("length limit") }, "\(lines.all)")
        #expect(try #require(store.list().first).outcome == .finished)
        #expect(tally.played == 24_000)
    }

    /// Speaking passes the text's allowance to the playback: a stream that
    /// runs far past it is cut, and the clip says so.
    @Test func speakingCutsAStreamThatRunsPastTheTextsAllowance() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root)
        defer { held.release() }
        let clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
        // 30 s of audio for two words; their allowance is 10 s.
        let ai = speaker(root, runtime: runtime, clips: clips,
                         streamer: Streamer(pieces: Array(repeating: tone(24_000), count: 30)))
        try await SpokenClipContext.$keep.withValue(true) {
            try await ai.speak("Hello there.", voiceID: "aiden") { _ in }
        }
        let saved = try #require(clips.list().first)
        #expect(saved.outcome == .ranOn)
        #expect(saved.receivedSeconds <= 11, "\(saved.receivedSeconds)")
        let heard = try #require(saved.timeline.last).audio
        #expect(abs(heard - 10) < 1e-9, "\(heard)")
    }

    private func speaker(_ root: URL, runtime: AIVoiceRuntime, clips: SpokenClipStore,
                         streamer: Streamer, pacing: AIVoicePacing = .standard) -> AIVoiceSpeaker {
        // The speaker runs on the clock its stand-in server and player move,
        // not the wall clock: on a busy Mac a 15 s first-audio wait or speech
        // time limit could pass before a few pieces had been read.
        let clock = ManualClock(start)
        return AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            streamer: streamer.on(clock), makePlayer: { ObservedPlayer(clock: clock, secondsPerPiece: 0.1) },
            clock: clock.standing, pacing: pacing, log: { _ in }, clips: clips)
    }

    @Test func speakingKeepsAClipWithTheSourceAndOutcome() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root)
        defer { held.release() }
        let clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
        let ai = speaker(root, runtime: runtime, clips: clips, streamer: Streamer(pieces: [tone(12_000), tone(12_000)]))
        try await SpokenClipContext.$keep.withValue(true) {
            try await SpokenClipContext.$source.withValue("Courier") {
                try await ai.speak("Hello there.", voiceID: "aiden") { _ in }
            }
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

    @Test func nothingIsKeptUnlessTheAnnouncerAsks() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root)
        defer { held.release() }
        let clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
        let ai = speaker(root, runtime: runtime, clips: clips, streamer: Streamer(pieces: [tone(12_000)]))
        try await ai.speak("Hello there.", voiceID: "aiden") { _ in }
        #expect(clips.list().isEmpty)
        #expect(!FileManager.default.fileExists(atPath: clips.root.path))
    }

    @Test func aFallBackToTheMacVoiceIsKeptSoTheFlagNeverHitsTheOneBefore() async throws {
        let root = try scratch()
        let clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
        record(clips, clock: ManualClock(start), text: "an earlier AI clip")
        // Nothing is installed: the AI voice is not ready, so the Mac voice says it.
        let runtime = AIVoiceRuntime(layout: AIVoiceLayout(root: root.appendingPathComponent("rt")), supported: true,
                                     http: NoServer(), launcher: NoLaunch(), home: root, environment: [:])
        let ai = speaker(root, runtime: runtime, clips: clips, streamer: Streamer(pieces: []))
        await #expect(throws: AIVoiceError.self) {
            try await SpokenClipContext.$keep.withValue(true) {
                try await ai.speak("Said by the Mac.", voiceID: "aiden") { _ in }
            }
        }
        let fell = try #require(clips.list().last)
        #expect(fell.text == "Said by the Mac.")
        #expect(fell.outcome == .fellBack)
        #expect(fell.message?.hasPrefix("fell back to the Mac voice: ") == true)
        #expect(fell.receivedSeconds == 0)
        #expect(!FileManager.default.fileExists(
            atPath: clips.root.appendingPathComponent(fell.id).appendingPathComponent("received.wav").path))
        guard case .flagged(let flagged, _) = try clips.flagNewest() else { Issue.record("not flagged"); return }
        #expect(flagged.text == "Said by the Mac.")
        // A voice that does not exist falls back too, and is kept.
        await #expect(throws: AIVoiceError.voiceNotFound("gone-0001")) {
            try await SpokenClipContext.$keep.withValue(true) {
                try await ai.speak("No such voice.", voiceID: "gone-0001") { _ in }
            }
        }
        #expect(clips.list().last?.text == "No such voice.")
        #expect(clips.list().last?.outcome == .fellBack)
    }

    @Test func aBrokenStreamIsKeptAsInterrupted() async throws {
        let root = try scratch()
        let (runtime, held) = try liveRuntime(root)
        defer { held.release() }
        let clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
        let ai = speaker(root, runtime: runtime, clips: clips,
                         streamer: Streamer(pieces: [tone(12_000)], failing: AIVoiceError.server("gone")),
                         pacing: .fixedPrebuffer)
        await #expect(throws: AIVoiceError.self) {
            try await SpokenClipContext.$keep.withValue(true) { try await ai.speak("Hi.", voiceID: "aiden") { _ in } }
        }
        let saved = try #require(clips.list().first)
        #expect(saved.outcome == .interrupted)
        #expect(saved.message?.contains("gone") == true)
    }

    @Test func aTimeLimitThatCutsItOffIsKeptAsTimedOut() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let r = store.begin(text: "x", voiceID: "aiden", source: nil, clock: ManualClock(start).clock)
        r.timedOutWhilePlaying()
        r.finish(.interrupted, message: "The AI voice did not finish in time.")
        #expect(store.list().first?.outcome == .timedOut)
    }

    @Test func aSpeakerKeepsClipsOnlyWhenAskedToAndThenInItsOwnDataFolder() throws {
        let data = try scratch()
        let profile = VitruvianSpeakerProfile.extension(dataFolder: data, toolFolder: nil)
        #expect(AIVoiceSpeaker(profile: profile).clips == nil, "by default nothing is written anywhere")
        #expect(AIVoiceSpeaker(profile: profile, keepsClips: true).clips?.root
            == data.appendingPathComponent("spoken-clips", isDirectory: true))
    }

    @Test func thePlayerTurnsSixteenBitSamplesIntoFloats() {
        let samples: [Int16] = [0, 16_384, -16_384, 32_767, -32_768, 1]
        var pcm = Data()
        for s in samples { withUnsafeBytes(of: s.littleEndian) { pcm.append(contentsOf: $0) } }
        var out = [Float](repeating: 9, count: samples.count + 1)
        out.withUnsafeMutableBufferPointer { EnginePCMPlayer.convert(pcm, frames: samples.count, into: $0.baseAddress!) }
        #expect(out[0] == 0)
        #expect(out[1] == 0.5)
        #expect(out[2] == -0.5)
        #expect(out[3] == Float(32_767) / 32_768)
        #expect(out[4] == -1)
        #expect(out[5] == Float(1) / 32_768)
        #expect(out[6] == 9, "nothing past the frames asked for")
    }
}

private func age(_ url: URL, by seconds: TimeInterval = 2 * SpokenClipStore.staleAfter) throws {
    try FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(-seconds)], ofItemAtPath: url.path)
}

@Suite struct SpokenClipHousekeepingTests {
    let start = Date(timeIntervalSince1970: 1_796_453_000)

    @Test func aClipLeftPlayingIsAbandonedAndThenTrimmedLikeAnyOther() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, keep: 2, log: { _ in })
        let clock = ManualClock(start)
        let stuck = store.begin(text: "The program stopped here.", voiceID: "aiden", source: nil, clock: clock.clock)
        stuck.received(tone(240))   // never finished: nothing more is written
        try age(root.appendingPathComponent(stuck.id).appendingPathComponent("clip.json"))
        record(store, clock: clock, text: "next")
        let abandoned = try #require(store.list().first { $0.id == stuck.id })
        #expect(abandoned.status == .abandoned)
        #expect(abandoned.message == SpokenClipStore.abandonedMessage)
        record(store, clock: clock, text: "and another")
        #expect(store.list().map(\.text) == ["next", "and another"], "trimmed once it is old enough to go")
    }

    @Test func aFlagWaitingOnAnAbandonedClipIsApplied() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let stuck = store.begin(text: "Flagged, then lost.", voiceID: "aiden", source: nil, clock: clock.clock)
        guard case .willFlag = try store.flagNewest(now: clock.now) else { Issue.record("not pending"); return }
        try age(root.appendingPathComponent(stuck.id).appendingPathComponent("clip.json"))
        record(store, clock: clock, text: "next")
        let flagged = try #require(store.flagged().first)
        #expect(flagged.id == stuck.id)
        #expect(flagged.status == .abandoned)
        #expect(flagged.flaggedAt != nil)
        #expect(flagged.flagPendingAt == nil)
    }

    @Test func flaggingAClipStuckPlayingFlagsItAtOnce() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let stuck = store.begin(text: "Stuck.", voiceID: "aiden", source: nil, clock: clock.clock)
        try age(root.appendingPathComponent(stuck.id).appendingPathComponent("clip.json"))
        let result = try store.flagNewest(now: clock.now)
        guard case .flagged(let flagged, _) = result else { Issue.record("left pending: \(result)"); return }
        #expect(flagged.status == .abandoned)
        #expect(!SpokenClipStore.message(for: result).contains("when it finishes"))
        #expect(store.flagged().map(\.id) == [stuck.id])
    }

    @Test func aFlagAfterAnAttemptThatCouldNotBeKeptFlagsNothing() throws {
        let root = try scratch()
        let clock = ManualClock(start)
        let ok = SpokenClipStore(root: root, log: { _ in })
        record(ok, clock: clock, text: "the clip before")
        let failing = SpokenClipStore(root: root, log: { _ in }, beforeWrite: { name in
            if name == "clip.json" { throw POSIXError(.ENOSPC) }
        })
        let lost = failing.begin(text: "Not kept.", voiceID: "aiden", source: nil, clock: clock.clock)
        lost.finish(.finished)
        let result = try ok.flagNewest(now: clock.now)
        #expect(result == .unkept)
        #expect(!result.flagsSomething)
        #expect(SpokenClipStore.message(for: result) == "The last announcement couldn't be kept, so nothing was flagged.")
        #expect(ok.flagged().isEmpty, "the clip before is not flagged")
        #expect(AIVoiceCommands.soundedWrong(clips: ok).exitCode != 0)
        // The next one that is kept can be flagged.
        record(ok, clock: clock, text: "kept again")
        guard case .flagged(let flagged, _) = try ok.flagNewest(now: clock.now) else { Issue.record("not flagged"); return }
        #expect(flagged.text == "kept again")
    }

    @Test func leftoverFileWritesAreSweptOnceAnHourOld() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let id = record(store, clock: clock)
        let inClip = root.appendingPathComponent(id).appendingPathComponent(".clip.json.\(UUID().uuidString)")
        let beside = root.appendingPathComponent(".sequence.\(UUID().uuidString)")
        let fresh = root.appendingPathComponent(".last-unkept.\(UUID().uuidString)")
        for url in [inClip, beside, fresh] { try Data("x".utf8).write(to: url) }
        try age(inClip)
        try age(beside)
        record(store, clock: clock)
        #expect(!FileManager.default.fileExists(atPath: inClip.path))
        #expect(!FileManager.default.fileExists(atPath: beside.path))
        #expect(FileManager.default.fileExists(atPath: fresh.path), "a fresh one may still be in use")
        #expect(FileManager.default.fileExists(atPath: root.appendingPathComponent(".sequence").path))
        #expect(FileManager.default.fileExists(atPath: root.appendingPathComponent(id).appendingPathComponent("clip.json").path))
        #expect(SpokenClipStore.isTempFile(".clip.json.\(UUID().uuidString)"))
        #expect(!SpokenClipStore.isTempFile(".sequence"))
        #expect(!SpokenClipStore.isTempFile(".lock"))
    }
}

@Suite @MainActor struct SpokenClipChatMonitorTests {
    let start = Date(timeIntervalSince1970: 1_796_453_000)

    @Test func theAppsChatMonitorKeepsAClipOfItsAIVoiceAnnouncements() async throws {
        let dir = try scratch()
        let (runtime, held) = try liveRuntime(dir)
        defer { held.release() }
        let clips = SpokenClipStore(root: dir.appendingPathComponent("spoken-clips"), log: { _ in })
        let clock = ManualClock(start)
        let ai = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: dir.appendingPathComponent("ai-voices")),
            streamer: Streamer(pieces: [tone(12_000)]), makePlayer: { ObservedPlayer(clock: clock, secondsPerPiece: 0.1) },
            log: { _ in }, clips: clips)
        let secrets = SecretStore(fileURL: dir.appendingPathComponent("s.json"))
        let manager = ConfigManager(configPath: dir.appendingPathComponent("c.json"),
                                    historyPath: dir.appendingPathComponent("h.json"), secrets: secrets)
        let monitor = ChatMonitorService(configManager: manager, secrets: secrets,
                                         statusFile: ChatMonitorStatusFile(url: dir.appendingPathComponent("status.json")),
                                         aiVoice: ai,
                                         speechLockURL: dir.appendingPathComponent("speech.lock"))
        var config = SpeakerConfig()
        config.speakHome = false
        config.speakLocal = true
        config.pauseMedia = false
        config.localEngine = .ai
        let outcome = await monitor.announcer.announce("Slack message from Kent: hi", config: config, force: false,
                                                       source: "Slack")
        #expect(outcome.anySpoke)
        let saved = try #require(clips.list().first)
        #expect(saved.source == "Slack")
        #expect(saved.outcome == .finished)
        #expect(saved.text.contains("hi"))
    }

    @Test func theAppsChatMonitorVoiceKeepsClipsInTheAppsFolder() throws {
        let data = try scratch()
        let profile = VitruvianSpeakerProfile.extension(dataFolder: data, toolFolder: nil)
        #expect(ChatMonitorService.appAIVoice(profile: profile).clips?.root
            == data.appendingPathComponent("spoken-clips", isDirectory: true))
        // A monitor given no voice keeps nothing anywhere.
        let secrets = SecretStore(fileURL: data.appendingPathComponent("s.json"))
        let manager = ConfigManager(configPath: data.appendingPathComponent("c.json"),
                                    historyPath: data.appendingPathComponent("h.json"), secrets: secrets)
        let plain = ChatMonitorService(configManager: manager, secrets: secrets)
        #expect((plain.announcer.ai as? AIVoiceSpeaker)?.clips == nil)
    }
}

@Suite struct SpokenClipWrongClipTests {
    let start = Date(timeIntervalSince1970: 1_796_453_000)

    @Test func whenNothingCanBeWrittenThisProcessStillWillNotFlagTheClipBefore() throws {
        let root = try scratch()
        let clock = ManualClock(start)
        let ok = SpokenClipStore(root: root, log: { _ in })
        record(ok, clock: clock, text: "the clip before")
        // A full disk: every write fails, the marker included.
        let full = SpokenClipStore(root: root, log: { _ in }, beforeWrite: { _ in throw POSIXError(.ENOSPC) })
        let lost = full.begin(text: "Lost.", voiceID: "aiden", source: nil, clock: clock.clock)
        lost.received(tone(240))
        lost.finish(.finished)
        #expect(!FileManager.default.fileExists(atPath: root.appendingPathComponent(".last-unkept").path))
        // Space is freed; a flag in this process still refuses.
        #expect(try ok.flagNewest(now: clock.now) == .unkept)
        #expect(ok.flagged().isEmpty, "the clip before is not flagged")
        // Another folder is not affected.
        let other = SpokenClipStore(root: try scratch(), log: { _ in })
        record(other, clock: clock)
        guard case .flagged = try other.flagNewest(now: clock.now) else { Issue.record("other folder refused"); return }
        // The next one kept here can be flagged.
        record(ok, clock: clock, text: "kept again")
        guard case .flagged(let flagged, _) = try ok.flagNewest(now: clock.now) else { Issue.record("not flagged"); return }
        #expect(flagged.text == "kept again")
    }

    /// A clips folder with its history beside it.
    private func folder() throws -> (SpokenClipStore, BroadcastHistory) {
        let dir = try scratch()
        let historyURL = dir.appendingPathComponent("history.json")
        return (SpokenClipStore(root: dir.appendingPathComponent("spoken-clips"), historyURL: historyURL, log: { _ in }),
                BroadcastHistory(fileURL: historyURL))
    }

    /// One finished clip begun at `at`, lasting `seconds`; returns its record.
    private func clip(_ store: SpokenClipStore, at: Date, seconds: TimeInterval = 1, text: String,
                      outcome: SpokenClipRecord.Outcome = .finished) throws -> SpokenClipRecord {
        let clock = ManualClock(at)
        let r = store.begin(text: text, voiceID: "aiden", source: "Test", clock: clock.clock)
        if outcome != .fellBack { r.received(tone(240)) }
        clock.advance(seconds)
        r.finish(outcome)
        return try #require(store.list().first { $0.id == r.id })
    }

    private func heard(_ history: BroadcastHistory, at: Date, text: String, clip: Int?, on target: String = "This Mac") throws {
        _ = try history.append(BroadcastLogItem(timestamp: at, text: text, targetName: target, source: "Test", clipID: clip))
    }

    @Test func aLongFallBackToTheMacVoiceCanBeFlagged() throws {
        let (store, history) = try folder()
        // The AI voice gave up at once; the Mac voice then spoke for 30 s.
        let fell = try clip(store, at: start, seconds: 0.1, text: "Said by the Mac at length.", outcome: .fellBack)
        try heard(history, at: start.addingTimeInterval(31), text: fell.text, clip: fell.sequence)
        guard case .flagged(let flagged, _) = try store.flagNewest(now: start.addingTimeInterval(40)) else {
            Issue.record("refused a kept fallback"); return
        }
        #expect(flagged.id == fell.id)
    }

    @Test func aShortUnkeptAnnouncementAfterAKeptOneFlagsNothing() throws {
        let (store, history) = try folder()
        let kept = try clip(store, at: start, seconds: 15, text: "A fifteen second announcement.")
        try heard(history, at: start.addingTimeInterval(15), text: kept.text, clip: kept.sequence)
        try heard(history, at: start.addingTimeInterval(19), text: "Tests passed", clip: nil)   // 3 s, not kept
        let result = try store.flagNewest(now: start.addingTimeInterval(25))
        #expect(result == .noClip)
        #expect(store.flagged().isEmpty, "the kept one before is not flagged")
    }

    @Test func afterSwitchingToTheMacVoiceTheMessageSaysWhy() throws {
        let (store, history) = try folder()
        _ = try clip(store, at: start, text: "The last one in the AI voice.")
        try heard(history, at: start.addingTimeInterval(600), text: "Now in the Mac voice.", clip: nil,
                  on: "Kitchen + This Mac")
        let result = try store.flagNewest()
        #expect(result == .noClip)
        #expect(SpokenClipStore.message(for: result)
            == "The last announcement on this Mac has no kept clip (it was not in the AI voice, or it could not be saved), so nothing was flagged.")
        #expect(!result.flagsSomething)
    }

    @Test func anOldEntryWithoutAClipBeforeTheNewestClipDoesNotBlock() throws {
        let (store, history) = try folder()
        try heard(history, at: start.addingTimeInterval(-100), text: "From before clips were kept.", clip: nil)
        let newest = try clip(store, at: start, text: "The newest clip.")
        try heard(history, at: start.addingTimeInterval(-50), text: "Only on the speaker.", clip: nil, on: "Kitchen")
        guard case .flagged(let flagged, _) = try store.flagNewest() else { Issue.record("blocked"); return }
        #expect(flagged.id == newest.id)
    }

    @Test func backToBackKeptClipsFlagTheNewest() throws {
        let (store, history) = try folder()
        let first = try clip(store, at: start, seconds: 4, text: "The first.")
        try heard(history, at: start.addingTimeInterval(5), text: first.text, clip: first.sequence)
        let second = try clip(store, at: start.addingTimeInterval(6), seconds: 3, text: "The second.")
        try heard(history, at: start.addingTimeInterval(10), text: second.text, clip: second.sequence)
        guard case .flagged(let flagged, _) = try store.flagNewest() else { Issue.record("not flagged"); return }
        #expect(flagged.id == second.id)
        // A third still playing (its history not written yet) is the one flagged next.
        let playing = store.begin(text: "The third.", voiceID: "aiden", source: nil, clock: ManualClock(start.addingTimeInterval(20)).clock)
        guard case .willFlag(let pending) = try store.flagNewest() else { Issue.record("flagged an older one"); return }
        #expect(pending.id == playing.id)
    }

    @Test func aMissingClipNamedByTheHistoryFlagsNothing() throws {
        let (store, history) = try folder()
        let kept = try clip(store, at: start, text: "Kept.")
        try heard(history, at: start.addingTimeInterval(5), text: "Its clip is gone.", clip: kept.sequence + 1)
        #expect(try store.flagNewest() == .noClip)
    }

    @Test func historyEntriesWithoutAClipStillReadAndNewOnesRoundTrip() throws {
        let old = #"[{"id":"7C9E6679-7425-40DE-944B-E07FC1F90AE7","timestamp":800000000,"text":"hi","targetName":"This Mac","source":"CLI"}]"#
        let items = try JSONDecoder().decode([BroadcastLogItem].self, from: Data(old.utf8))
        #expect(items.first?.clipID == nil)
        let new = BroadcastLogItem(text: "x", targetName: "This Mac", source: "CLI", clipID: 42)
        let back = try JSONDecoder().decode(BroadcastLogItem.self, from: JSONEncoder().encode(new))
        #expect(back.clipID == 42)
    }

    @Test func everyFlagSaysWhichAnnouncementItFlagged() throws {
        let root = try scratch()
        let store = SpokenClipStore(root: root, log: { _ in })
        let clock = ManualClock(start)
        let time = start.formatted(date: .omitted, time: .shortened)
        record(store, clock: clock, text: "Five registry surfaces are already live and automated.")
        let flagged = try store.flagNewest(now: clock.now)
        #expect(SpokenClipStore.message(for: flagged)
            == "Flagged the announcement from \(time): \"Five registry surfaces are already…\".")
        #expect(SpokenClipStore.message(for: try store.flagNewest(now: clock.now))
            == "Already flagged: the announcement from \(time): \"Five registry surfaces are already…\".")
        let playingAt = clock.now.formatted(date: .omitted, time: .shortened)
        _ = store.begin(text: "Short one.", voiceID: "aiden", source: nil, clock: clock.clock)
        let pending = SpokenClipStore.message(for: try store.flagNewest(now: clock.now))
        #expect(pending.hasPrefix("Flagged the announcement from \(playingAt): \"Short one.\", still playing."))
        #expect(pending.contains("kept when it finishes saving"))
        #expect(pending.contains("marked abandoned within an hour"))
        #expect(!pending.contains("It is kept when it finishes."))
    }
}

@Suite struct SpokenClipIdentityTests {
    @Test func theHistoryEntryNamesTheClipItsAnnouncementKept() async throws {
        let dir = try scratch()
        let (runtime, held) = try liveRuntime(dir)
        defer { held.release() }
        let clips = SpokenClipStore(root: dir.appendingPathComponent("spoken-clips"),
                                    historyURL: dir.appendingPathComponent("history.json"), log: { _ in })
        let clock = ManualClock(Date())
        let ai = AIVoiceSpeaker(
            runtime: runtime, store: AIVoiceStore(root: dir.appendingPathComponent("ai-voices")),
            streamer: Streamer(pieces: [tone(12_000)]), makePlayer: { ObservedPlayer(clock: clock, secondsPerPiece: 0.1) },
            log: { _ in }, clips: clips)
        let log = EventLog()
        let announcer = Announcer(home: FakeHome(log: log), local: FakeLocal(log: log), media: FakeMedia(log: log),
                                  ai: ai, aiSupported: true, log: { _ in })
        var config = SpeakerConfig()
        config.speakHome = false
        config.speakLocal = true
        config.pauseMedia = false
        config.localEngine = .ai
        let history = BroadcastHistory(fileURL: dir.appendingPathComponent("history.json"))
        for text in ["The first one.", "The second one."] {
            let out = await VitruvianSpeakerCommandLine.announcement(
                text, force: true, source: "CLI", config: config, announcer: announcer, history: history, at: Date())
            #expect(out.exitCode == 0)
        }
        let kept = clips.list()
        #expect(kept.count == 2)
        let entries = history.load()
        #expect(entries.map(\.clipID) == kept.reversed().map { Optional($0.sequence) }, "newest first, each naming its own clip")
        guard case .flagged(let flagged, _) = try clips.flagNewest() else { Issue.record("not flagged"); return }
        #expect(flagged.text == "The second one.")
        // With keeping off, the outcome names no clip.
        config.keepSpokenClips = false
        let outcome = await announcer.announce("Not kept.", config: config, force: true)
        #expect(outcome.anySpoke)
        #expect(outcome.clipID == nil)
    }
}
