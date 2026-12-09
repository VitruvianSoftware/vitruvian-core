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

// A long announcement in the AI voice goes as several short requests
// (`AIVoiceTextParts`, `AIVoiceSpeaker.joined`): how the text is split, one
// request per part with its own `max_tokens`, a part that runs on cut at its
// own allowance while the rest still plays, the next part asked for before
// the one before it is heard, and a cancel that stops the part being read.
// Nothing plays or reaches a server: the server and the player are fakes.

/// About 1,250 characters of technical announcement, like clip 734's.
let longAnnouncement = [
    "Merged pull request 6050 for Vitruvian Remote, which adds the Hub WebView module, a cast notification and a LAN fallback.",
    "The package dev.vitruvian.remote now ships as version 0.1.77, e.g. the build whose SHA-256 digest plutil checked.",
    "All 17 of 17 post-merge checks passed on main, and the release workflow published the signed bundle to the catalog.",
    "Worktree hygiene removed three stale branches that had already landed, and kept the two that are still open.",
    "The merge queue took eleven minutes, most of it the macOS build, which waited about four minutes for a runner.",
    "Courier released version 0.3.49 with the Google Chat fix, and the tool catalog was signed and published again.",
    "Next, the speaker change for long announcements goes up for review, with tests that fail against main.",
    "Nothing needs your attention right now; the overnight sweep will report anything that turns red.",
    "The homelab cluster is healthy, Argo CD shows every application in sync, and no alerts fired in the last hour.",
    "Finally, the Android emulator image was updated to the latest system image, and the UI tests passed on it.",
    "The nightly backup of the Postgres clusters finished at two in the morning, and the restore test passed.",
    "That is everything for tonight.",
].joined(separator: " ")

private func strings(_ ranges: [Range<Int>], _ text: String) -> [String] {
    let chars = Array(text)
    return ranges.map { String(chars[$0]) }
}

@Suite struct AIVoiceTextPartsTests {
    @Test func aShortTextIsSentWholeAndUntouched() {
        #expect(AIVoiceTextParts.parts(of: "Done.") == ["Done."])
        #expect(AIVoiceTextParts.parts(of: "  Hello there.\n") == ["  Hello there.\n"])
        let fits = String(repeating: "Short one. ", count: 27).trimmingCharacters(in: .whitespaces)
        #expect(fits.count <= AIVoiceTextParts.maximumCharacters)
        #expect(AIVoiceTextParts.parts(of: fits) == [fits])
    }

    @Test func emptyOrBlankTextHasNoParts() {
        #expect(AIVoiceTextParts.split("").isEmpty)
        #expect(AIVoiceTextParts.split("   \n\t  ").isEmpty)
        // And is sent as it is, as before: what the server makes of it is unchanged.
        #expect(AIVoiceTextParts.parts(of: "") == [""])
        #expect(AIVoiceTextParts.parts(of: "  ") == ["  "])
    }

    @Test func sentencesEndAtTerminalPunctuationAndLineBreaks() {
        let text = "One. Two! Three? Four… \"Five.\" (Six.) Seven\nEight\n\n  Nine"
        #expect(strings(AIVoiceTextParts.sentences(Array(text)), text) ==
                ["One.", "Two!", "Three?", "Four…", "\"Five.\"", "(Six.)", "Seven", "Eight", "Nine"])
    }

    @Test func abbreviationsVersionsAndDottedNamesDoNotEndASentence() {
        let text = "Version 0.1.77 shipped. It fixes e.g. the cast bug, i.e. the one Dr. Smith saw in the U.S. office. "
            + "Then dev.vitruvian.remote restarted. Mr. Lee approved it, vs. last week. J. R. Hart merged 1.2.3. Next one."
        #expect(strings(AIVoiceTextParts.sentences(Array(text)), text) == [
            "Version 0.1.77 shipped.",
            "It fixes e.g. the cast bug, i.e. the one Dr. Smith saw in the U.S. office.",
            "Then dev.vitruvian.remote restarted.",
            "Mr. Lee approved it, vs. last week.",
            "J. R. Hart merged 1.2.3.",
            "Next one.",
        ])
    }

    @Test func aLongTextIsGroupedIntoWholeSentencesOfAtMostThreeHundredCharacters() {
        #expect(longAnnouncement.count > 1_200)
        let parts = AIVoiceTextParts.split(longAnnouncement)
        #expect(parts.count >= 5, "\(parts)")
        #expect(parts.allSatisfy { $0.count <= AIVoiceTextParts.maximumCharacters }, "\(parts.map(\.count))")
        // Short sentences are grouped: no part is a lone short sentence but the last.
        #expect(parts.dropLast().allSatisfy { $0.count >= 150 }, "\(parts.map(\.count))")
        #expect(parts.allSatisfy { ".!?".contains($0.last!) }, "every part ends at a sentence's end")
        #expect(parts.joined(separator: " ") == longAnnouncement, "nothing lost, changed or reordered")
    }

    /// A sentence with no clause break that is over the ceiling can only be
    /// broken between words: never inside one.
    @Test func aLongSentenceWithNoPunctuationIsBrokenBetweenWords() {
        let words = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel"]
        let text = (0..<160).map { words[$0 % words.count] }.joined(separator: " ")
        #expect(text.count > 2 * AIVoiceTextParts.sentenceCeiling - 100)
        let parts = AIVoiceTextParts.split(text)
        #expect(parts.count >= 2)
        #expect(parts.allSatisfy { $0.count <= AIVoiceTextParts.sentenceCeiling }, "\(parts.map(\.count))")
        #expect(parts.joined(separator: " ") == text, "no word was cut in two")
        for part in parts {
            #expect(part.split(separator: " ").allSatisfy { words.contains(String($0)) }, "\(part)")
        }
    }

    /// A sentence over the 300-character grouping size but under the
    /// ceiling is sent whole, as one part: a part that starts mid-sentence
    /// is what the model reads worst. On the real model, clip 734's
    /// 342-character sentence broken in two lost "send-file and install
    /// finder service in --help" in 5 of 10 runs; kept whole, in 0 of 5.
    @Test func aSentenceUpToTheCeilingIsNeverBroken() {
        let sentence = "Published bundle verified: the signed catalog now points the remote package to the new version, "
            + "and downloading the tool archive from the release confirmed an exact SHA-256 match, valid code "
            + "signatures on both binaries, the send-file and install commands in the help output, and valid XML "
            + "property lists from the lint check."
        #expect(sentence.count > AIVoiceTextParts.maximumCharacters)
        #expect(sentence.count <= AIVoiceTextParts.sentenceCeiling)
        let text = "The release is out. " + sentence + " That is all for now."
        #expect(AIVoiceTextParts.split(text) == ["The release is out.", sentence, "That is all for now."])
    }

    /// Past the ceiling, a sentence is broken only at a comma, semicolon or
    /// colon, never at a plain word gap when a clause break will do, and
    /// into pieces no longer than the ceiling.
    @Test func aSentenceOverTheCeilingBreaksOnlyAtClauseBreaks() {
        let first = String(repeating: "word ", count: 70) + "and that closes the first clause;"
        let second = String(repeating: "more ", count: 50) + "until the second one ends,"
        let third = String(repeating: "last ", count: 30) + "and then it stops."
        let text = [first, second, third].joined(separator: " ")
        #expect(text.count > AIVoiceTextParts.sentenceCeiling)
        let parts = AIVoiceTextParts.split(text)
        #expect(parts.count >= 2, "\(parts)")
        #expect(parts.allSatisfy { $0.count <= AIVoiceTextParts.sentenceCeiling }, "\(parts.map(\.count))")
        #expect(parts.dropLast().allSatisfy { ",;:".contains($0.last!) }, "every break is a clause break: \(parts)")
        #expect(parts.joined(separator: " ") == text)
    }

    /// The ceiling keeps the run-on cap tight. What a run-on can add is a
    /// part's allowance less the speech it should take (its words at the
    /// voice's measured speed). For a part at the ceiling, in Narrator
    /// Velvet (2.58 words a second), that is under 30 s of ordinary prose
    /// and under 50 s of the densest digit-heavy text (every digit counts
    /// as a word), where a 1,345-character announcement sent whole, like
    /// clip 734, leaves 64 s: and clip 734 used all of its allowance.
    @Test func theCeilingKeepsEachPartsRunOnCapTight() {
        let velvet = 2.58
        func room(_ text: String) -> TimeInterval {
            AIVoiceSpeed.allowance(for: text, measuredWordsPerSecond: velvet).seconds
                - Double(AnnouncementTiming.spokenWords(in: text)) / velvet
        }
        func repeated(_ phrase: String, upTo count: Int) -> String {
            String(String(repeating: phrase, count: count / phrase.count + 1).prefix(count))
        }
        let ceiling = AIVoiceTextParts.sentenceCeiling
        let prose = repeated("The quick brown fox jumps over the lazy dog, ", upTo: ceiling)
        let digits = repeated("PR #6182 passed 19/19 checks and 0.1.77 shipped, ", upTo: ceiling)
        let whole = repeated("PR #6182 passed its checks and the release shipped to the catalog, ", upTo: 1_345)
        #expect(room(prose) < 30, "\(room(prose))")
        #expect(room(digits) < 50, "\(room(digits))")
        #expect(room(whole) > 60, "\(room(whole))")
    }

    @Test func aWordLongerThanAPartIsKeptWhole() {
        let link = "https://example.com/" + String(repeating: "x", count: 400)
        let text = "Here is the link you asked for. " + link + " is where it lives. That is all."
        let parts = AIVoiceTextParts.split(text)
        #expect(parts.contains { $0.contains(link) }, "\(parts)")
        #expect(parts.joined(separator: " ") == text)
    }

    @Test func everyPartIsCopiedVerbatimFromTheText() {
        let text = longAnnouncement.replacingOccurrences(of: ". ", with: ".  ")
            .replacingOccurrences(of: "Worktree", with: "\n- Worktree")
        let parts = AIVoiceTextParts.split(text)
        #expect(parts.count > 1)
        #expect(parts.allSatisfy { text.contains($0) })
        #expect(parts.allSatisfy { $0 == $0.trimmingCharacters(in: .whitespacesAndNewlines) })
    }
}

// MARK: - Speaking in parts

/// What happened, in order, across the fake server and the fake player.
private final class Events: @unchecked Sendable {
    private let lock = NSLock()
    private var _all: [String] = []
    var all: [String] { lock.withLock { _all } }
    func add(_ event: String) { lock.withLock { _all.append(event) } }
}

/// A fake server: records each request's `input` and `max_tokens`, in order,
/// and answers with `answer(number, input)` (numbered from 1).
private final class PartsServer: AIVoiceStreaming, @unchecked Sendable {
    struct Sent { let input: String; let maxTokens: Int? }
    private let lock = NSLock()
    private var _sent: [Sent] = []
    private var _closed: Set<Int> = []
    let events: Events
    let answer: @Sendable (Int, String, PartsServer) -> AIVoiceAudioStream
    init(events: Events, answer: @escaping @Sendable (Int, String, PartsServer) -> AIVoiceAudioStream) {
        self.events = events
        self.answer = answer
    }
    var sent: [Sent] { lock.withLock { _sent } }
    func closed(_ number: Int) -> Bool { lock.withLock { _closed.contains(number) } }
    func close(_ number: Int) { lock.withLock { _ = _closed.insert(number) } }

    func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        let body = (try? JSONSerialization.jsonObject(with: request.httpBody ?? Data())) as? [String: Any] ?? [:]
        let input = body["input"] as? String ?? ""
        let number: Int = lock.withLock {
            _sent.append(Sent(input: input, maxTokens: body["max_tokens"] as? Int))
            return _sent.count
        }
        events.add("request \(number)")
        return answer(number, input, self)
    }

    /// `seconds` of audio, then the end.
    static func audio(seconds: Int) -> AIVoiceAudioStream {
        AIVoiceAudioStream(AsyncThrowingStream { c in
            for _ in 0..<seconds { c.yield(oneSecond) }
            c.finish()
        })
    }

    /// Audio second after second, by a producer of its own, until the stream
    /// is closed (recorded as `number`'s close) or `upTo` seconds; with
    /// `upTo: 1, thenHang: true`, one second and then nothing, never ending.
    static func running(_ number: Int, server: PartsServer, upTo: Int, thenHang: Bool = false) -> AIVoiceAudioStream {
        AIVoiceAudioStream.make { c in
            let open = OpenFlag()
            c.onTermination = { _ in
                open.close()
                server.close(number)
            }
            Thread {
                for _ in 0..<upTo {
                    guard open.isOpen, case .enqueued = c.yield(oneSecond) else { return }
                    usleep(500)
                }
                if thenHang {
                    while open.isOpen { usleep(1_000) }
                    return
                }
                c.finish()
            }.start()
        }
    }

    static let oneSecond = Data(repeating: 0x10, count: AIVoiceAudio.sampleRate * AIVoiceAudio.bytesPerSample)
}

private final class OpenFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var open = true
    var isOpen: Bool { lock.withLock { open } }
    func close() { lock.withLock { open = false } }
}

/// Takes the audio at once; it is "heard" only when told to finish, as the
/// real player's `finish` returns only once everything has been heard.
private final class PartsPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var _bytes = 0
    private var _stopped = false
    private var observer: PlaybackObserving?
    let events: Events
    init(events: Events) { self.events = events }
    var bytes: Int { lock.withLock { _bytes } }
    var stopped: Bool { lock.withLock { _stopped } }
    func observe(_ observer: PlaybackObserving) { lock.withLock { self.observer = observer } }
    func enqueue(_ pcm: Data) throws { lock.withLock { _bytes += pcm.count } }
    func finish() async throws {
        let (bytes, observer) = lock.withLock { (_bytes, self.observer) }
        observer?.bufferPlayed(frames: bytes / AIVoiceAudio.bytesPerSample)
        events.add("heard")
    }
    func stop() { lock.withLock { _stopped = true } }
}

private final class Counter: @unchecked Sendable {
    private let lock = NSLock()
    private var n = 0
    var value: Int { lock.withLock { n } }
    func add() { lock.withLock { n += 1 } }
}

private struct StockServer: AIVoiceHTTP {
    func send(_ request: URLRequest) async throws -> (Data, Int) {
        (try JSONSerialization.data(withJSONObject: ["object": "list", "data": [["id": AIVoiceModel.stock.id]]]), 200)
    }
}

private final class NoLaunching: AIVoiceLaunching, @unchecked Sendable {
    func launchSupervisor(arguments: [String]) throws {}
}

private func scratchFolder() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("parts-\(UUID().uuidString.prefix(8))", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

/// A runtime whose supervisor looks alive (the test holds its lock) with the
/// stock model loaded.
private func readyRuntime(_ root: URL) throws -> (AIVoiceRuntime, LiveLock) {
    let layout = AIVoiceLayout(root: root.appendingPathComponent("rt"))
    let held = try LiveLock.hold(at: layout.supervisorLock)
    let record = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date())
    try AIVoiceRuntime.encoder.encode(record).write(to: layout.serverFile)
    return (AIVoiceRuntime(layout: layout, supported: true, http: StockServer(),
                           launcher: NoLaunching(), home: root, environment: [:]), held)
}

/// Aiden's measured speed, which sizes each part's allowance.
private let aiden = AIVoiceSpeed.stockWordsPerSecond["aiden"]!

private func bytes(seconds: TimeInterval) -> Int {
    Int((seconds * Double(AIVoiceAudio.sampleRate)).rounded()) * AIVoiceAudio.bytesPerSample
}

@Suite struct AIVoiceSpeakingInPartsTests {
    fileprivate struct Rig {
        let root: URL
        let held: LiveLock
        let events = Events()
        let players = Counter()
        let clips: SpokenClipStore
        let player: PartsPlayer
        let server: PartsServer
        let speaker: AIVoiceSpeaker

        init(answer: @escaping @Sendable (Int, String, PartsServer) -> AIVoiceAudioStream) throws {
            root = try scratchFolder()
            let (runtime, held) = try readyRuntime(root)
            self.held = held
            clips = SpokenClipStore(root: root.appendingPathComponent("spoken-clips"), log: { _ in })
            let player = PartsPlayer(events: events)
            self.player = player
            server = PartsServer(events: events, answer: answer)
            let players = self.players
            speaker = AIVoiceSpeaker(
                runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                streamer: server, makePlayer: { players.add(); return player },
                pacing: .fixedPrebuffer, log: { _ in }, clips: clips)
        }

        func speak(_ text: String) async throws {
            try await SpokenClipContext.$keep.withValue(true) {
                try await speaker.speak(text, voiceID: "aiden") { _ in }
            }
        }
    }

    @Test func aLongTextIsSentAsOneRequestPerPartEachWithItsOwnMaxTokens() async throws {
        let rig = try Rig { _, _, _ in PartsServer.audio(seconds: 1) }
        defer { rig.held.release() }
        try await rig.speak(longAnnouncement)
        let parts = AIVoiceTextParts.parts(of: longAnnouncement)
        #expect(parts.count >= 5)
        #expect(rig.server.sent.map(\.input) == parts)
        let whole = AIVoiceSpeed.allowance(for: longAnnouncement, measuredWordsPerSecond: aiden).tokens
        for (sent, part) in zip(rig.server.sent, parts) {
            #expect(sent.maxTokens == AIVoiceSpeed.allowance(for: part, measuredWordsPerSecond: aiden).tokens)
            #expect(sent.maxTokens ?? .max < whole / 2, "each part's cap is far tighter than the whole text's")
        }
        #expect(rig.player.bytes == parts.count * PartsServer.oneSecond.count, "every part was played")
        #expect(rig.players.value == 1, "one player for the whole announcement")
        let clip = try #require(rig.clips.list().first)
        #expect(rig.clips.list().count == 1, "one clip per announcement")
        #expect(clip.outcome == .finished)
        #expect(clip.receivedSeconds == Double(parts.count), "the parts' audio, concatenated")
    }

    @Test func aShortTextIsOneRequestAsBefore() async throws {
        let rig = try Rig { _, _, _ in PartsServer.audio(seconds: 1) }
        defer { rig.held.release() }
        try await rig.speak("Hello there.")
        #expect(rig.server.sent.map(\.input) == ["Hello there."])
        #expect(rig.server.sent.first?.maxTokens == AIVoiceSpeed.allowance(for: "Hello there.", measuredWordsPerSecond: aiden).tokens)
        #expect(rig.player.bytes == PartsServer.oneSecond.count)
    }

    /// The third part never stops (as Qwen3-TTS sometimes does not): it is cut
    /// at its own allowance, its stream is closed, and the parts after it are
    /// still asked for and played.
    @Test func aPartThatRunsOnIsCutAtItsOwnAllowanceAndTheRestStillPlays() async throws {
        let parts = AIVoiceTextParts.parts(of: longAnnouncement)
        let runsOn = parts[2]
        let rig = try Rig { number, input, server in
            input == runsOn ? PartsServer.running(number, server: server, upTo: 600) : PartsServer.audio(seconds: 1)
        }
        defer { rig.held.release() }
        try await rig.speak(longAnnouncement)
        let allowance = AIVoiceSpeed.allowance(for: runsOn, measuredWordsPerSecond: aiden).seconds
        #expect(allowance < 60, "\(allowance)")
        #expect(rig.server.sent.map(\.input) == parts, "the parts after the run-on were still asked for")
        #expect(rig.server.closed(3), "the run-on part's stream was closed at its cut")
        #expect(rig.player.bytes == (parts.count - 1) * PartsServer.oneSecond.count + bytes(seconds: allowance))
        let clip = try #require(rig.clips.list().first)
        #expect(clip.outcome == .ranOn)
        #expect(abs(clip.receivedSeconds - (Double(parts.count - 1) + allowance)) < 1e-6, "\(clip.receivedSeconds)")
    }

    /// Every part is asked for before any audio has been heard: the next part
    /// is fetched while the one before it plays, not after it finished.
    @Test func thePartsAreRequestedAheadOfPlayback() async throws {
        let rig = try Rig { _, _, _ in PartsServer.audio(seconds: 3) }
        defer { rig.held.release() }
        try await rig.speak(longAnnouncement)
        let count = AIVoiceTextParts.parts(of: longAnnouncement).count
        #expect(count > 1)
        #expect(rig.events.all == (1...count).map { "request \($0)" } + ["heard"], "\(rig.events.all)")
        #expect(rig.players.value == 1, "the parts play back to back on one player")
    }

    /// A cancel while the second part streams closes it, stops the player and
    /// asks for no more parts.
    @Test func aCancelClosesThePartBeingReadAndAsksForNoMore() async throws {
        let rig = try Rig { number, _, server in
            number == 2 ? PartsServer.running(number, server: server, upTo: 1, thenHang: true) : PartsServer.audio(seconds: 1)
        }
        defer { rig.held.release() }
        let speaking = Task { try await rig.speak(longAnnouncement) }
        await until { rig.server.sent.count == 2 && rig.player.bytes >= 2 * PartsServer.oneSecond.count }
        speaking.cancel()
        await #expect(throws: CancellationError.self) { try await speaking.value }
        await until { rig.server.closed(2) }
        #expect(rig.server.sent.count == 2, "no part after the cancel was asked for")
        #expect(rig.player.stopped)
        #expect(try #require(rig.clips.list().first).outcome == .cancelled)
    }

    /// The Colab work session runs the same model: a long text goes to it in
    /// the same parts.
    @Test func theColabPathSendsTheSameParts() async throws {
        let root = try scratchFolder()
        let events = Events()
        let remote = PartsServer(events: events) { _, _, _ in PartsServer.audio(seconds: 1) }
        let session = ColabTTSSessionInfo(
            sessionName: "parts", accelerator: .l4, model: .qwen3TtsBf16, localPort: 55112, remotePort: 8765,
            sshPID: 1, createdAt: Date(), expiresAt: Date().addingTimeInterval(3600),
            healthURLString: "http://127.0.0.1:55112/health")
        let player = PartsPlayer(events: events)
        let speaker = AIVoiceSpeaker(
            runtime: AIVoiceRuntime(layout: AIVoiceLayout(root: root.appendingPathComponent("rt")), supported: false),
            store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
            remoteStreamer: remote, activeColabSession: { session }, makePlayer: { player },
            pacing: .fixedPrebuffer, log: { _ in })
        try await speaker.speak(longAnnouncement, voiceID: "aiden") { _ in }
        let parts = AIVoiceTextParts.parts(of: longAnnouncement)
        #expect(parts.count > 1)
        #expect(remote.sent.map(\.input) == parts)
        for (sent, part) in zip(remote.sent, parts) {
            #expect(sent.maxTokens == AIVoiceSpeed.allowance(for: part, measuredWordsPerSecond: aiden).tokens)
        }
        #expect(player.bytes == parts.count * PartsServer.oneSecond.count)
    }
}
