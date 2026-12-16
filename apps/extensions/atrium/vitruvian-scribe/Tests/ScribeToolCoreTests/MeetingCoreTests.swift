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

import ColabGPU
import Foundation
#if canImport(FoundationNetworking)
import FoundationNetworking
#endif
import VitruvianToolKit
import VitruvianToolProtocol
import XCTest

@testable import ScribeToolCore

// MARK: - Helpers

private func tone(seconds: Double, amplitude: Float = 0.3) -> [Float] {
    let count = Int(seconds * 16_000)
    return (0..<count).map { amplitude * sin(Float($0) * 2 * .pi * 440 / 16_000) }
}

/// Speech-like sound: 200 ms bursts with 40 ms gaps, as syllables leave. A steady tone is not
/// speech to the segmenter for long: its noise floor rises to meet it.
private func speech(seconds: Double) -> [Float] {
    let count = Int(seconds * 16_000)
    var out = [Float](repeating: 0, count: count)
    let step: Float = 2 * Float.pi * 440 / 16_000
    for i in 0..<count where (i / 320) % 12 < 10 {
        out[i] = 0.3 * sin(Float(i) * step)
    }
    return out
}

private func silence(seconds: Double) -> [Float] {
    [Float](repeating: 0, count: Int(seconds * 16_000))
}

private func tempFolder(_ name: String = #function) throws -> URL {
    let url = FileManager.default.temporaryDirectory
        .appendingPathComponent("scribe-meetings-tests", isDirectory: true)
        .appendingPathComponent("\(name.filter { $0.isLetter || $0.isNumber })-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func segment(_ id: Int64, _ track: MeetingTrack, _ start: Int64, _ end: Int64, _ text: String,
                     speaker: String? = nil, echo: Bool = false) -> MeetingSegment {
    MeetingSegment(id: id, meetingID: "m", track: track, startMs: start, endMs: end, text: text,
                   speaker: speaker, isEcho: echo)
}

private let fixedStart = Date(timeIntervalSince1970: 1_797_000_000)

private func meeting(title: String = "Weekly sync", durationMs: Int64 = 5_000) -> MeetingRecord {
    MeetingRecord(id: "m", title: title, startedAt: fixedStart,
                  endedAt: fixedStart.addingTimeInterval(Double(durationMs) / 1_000), status: .ready,
                  modelID: "parakeet-unified-en-0.6b")
}

private final class MeetingTestHost: ScribeHost, @unchecked Sendable {
    let lock = NSLock()
    var language = "en"
    var storage: [String: JSONValue] = [:]
    var messages: [String] = []
    var copied: [String] = []
    var opened: [String] = []
    var statuses: [ScribeIslandStatus] = []
    var renders: [(String, UITree)] = []
    var queued: [@Sendable () -> Void] = []

    func value(_ key: String) -> JSONValue? { lock.withLock { storage[key] } }
    func setValue(_ value: JSONValue, for key: String) { lock.withLock { storage[key] = value } }
    func showMessage(_ message: String, icon: String) { lock.withLock { messages.append(message) } }
    func open(_ url: String) -> Bool { lock.withLock { opened.append(url) }; return true }
    func paste(_ text: String) -> PasteOutcome { .pasted }
    func copyText(_ text: String) -> Bool { lock.withLock { copied.append(text) }; return true }
    func status(_ status: ScribeIslandStatus) { lock.withLock { statuses.append(status) } }
    func render(panel: String, _ tree: UITree) { lock.withLock { renders.append((panel, tree)) } }
    func setRunnable(_ commands: [String]) {}
    func supports(_ feature: ProtocolFeature) -> Bool { true }
    func log(_ message: String) {}
    func scheduleOnToolThread(_ work: @escaping @Sendable () -> Void) { lock.withLock { queued.append(work) } }

    /// Runs queued tool-thread work on the test's thread, as the tool's loop would.
    func pump() {
        while true {
            let batch: [@Sendable () -> Void] = lock.withLock {
                let copy = queued
                queued.removeAll()
                return copy
            }
            if batch.isEmpty { return }
            batch.forEach { $0() }
        }
    }

    /// Pumps until `condition` holds or `timeout` passes.
    @discardableResult
    func wait(timeout: TimeInterval = 15, until condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            pump()
            if condition() { return true }
            Thread.sleep(forTimeInterval: 0.01)
        }
        pump()
        return condition()
    }
}

private final class FakeTrackCapture: AudioCapturing, SystemAudioCapturing, @unchecked Sendable {
    let lock = NSLock()
    var callback: (@Sendable ([Float]) -> Void)?
    var supported = true
    var sound = true
    var stopped = false

    var isSupported: Bool { supported }
    var heardSound: Bool { sound }

    func emit(_ samples: [Float]) {
        let send = lock.withLock { callback }
        stride(from: 0, to: samples.count, by: 1_600).forEach { start in
            send?(Array(samples[start..<min(samples.count, start + 1_600)]))
        }
    }

    // Microphone
    func microphonePermission() -> MicrophonePermissionStatus { .authorized }
    func availableInputDevices() -> [AudioInputDevice] { [] }
    func startCapture(deviceUID: String?, onSamples: @escaping @Sendable ([Float]) -> Void) throws -> String {
        lock.withLock { callback = onSamples }
        return "Test Microphone"
    }
    func stopCapture() -> [Float] {
        lock.withLock {
            callback = nil
            stopped = true
        }
        return []
    }
    func cancelCapture() { _ = stopCapture() }

    // System audio
    func start(onSamples: @escaping @Sendable ([Float]) -> Void) throws {
        lock.withLock { callback = onSamples }
    }
    func stop() {
        lock.withLock {
            callback = nil
            stopped = true
        }
    }
}

private final class FakeMeetingEngine: TranscriptionEngine, @unchecked Sendable {
    let lock = NSLock()
    var reply = "let's ship the release on friday"
    var turns: [WorkerSpeakerSegment] = []
    var batches = 0
    var diarized: [String] = []
    var shutdowns = 0

    func ensureRuntime(onProgress: @escaping @Sendable (Double) -> Void) throws -> URL { URL(fileURLWithPath: "/dev/null") }
    func loadModel(modelPath: String) throws -> LoadedModelInfo {
        LoadedModelInfo(path: modelPath, architecture: "test", variant: "test", backend: "CPU",
                        supportsStreaming: false, supportsLanguageDetect: false, languages: ["en"])
    }
    func transcribeBatch(modelPath: String, pcm: [Float], language: String?, useVad: Bool,
                         vadModelPath: String?) throws -> String {
        lock.withLock {
            batches += 1
            return reply
        }
    }
    func streamBegin(modelPath: String, language: String?) throws -> LoadedModelInfo { try loadModel(modelPath: modelPath) }
    func streamFeed(pcm: [Float]) throws -> String { "" }
    func streamFinalize() throws -> String { "" }
    func streamReset() {}
    func shutdown() { lock.withLock { shutdowns += 1 } }
    func diarize(modelPath: String, audioPath: String) throws -> [WorkerSpeakerSegment] {
        lock.withLock {
            diarized.append(audioPath)
            return turns
        }
    }
}

private final class FakeGenerator: MeetingTextGenerating, @unchecked Sendable {
    let lock = NSLock()
    let limit: Int
    var prompts: [(String, String)] = []
    var reply = """
        {"title": "Release planning", "summary": "The team agreed to ship on Friday.", "keyPoints": ["Ship Friday"],
         "decisions": ["Release on Friday"], "actionItems": [{"task": "Tag the release", "owner": "You"}],
         "chapters": [{"start": "00:00", "title": "Release date"}]}
        """

    init(limit: Int = 100_000) {
        self.limit = limit
    }

    var credit: String { "Test provider" }
    var maxTranscriptChars: Int { limit }

    func generate(instructions: String, prompt: String) async throws -> String {
        lock.withLock {
            prompts.append((instructions, prompt))
            return instructions == MeetingNotesWriter.partInstructions ? "- [00:00] a point" : reply
        }
    }
}

private struct FakeActivity: AudioActivityProbing {
    let box: Box

    final class Box: @unchecked Sendable {
        let lock = NSLock()
        var value: [AudioProcessActivity] = []
    }

    func activity() -> [AudioProcessActivity] { box.lock.withLock { box.value } }
}

private final class FakeMeetingDownloader: ModelDownloading, @unchecked Sendable {
    var started: [String] = []
    func startDownload(model: CatalogModel, onProgress: @escaping @Sendable (Double, String) -> Void,
                       onComplete: @escaping @Sendable (Result<URL, Error>) -> Void) {
        started.append(model.id)
    }
    func cancel() {}
}

private struct FakeMeetingColab: ColabBatchTranscribing {
    func checkAvailability() async -> ColabCLIAvailability { .notInstalled(installHint: "test") }
    func transcribe(options: ColabBatchOptions, onProgress: (@Sendable (String, Double?) -> Void)?) async throws
        -> ColabBatchTranscriptResult {
        ColabBatchTranscriptResult(
            segments: [
                ColabBatchSegment(speaker: "SPEAKER_01", start: 0, end: 2, text: "Hello from Ana."),
                ColabBatchSegment(speaker: "SPEAKER_00", start: 2, end: 4, text: "And Bob here."),
            ],
            formattedText: "", rawText: "", durationMs: 4_000, detectedLanguage: "en", modelID: "colab:test",
            diarized: true)
    }
}

private final class FakeCalendar: CalendarProbing, @unchecked Sendable {
    let lock = NSLock()
    var accessValue: CalendarAccess = .granted
    var events: [CalendarMeeting] = []
    var requests = 0

    var access: CalendarAccess { lock.withLock { accessValue } }
    func requestAccess(_ done: @escaping @Sendable (Bool) -> Void) {
        lock.withLock {
            requests += 1
            accessValue = .granted
        }
        done(true)
    }
    func meetings(from: Date, to: Date) -> [CalendarMeeting] {
        lock.withLock { events.filter { $0.end > from && $0.start < to } }
    }
}

private final class FakeWebCalls: WebCallProbing, @unchecked Sendable {
    let lock = NSLock()
    var results: [String: WebCallProbeResult] = [:]
    var asked: [String] = []

    func probe(browser bundleID: String) async -> WebCallProbeResult {
        lock.withLock {
            asked.append(bundleID)
            return results[bundleID] ?? .read(nil)
        }
    }
}

private final class MutableClock: @unchecked Sendable {
    let lock = NSLock()
    var now = fixedStart
    func advance(_ seconds: TimeInterval) { lock.withLock { now = now.addingTimeInterval(seconds) } }
    var read: @Sendable () -> Date { { [self] in lock.withLock { now } } }
}

/// A controller with fakes everywhere: catalog, store, audio, worker, notes.
private struct MeetingFixture {
    let folder: URL
    let host = MeetingTestHost()
    let microphone = FakeTrackCapture()
    let system = FakeTrackCapture()
    let engine = FakeMeetingEngine()
    let generator = FakeGenerator()
    let activity = FakeActivity(box: FakeActivity.Box())
    let downloader = FakeMeetingDownloader()
    let calendar = FakeCalendar()
    let webCalls = FakeWebCalls()
    let store: SQLiteMeetingStore
    let settingsStore: MeetingSettingsStore
    let controller: MeetingController

    init(name: String = #function, settings: MeetingSettings? = nil,
         clock: @escaping @Sendable () -> Date = { Date() }) throws {
        folder = try tempFolder(name)
        let model = CatalogModel(id: ModelCatalog.defaultModelID, name: "Parakeet", description: "", repository: "x/y",
                                 revision: "r", files: ["Q8_0": ModelFileVariant(filename: "m.gguf", size: 1, sha256: "0")])
        let speakerModel = CatalogModel(id: MeetingSettings.defaultDiarizationModel, name: "Nemotron", description: "",
                                        repository: "x/d", revision: "r", role: "diarize",
                                        files: ["Q8_0": ModelFileVariant(filename: "d.gguf", size: 1, sha256: "0")])
        let resolver = ModelResolver(dataFolder: folder, huggingFaceHubDir: folder.appendingPathComponent("hf"),
                                     bundleRoot: folder.appendingPathComponent("bundle"))
        for item in [model, speakerModel] {
            let file = resolver.toolDataDestination(for: item)!
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data("gguf".utf8).write(to: file)
        }
        store = try SQLiteMeetingStore(folder: folder.appendingPathComponent("meetings"))
        settingsStore = MeetingSettingsStore(dataFolder: folder)
        var chosen = settings ?? MeetingSettings()
        if settings == nil {
            chosen.exportFolder = folder.appendingPathComponent("export").path
            chosen.compressAudio = false
            chosen.summaryProvider = .anthropic
            chosen.detection = .offer
        }
        try settingsStore.save(chosen)
        let mic = microphone
        let tap = system
        let worker = engine
        let notes = generator
        let environment = MeetingEnvironment(
            store: store, settingsStore: settingsStore, secrets: SecretStore(dataFolder: folder, environment: [:]),
            makeMicrophone: { mic }, makeSystemAudio: { tap }, makeEngine: { worker }, activity: activity,
            downloader: downloader, colab: FakeMeetingColab(),
            makeGenerator: { _, _, _ in notes }, appleIntelligenceAvailable: { false },
            systemAudioPermission: { .unknown }, calendar: calendar, webCalls: webCalls,
            toolExecutable: "/tmp/scribe/bin/tool", home: folder
        )
        controller = MeetingController(host: host, env: environment, catalog: ModelCatalog(models: [model, speakerModel]),
                                       resolver: resolver, clock: clock)
    }
}

// MARK: - Tests

final class MeetingCoreTests: XCTestCase {
    // MARK: Segmenter

    func testSegmenterKeepsShortSpeechUntilFlush() {
        var segmenter = UtteranceSegmenter()
        XCTAssertTrue(segmenter.append(tone(seconds: 1) + silence(seconds: 1)).isEmpty)
        let tail = segmenter.flush()
        XCTAssertEqual(tail?.startSample, 0)
        XCTAssertEqual(tail?.samples.count, 32_000)
        XCTAssertNil(segmenter.flush())
    }

    func testSegmenterCutsAtAPauseAfterThreeSeconds() {
        var segmenter = UtteranceSegmenter()
        let pieces = segmenter.append(tone(seconds: 4) + silence(seconds: 1))
        XCTAssertEqual(pieces.count, 1)
        let length = pieces.first?.samples.count ?? 0
        // 4 s of speech plus half of the 600 ms pause that ended it.
        XCTAssertEqual(Double(length), 4.3 * 16_000, accuracy: 960)
        XCTAssertNil(segmenter.flush(), "the trailing silence holds no speech")
    }

    func testSegmenterCutsLongSpeechAtFourteenSeconds() {
        var segmenter = UtteranceSegmenter()
        let pieces = segmenter.append(speech(seconds: 20))
        XCTAssertEqual(pieces.map(\.samples.count), [224_000])
        let tail = segmenter.flush()
        XCTAssertEqual(tail?.startSample, 224_000)
        XCTAssertEqual(tail?.samples.count, 96_000)
        XCTAssertEqual(tail?.startMs, 14_000)
    }

    func testSegmenterCutsLongSpeechAtABreath() {
        var segmenter = UtteranceSegmenter()
        // 300 ms is too short a pause to end a piece, but it is the breath to cut at past 14 s.
        let pieces = segmenter.append(speech(seconds: 10) + silence(seconds: 0.3) + speech(seconds: 6))
        XCTAssertEqual(pieces.count, 1)
        XCTAssertEqual(Double(pieces.first?.samples.count ?? 0), 10.1 * 16_000, accuracy: 1_600)
    }

    func testSegmenterDropsSilenceAndKeepsTheTimeline() {
        var segmenter = UtteranceSegmenter()
        XCTAssertTrue(segmenter.append(silence(seconds: 5)).isEmpty)
        let pieces = segmenter.append(tone(seconds: 4) + silence(seconds: 1))
        XCTAssertEqual(pieces.count, 1)
        // The piece starts 300 ms before the speech, which began at 5 s.
        XCTAssertEqual(Double(pieces[0].startMs), 4_700, accuracy: 40)
    }

    // MARK: Echo

    func testEchoFilterCatchesCopiedWordsNearby() {
        let heard = [EchoFilter.Span(startMs: 1_000, endMs: 4_000, text: "We should ship the release on Friday.")]
        XCTAssertTrue(EchoFilter.isEcho(.init(startMs: 1_200, endMs: 3_800, text: "ship the release"), heard: heard))
        XCTAssertTrue(EchoFilter.isEcho(.init(startMs: 3_000, endMs: 4_200, text: "on Friday"), heard: heard),
                      "the last words of their turn")
        XCTAssertFalse(EchoFilter.isEcho(.init(startMs: 1_200, endMs: 3_800, text: "I disagree completely with that"),
                                         heard: heard))
        XCTAssertFalse(EchoFilter.isEcho(.init(startMs: 9_000, endMs: 10_000, text: "ship the release"), heard: heard),
                       "too far away in time")
        XCTAssertFalse(EchoFilter.isEcho(.init(startMs: 1_200, endMs: 1_500, text: "Friday"), heard: heard),
                       "one word is never an echo")
    }

    // MARK: Speakers

    func testSpeakerAssignmentByOverlapThenNearestThenRenumbered() {
        let turns = [
            WorkerSpeakerSegment(startMs: 0, endMs: 5_000, speaker: 2),
            WorkerSpeakerSegment(startMs: 5_000, endMs: 9_000, speaker: 1),
        ]
        let assigned = SpeakerAssigner.assign([(startMs: 100, endMs: 4_000), (startMs: 4_800, endMs: 8_000),
                                               (startMs: 9_500, endMs: 9_800), (startMs: 20_000, endMs: 21_000)],
                                              turns: turns)
        XCTAssertEqual(assigned, [2, 1, 1, nil])
        let (labels, count) = SpeakerAssigner.renumber(assigned)
        XCTAssertEqual(labels, [1, 2, 2, nil])
        XCTAssertEqual(count, 2)
    }

    // MARK: Formats

    func testLiveSpeakerTrackerKeepsNumbersAcrossWindows() {
        var tracker = LiveSpeakerTracker()
        // First window, 0-20 s: Ana, Bob, Ana.
        tracker.merge(windowTurns: [WorkerSpeakerSegment(startMs: 0, endMs: 8_000, speaker: 1),
                                    WorkerSpeakerSegment(startMs: 8_000, endMs: 14_000, speaker: 2),
                                    WorkerSpeakerSegment(startMs: 14_000, endMs: 20_000, speaker: 1)],
                      windowStartMs: 0, windowEndMs: 20_000)
        XCTAssertEqual(tracker.speakerCount, 2)
        // Second window, 10-40 s, overlapping the first: the diarizer numbers Bob 1 and Ana 2
        // this time, and Cy joins.
        tracker.merge(windowTurns: [WorkerSpeakerSegment(startMs: 0, endMs: 4_000, speaker: 1),
                                    WorkerSpeakerSegment(startMs: 4_000, endMs: 10_000, speaker: 2),
                                    WorkerSpeakerSegment(startMs: 10_000, endMs: 20_000, speaker: 3),
                                    WorkerSpeakerSegment(startMs: 20_000, endMs: 30_000, speaker: 2)],
                      windowStartMs: 10_000, windowEndMs: 40_000)
        XCTAssertEqual(tracker.speakerCount, 3, "only Cy gets a new number")
        XCTAssertEqual(tracker.turns.map(\.speaker), [1, 2, 2, 1, 3, 1],
                       "Ana stays 1 and Bob 2 although this window numbered them the other way round")
        XCTAssertEqual(tracker.turns[0], WorkerSpeakerSegment(startMs: 0, endMs: 8_000, speaker: 1),
                       "turns before the window are kept")
        XCTAssertEqual(tracker.turns[1], WorkerSpeakerSegment(startMs: 8_000, endMs: 10_000, speaker: 2),
                       "a turn the window starts inside is cut where it starts")
        let labels = SpeakerAssigner.assign([(startMs: 1_000, endMs: 5_000), (startMs: 11_000, endMs: 13_000),
                                             (startMs: 21_000, endMs: 29_000), (startMs: 31_000, endMs: 39_000)],
                                            turns: tracker.turns)
        XCTAssertEqual(labels, [1, 2, 3, 1])

        // A voice the windows do not share cannot be matched: it takes a new number, which the
        // pass over the whole call after Stop puts right.
        var apart = LiveSpeakerTracker()
        apart.merge(windowTurns: [WorkerSpeakerSegment(startMs: 0, endMs: 5_000, speaker: 1)],
                    windowStartMs: 0, windowEndMs: 5_000)
        apart.merge(windowTurns: [WorkerSpeakerSegment(startMs: 0, endMs: 5_000, speaker: 1)],
                    windowStartMs: 300_000, windowEndMs: 305_000)
        XCTAssertEqual(apart.speakerCount, 2)
    }

    func testClocksDurationsAndSubtitleTimes() {
        XCTAssertEqual(MeetingFormat.clock(0), "00:00")
        XCTAssertEqual(MeetingFormat.clock(61_000), "01:01")
        XCTAssertEqual(MeetingFormat.clock(6_783_000), "113:03")
        XCTAssertEqual(MeetingFormat.duration(3_725_000), "1:02:05")
        XCTAssertEqual(MeetingFormat.duration(65_000), "1:05")
        XCTAssertEqual(MeetingFormat.subtitleTime(3_723_004, separator: ","), "01:02:03,004")
        XCTAssertEqual(MeetingFormat.parseClock("1:02:03"), 3_723_000)
        XCTAssertEqual(MeetingFormat.parseClock("02:30"), 150_000)
        XCTAssertEqual(MeetingFormat.parseClock("45"), 45_000)
        XCTAssertNil(MeetingFormat.parseClock("soon"))
    }

    func testTurnsJoinOneSpeakerAndSkipEchoes() {
        let segments = [
            segment(1, .microphone, 0, 1_000, "Hi"),
            segment(2, .microphone, 1_500, 2_500, "there"),
            segment(3, .system, 3_000, 4_000, "Hello", speaker: "speaker1"),
            segment(4, .microphone, 3_100, 3_900, "Hello", echo: true),
        ]
        var record = meeting()
        record.speakerNames["speaker1"] = "Ana"
        let turns = MeetingFormat.turns(segments, meeting: record)
        XCTAssertEqual(turns.map(\.text), ["Hi there", "Hello"])
        XCTAssertEqual(turns.map(\.speakerName), ["You", "Ana"])

        let markdown = MeetingFormat.markdown(meeting: record, segments: segments, timeZone: TimeZone(identifier: "UTC")!)
        XCTAssertTrue(markdown.hasPrefix("# Weekly sync\n"))
        XCTAssertTrue(markdown.contains("- **Speakers:** You, Ana"))
        XCTAssertTrue(markdown.contains("## Transcript\n\n**You** · 00:00\nHi there\n\n**Ana** · 00:03\nHello"))

        XCTAssertTrue(MeetingFormat.srt(turns).hasPrefix("1\n00:00:00,000 --> 00:00:02,500\nYou: Hi there\n"))
        XCTAssertTrue(MeetingFormat.vtt(turns).hasPrefix("WEBVTT\n\n00:00:00.000 --> 00:00:02.500\n<v You>Hi there\n"))
        XCTAssertEqual(MeetingFormat.plainText(turns), "[00:00] You: Hi there\n[00:03] Ana: Hello")
    }

    func testMarkdownCarriesNotes() {
        var record = meeting()
        record.notes = MeetingNotes(title: "T", summary: "We agreed.", keyPoints: ["One"], decisions: ["Ship"],
                                    actionItems: [MeetingActionItem(task: "Tag it", owner: "Ana", due: "Friday")],
                                    chapters: [MeetingChapter(startMs: 90_000, title: "Budget", summary: "Numbers")],
                                    provider: SummaryProviderKind.appleIntelligence.rawValue, generatedAt: fixedStart)
        let markdown = MeetingFormat.markdown(meeting: record, segments: [])
        XCTAssertTrue(markdown.contains("<!-- scribe:notes -->\n## Summary\n\nWe agreed."))
        XCTAssertTrue(markdown.contains("- [ ] **Ana:** Tag it (due Friday)"))
        XCTAssertTrue(markdown.contains("- 01:30 Budget — Numbers"))
        XCTAssertTrue(markdown.contains("_Notes written by Apple Intelligence on this Mac;"))
        XCTAssertTrue(markdown.contains("_No speech was transcribed._"))
    }

    func testExportFileNamesAreSafeAndUnique() throws {
        let name = MeetingFormat.exportFileName(meeting: meeting(title: "A/B: test?"),
                                                timeZone: TimeZone(identifier: "UTC")!)
        XCTAssertTrue(name.hasSuffix(" A-B- test-.md"), name)
        XCTAssertFalse(name.contains("/"))
        let folder = try tempFolder()
        try Data().write(to: folder.appendingPathComponent("x.md"))
        XCTAssertEqual(MeetingFormat.uniqueURL(in: folder, fileName: "x.md").lastPathComponent, "x (2).md")
        XCTAssertEqual(MeetingFormat.uniqueURL(in: folder, fileName: "x.md",
                                               existing: folder.appendingPathComponent("x.md")).lastPathComponent, "x.md")
    }

    // MARK: Notes

    func testNotesParseJSONInFencesAndFallBackToText() {
        let reply = """
            ```json
            {"title": "Q4 sync", "summary": "We agreed.", "keyPoints": ["a", "b"], "decisions": ["ship"],
             "actionItems": [{"task": "Write doc", "owner": "Ana", "due": "Friday"}, "Call Bob"],
             "chapters": [{"start": "01:30", "title": "Budget"}, {"start": "00:00", "title": "Intro", "summary": "Hi"}]}
            ```
            """
        let notes = MeetingNotesWriter.parse(reply, provider: .anthropic, model: "claude-opus-5-5", now: fixedStart)
        XCTAssertEqual(notes.title, "Q4 sync")
        XCTAssertEqual(notes.keyPoints, ["a", "b"])
        XCTAssertEqual(notes.actionItems, [MeetingActionItem(task: "Write doc", owner: "Ana", due: "Friday"),
                                           MeetingActionItem(task: "Call Bob")])
        XCTAssertEqual(notes.chapters.map(\.title), ["Intro", "Budget"])
        XCTAssertEqual(notes.chapters.map(\.startMs), [0, 90_000])
        XCTAssertEqual(notes.provider, "anthropic")

        let plain = MeetingNotesWriter.parse("Just a summary.", provider: .ollama, model: nil, now: fixedStart)
        XCTAssertEqual(plain.summary, "Just a summary.")
        XCTAssertTrue(plain.keyPoints.isEmpty)
    }

    func testNotesFitOneCallOrGoInParts() async throws {
        var segments: [MeetingSegment] = []
        for i in 0..<60 {
            let track: MeetingTrack = i % 2 == 0 ? .microphone : .system
            let start = Int64(i) * 5_000
            let line = "This is line number \(i) about the quarterly roadmap and its risks."
            segments.append(segment(Int64(i), track, start, start + 4_000, line))
        }
        let roomy = FakeGenerator()
        let notes = try await MeetingNotesWriter.write(meeting: meeting(durationMs: 300_000), segments: segments,
                                                       generator: roomy, provider: .claudeCode, model: nil,
                                                       now: fixedStart)
        XCTAssertEqual(notes.title, "Release planning")
        XCTAssertEqual(roomy.prompts.count, 1)
        XCTAssertTrue(roomy.prompts[0].1.contains("[00:00] You: This is line number 0"))

        let small = FakeGenerator(limit: 1_000)
        _ = try await MeetingNotesWriter.write(meeting: meeting(durationMs: 300_000), segments: segments,
                                               generator: small, provider: .appleIntelligence, model: nil,
                                               now: fixedStart)
        let parts = small.prompts.filter { $0.0 == MeetingNotesWriter.partInstructions }.count
        XCTAssertGreaterThan(parts, 2)
        XCTAssertEqual(small.prompts.last?.0, MeetingNotesWriter.notesInstructions)
        XCTAssertTrue(small.prompts.allSatisfy { $0.1.count < 2_600 }, "every call fits the small model")
    }

    func testNotesNeedATranscript() async {
        do {
            _ = try await MeetingNotesWriter.write(meeting: meeting(), segments: [], generator: FakeGenerator(),
                                                   provider: .anthropic, model: nil, now: fixedStart)
            XCTFail("expected an error")
        } catch {
            XCTAssertEqual(error as? MeetingNotesError, .nothingToSummarize)
        }
    }

    func testAnthropicRequestUsesCurrentAPIAndFallbackOnlyWhereSupported() throws {
        let opus = try AnthropicGenerator(apiKey: "k", model: "claude-opus-5-5").request(instructions: "I", prompt: "P")
        XCTAssertEqual(opus.value(forHTTPHeaderField: "anthropic-version"), "2026-10-21")
        XCTAssertEqual(opus.value(forHTTPHeaderField: "x-api-key"), "k")
        XCTAssertEqual(opus.value(forHTTPHeaderField: "anthropic-beta"), "server-side-fallback-2026-07-01")
        let body = try JSONSerialization.jsonObject(with: opus.httpBody ?? Data()) as? [String: Any]
        XCTAssertEqual(body?["model"] as? String, "claude-opus-5-5")
        XCTAssertEqual(body?["fallbacks"] as? String, "default")
        XCTAssertEqual(body?["system"] as? String, "I")

        let haiku = try AnthropicGenerator(apiKey: "k", model: "claude-haiku-5-5").request(instructions: "I", prompt: "P")
        XCTAssertNil(haiku.value(forHTTPHeaderField: "anthropic-beta"))
        let haikuBody = try JSONSerialization.jsonObject(with: haiku.httpBody ?? Data()) as? [String: Any]
        XCTAssertNil(haikuBody?["fallbacks"])
    }

    func testCLIGeneratorsReadClaudeAndAgyJSON() throws {
        let claude = ColabCommandResult(exitCode: 0, stdout: #"{"type":"result","is_error":false,"result":"notes"}"#,
                                        stderr: "")
        XCTAssertEqual(try CLITextGenerator.read(claude, tool: .claude), "notes")
        let agy = ColabCommandResult(exitCode: 0, stdout: #"{"result":{"response":"agy notes"}}"#, stderr: "")
        XCTAssertEqual(try CLITextGenerator.read(agy, tool: .antigravity), "agy notes")
        let failed = ColabCommandResult(exitCode: 1, stdout: "", stderr: "not signed in")
        XCTAssertThrowsError(try CLITextGenerator.read(failed, tool: .antigravity))
        let args = CLITextGenerator(tool: .claude, executable: URL(fileURLWithPath: "/bin/echo"), model: "sonnet")
            .arguments(prompt: "x")
        XCTAssertEqual(args, ["-p", "--output-format", "json", "--model", "sonnet"])
    }

    func testProvidersSayWhatIsMissing() throws {
        let folder = try tempFolder()
        let secrets = SecretStore(dataFolder: folder, environment: [:])
        var settings = MeetingSettings()
        XCTAssertNil(MeetingNotesProviders.effectiveKind(settings, appleIntelligenceAvailable: false))
        XCTAssertEqual(MeetingNotesProviders.effectiveKind(settings, appleIntelligenceAvailable: true), .appleIntelligence)
        settings.summaryProvider = .off
        XCTAssertNil(MeetingNotesProviders.effectiveKind(settings, appleIntelligenceAvailable: true))
        XCTAssertThrowsError(try MeetingNotesProviders.generator(for: .openAI, settings: settings, secrets: secrets)) {
            XCTAssertTrue(($0 as? MeetingNotesError)?.errorDescription?.contains("API key") == true)
        }
        try secrets.setKey("sk-test-123456789", for: .openAI)
        let openAI = try MeetingNotesProviders.generator(for: .openAI, settings: settings, secrets: secrets)
        XCTAssertEqual(openAI.credit, "OpenAI (gpt-5-mini)")
        settings.ollamaBaseURL = "http://studio.local:11434/"
        let ollama = try MeetingNotesProviders.generator(for: .ollama, settings: settings, secrets: secrets)
        XCTAssertEqual((ollama as? OpenAICompatibleGenerator)?.baseURL.absoluteString, "http://studio.local:11434/v1")
    }

    // MARK: Settings and secrets

    func testSettingsDefaultsAndTolerantDecoding() throws {
        let defaults = MeetingSettings()
        XCTAssertEqual(defaults.retention, .forever)
        XCTAssertEqual(defaults.summaryProvider, .automatic)
        XCTAssertEqual(defaults.diarizationModel, "Nemotron-3-Diarization")
        XCTAssertTrue(defaults.autoExport)
        XCTAssertEqual(defaults.summaryModel(for: .anthropic), "claude-opus-5-5")
        XCTAssertEqual(defaults.exportFolderURL(home: URL(fileURLWithPath: "/Users/x")).path,
                       "/Users/x/Documents/Scribe Meetings")

        let json = #"{"retention":"week","summaryProvider":"bogus","autoExport":false,"exportFolder":"~/Notes"}"#
        let decoded = try JSONDecoder().decode(MeetingSettings.self, from: Data(json.utf8))
        XCTAssertEqual(decoded.retention, .week)
        XCTAssertEqual(decoded.summaryProvider, .automatic)
        XCTAssertFalse(decoded.autoExport)
        XCTAssertTrue(decoded.keepAudio)
        XCTAssertTrue(decoded.liveSpeakers && decoded.useCalendar && decoded.detectWebCalls,
                      "settings added later are on for an older file")
        XCTAssertEqual(decoded.exportFolderURL(home: URL(fileURLWithPath: "/Users/x")).path, "/Users/x/Notes")

        let folder = try tempFolder()
        let store = MeetingSettingsStore(dataFolder: folder)
        var changed = MeetingSettings()
        changed.summaryModels["anthropic"] = "claude-sonnet-5-5"
        try store.save(changed)
        XCTAssertEqual(store.load().summaryModel(for: .anthropic), "claude-sonnet-5-5")
    }

    func testSecretsAreOwnerOnlyMaskedAndFallBackToEnvironment() throws {
        let folder = try tempFolder()
        let secrets = SecretStore(dataFolder: folder, environment: ["OPENAI_API_KEY": "env-key"])
        try secrets.setKey("sk-abc12345678", for: .anthropic)
        XCTAssertEqual(secrets.key(for: .anthropic), "sk-abc12345678")
        XCTAssertTrue(secrets.hasSavedKey(for: .anthropic))
        let mode = try FileManager.default.attributesOfItem(atPath: secrets.fileURL.path)[.posixPermissions] as? NSNumber
        XCTAssertEqual(mode?.intValue, 0o600)
        XCTAssertEqual(secrets.key(for: .openAI), "env-key")
        XCTAssertFalse(secrets.hasSavedKey(for: .openAI))
        try secrets.setKey(nil, for: .anthropic)
        XCTAssertNil(secrets.key(for: .anthropic))
        XCTAssertEqual(SecretStore.masked("sk-abc12345678"), "sk-a…5678")
        XCTAssertNil(secrets.key(for: .claudeCode))
    }

    // MARK: Store

    func testStoreSavesListsSearchesAndDeletes() throws {
        let store = try SQLiteMeetingStore(folder: try tempFolder())
        let older = MeetingRecord(id: "aaa111", title: "Older", startedAt: fixedStart, status: .ready, modelID: "m")
        var newer = MeetingRecord(id: "bbb222", title: "Newer", startedAt: fixedStart.addingTimeInterval(3_600),
                                  status: .ready, modelID: "m")
        try store.save(older)
        try store.save(newer)
        newer.title = "Newer, renamed"
        try store.save(newer)
        XCTAssertEqual(try store.meetings(since: nil, limit: 10).map(\.title), ["Newer, renamed", "Older"])
        XCTAssertEqual(try store.meetings(since: fixedStart.addingTimeInterval(60), limit: 10).map(\.id), ["bbb222"])
        XCTAssertEqual(try store.resolve("latest")?.id, "bbb222")
        XCTAssertEqual(try store.resolve("aaa")?.id, "aaa111")
        XCTAssertNil(try store.resolve("zzz"))

        try store.appendSegment(meetingID: "aaa111", NewMeetingSegment(track: .system, startMs: 5_000, endMs: 6_000,
                                                                        text: "We ship on Friday"))
        let first = try store.appendSegment(meetingID: "aaa111",
                                            NewMeetingSegment(track: .microphone, startMs: 1_000, endMs: 2_000,
                                                              text: "Hello Friday team"))
        try store.appendSegment(meetingID: "aaa111", NewMeetingSegment(track: .microphone, startMs: 5_100, endMs: 5_900,
                                                                        text: "We ship on Friday", isEcho: true))
        XCTAssertEqual(try store.segments(meetingID: "aaa111").map(\.startMs), [1_000, 5_000, 5_100])

        var changed = first
        changed.speaker = "room1"
        try store.updateSegments([changed])
        XCTAssertEqual(try store.segments(meetingID: "aaa111").first?.speaker, "room1")

        let hits = try store.search("friday SHIP", since: nil, limit: 10)
        XCTAssertEqual(hits.map(\.segment.text), ["We ship on Friday"], "echoes are not search results")
        XCTAssertEqual(hits.first?.meeting.title, "Older")

        try store.replaceSegments(meetingID: "aaa111", with: [NewMeetingSegment(track: .system, startMs: 0, endMs: 1,
                                                                               text: "only")])
        XCTAssertEqual(try store.segments(meetingID: "aaa111").map(\.text), ["only"])
        try store.deleteMeeting(id: "aaa111")
        XCTAssertNil(try store.meeting(id: "aaa111"))
        XCTAssertTrue(try store.segments(meetingID: "aaa111").isEmpty)
    }

    func testRetentionExpiresOnlyFinishedMeetingsOldEnough() {
        let now = fixedStart.addingTimeInterval(10 * 86_400)
        let old = MeetingRecord(id: "old", title: "", startedAt: fixedStart, endedAt: fixedStart, status: .ready,
                                modelID: "m")
        let recent = MeetingRecord(id: "new", title: "", startedAt: now.addingTimeInterval(-3_600),
                                   endedAt: now.addingTimeInterval(-60), status: .ready, modelID: "m")
        let recording = MeetingRecord(id: "rec", title: "", startedAt: fixedStart, status: .recording, modelID: "m")
        XCTAssertTrue(MeetingRetention.forever.expired([old, recent, recording], now: now).isEmpty)
        XCTAssertEqual(MeetingRetention.week.expired([old, recent, recording], now: now).map(\.id), ["old"])
        XCTAssertEqual(MeetingRetention.month.expired([old, recent, recording], now: now).map(\.id), [])
    }

    // MARK: Detection

    func testWebCallsAreCallsNotLandingPages() {
        XCTAssertEqual(WebCallCatalog.service(for: "https://meet.google.com/abc-defg-hij?authuser=0"), "Google Meet")
        XCTAssertNil(WebCallCatalog.service(for: "https://meet.google.com/"))
        XCTAssertNil(WebCallCatalog.service(for: "https://meet.google.com/landing"))
        XCTAssertEqual(WebCallCatalog.service(for: "https://teams.microsoft.com/v2/"), "Microsoft Teams")
        XCTAssertEqual(WebCallCatalog.service(for: "https://app.zoom.us/wc/81234567890/join"), "Zoom")
        XCTAssertNil(WebCallCatalog.service(for: "https://zoom.us/pricing"))
        XCTAssertEqual(WebCallCatalog.service(for: "https://app.slack.com/huddle/T1/C2"), "Slack huddle")
        XCTAssertNil(WebCallCatalog.service(for: "https://app.slack.com/client/T1/C2"))
        XCTAssertNil(WebCallCatalog.service(for: "https://www.youtube.com/watch?v=x"))
        XCTAssertEqual(WebCallCatalog.service(inText: ["Weekly sync", "Join: <https://meet.google.com/abc-defg-hij>"]),
                       "Google Meet", "a link in an event's notes")
        XCTAssertEqual(WebCallCatalog.call(in: ["https://github.com", "https://meet.google.com/abc-defg-hij"]),
                       WebCall(service: "Google Meet", url: "https://meet.google.com/abc-defg-hij"))
        XCTAssertTrue(WebCallCatalog.canReadTabs(of: "com.apple.Safari"))
        XCTAssertFalse(WebCallCatalog.canReadTabs(of: "org.mozilla.firefox"))
    }

    func testAppleScriptProbeReadsAddressesAndRefusals() {
        XCTAssertNil(AppleScriptWebCallProbe.script(for: "org.mozilla.firefox"), "Firefox's tabs cannot be read")
        XCTAssertTrue(AppleScriptWebCallProbe.script(for: "com.google.Chrome")?
            .contains(#"tell application id "com.google.Chrome""#) == true)
        let tabs = ColabCommandResult(exitCode: 0, stdout: "https://github.com\nhttps://meet.google.com/abc-defg-hij\n",
                                      stderr: "")
        XCTAssertEqual(AppleScriptWebCallProbe.read(tabs),
                       .read(WebCall(service: "Google Meet", url: "https://meet.google.com/abc-defg-hij")))
        XCTAssertEqual(AppleScriptWebCallProbe.read(ColabCommandResult(exitCode: 0, stdout: "https://github.com\n",
                                                                       stderr: "")), .read(nil))
        let refused = ColabCommandResult(exitCode: 1, stdout: "",
                                         stderr: "execution error: Not authorized to send Apple events to Google Chrome. (-1743)")
        XCTAssertEqual(AppleScriptWebCallProbe.read(refused), .notAllowed)
        XCTAssertEqual(AppleScriptWebCallProbe.read(ColabCommandResult(exitCode: 1, stdout: "", stderr: "boom")),
                       .unavailable)
    }

    func testCalendarPickerTakesTheMeetingUnderWay() {
        let now = fixedStart
        let focus = CalendarMeeting(id: "f", title: "Focus", start: now.addingTimeInterval(-600),
                                    end: now.addingTimeInterval(3_000))
        let offsite = CalendarMeeting(id: "a", title: "Offsite", start: now.addingTimeInterval(-36_000),
                                      end: now.addingTimeInterval(36_000), isAllDay: true, attendees: ["Ana"])
        let sync = CalendarMeeting(id: "s", title: "Weekly sync", start: now.addingTimeInterval(120),
                                   end: now.addingTimeInterval(1_920), attendees: ["Ana", "Bob"])
        let standup = CalendarMeeting(id: "e", title: "Standup", start: now.addingTimeInterval(-1_200),
                                      end: now.addingTimeInterval(300), service: "Google Meet")
        XCTAssertEqual(CalendarMeetingPicker.current([focus, offsite, sync, standup], at: now)?.id, "s",
                       "of two meetings, the one starting nearest now; not focus time, not an all-day event")
        XCTAssertEqual(CalendarMeetingPicker.current([focus, standup], at: now)?.id, "e")
        XCTAssertNil(CalendarMeetingPicker.current([focus, offsite], at: now))
        XCTAssertNil(CalendarMeetingPicker.current([sync], at: now.addingTimeInterval(-900)), "too early to count")
    }

    func testTrustedAppsWaitLikeCallApps() {
        var tracker = MeetingDetectionTracker()
        let chrome = [AudioProcessActivity(pid: 7, bundleID: "com.google.Chrome.helper", capturingInput: true,
                                           playingOutput: false)]
        XCTAssertEqual(tracker.update(chrome, now: fixedStart, trusted: ["com.google.Chrome"]), [])
        XCTAssertEqual(tracker.update(chrome, now: fixedStart.addingTimeInterval(2.5), trusted: ["com.google.Chrome"]),
                       [.callStarted(bundleID: "com.google.Chrome")])
    }

    func testDetectionOffersAfterTwoSecondsAndEndsAfterThree() {
        var tracker = MeetingDetectionTracker()
        let zoom = [AudioProcessActivity(pid: 10, bundleID: "us.zoom.xos", capturingInput: true, playingOutput: true)]
        XCTAssertEqual(tracker.update(zoom, now: fixedStart), [])
        XCTAssertEqual(tracker.update(zoom, now: fixedStart.addingTimeInterval(2.5)), [.callStarted(bundleID: "us.zoom.xos")])
        XCTAssertEqual(tracker.update(zoom, now: fixedStart.addingTimeInterval(3)), [])
        XCTAssertEqual(tracker.update([], now: fixedStart.addingTimeInterval(5)), [])
        XCTAssertEqual(tracker.update([], now: fixedStart.addingTimeInterval(6.5)), [.callEnded(bundleID: "us.zoom.xos")])
    }

    func testDetectionWaitsLongerForBrowsersAndMapsHelpers() {
        XCTAssertEqual(CallAppCatalog.app(forBundleID: "com.google.Chrome.helper"), "com.google.Chrome")
        XCTAssertEqual(CallAppCatalog.app(forBundleID: "us.zoom.caphost"), "us.zoom.xos")
        XCTAssertEqual(CallAppCatalog.app(forBundleID: "com.apple.WebKit.GPU"), "com.apple.Safari")
        XCTAssertNil(CallAppCatalog.app(forBundleID: "com.apple.Music"))
        var tracker = MeetingDetectionTracker()
        let chrome = [AudioProcessActivity(pid: 11, bundleID: "com.google.Chrome.helper", capturingInput: true,
                                           playingOutput: false)]
        for second in stride(from: 0.0, through: 19.0, by: 1.0) {
            XCTAssertEqual(tracker.update(chrome, now: fixedStart.addingTimeInterval(second)), [])
        }
        XCTAssertEqual(tracker.update(chrome, now: fixedStart.addingTimeInterval(20.5)),
                       [.callStarted(bundleID: "com.google.Chrome")])
    }

    func testDismissedCallIsNotOfferedAgainUntilItLeftTheMicrophone() {
        var tracker = MeetingDetectionTracker()
        let zoom = [AudioProcessActivity(pid: 10, bundleID: "us.zoom.xos", capturingInput: true, playingOutput: false)]
        _ = tracker.update(zoom, now: fixedStart)
        XCTAssertEqual(tracker.update(zoom, now: fixedStart.addingTimeInterval(2.5)), [.callStarted(bundleID: "us.zoom.xos")])
        tracker.snooze("us.zoom.xos")
        XCTAssertEqual(tracker.update([], now: fixedStart.addingTimeInterval(6)), [.callEnded(bundleID: "us.zoom.xos")])
        XCTAssertEqual(tracker.update(zoom, now: fixedStart.addingTimeInterval(20)), [])
        XCTAssertEqual(tracker.update(zoom, now: fixedStart.addingTimeInterval(23)), [], "still snoozed")
        XCTAssertEqual(tracker.update([], now: fixedStart.addingTimeInterval(90)), [])
        XCTAssertEqual(tracker.update(zoom, now: fixedStart.addingTimeInterval(100)), [])
        XCTAssertEqual(tracker.update(zoom, now: fixedStart.addingTimeInterval(102.5)), [.callStarted(bundleID: "us.zoom.xos")])
    }

    // MARK: Audio files

    func testWAVWriterRoundTripsAndLoaderReadsAnUnfinishedFile() throws {
        let folder = try tempFolder()
        let url = folder.appendingPathComponent("t.wav")
        let writer = try WAVTrackWriter(url: url)
        writer.append([Float](repeating: 0.5, count: 16_000))
        XCTAssertEqual(try writer.finish(), 16_000)
        let samples = try WAVAudioLoader.load16kMonoFloat32(from: url)
        XCTAssertEqual(samples.count, 16_000)
        XCTAssertEqual(samples[100], 0.5, accuracy: 0.001)

        var crashed = WAVTrackWriter.header(dataBytes: 0)
        crashed.append(Data(repeating: 0, count: 3_200))
        let crashedURL = folder.appendingPathComponent("crashed.wav")
        try crashed.write(to: crashedURL)
        XCTAssertEqual(try WAVAudioLoader.load16kMonoFloat32(from: crashedURL).count, 1_600)
    }

    func testCompressedAudioCanBeReadBackForTheSpeakerModel() throws {
        let folder = try tempFolder()
        let wav = folder.appendingPathComponent("system.wav")
        let writer = try WAVTrackWriter(url: wav)
        writer.append(tone(seconds: 1))
        try writer.finish()
        let m4a = try MeetingAudioFiles.compress(wav)
        XCTAssertEqual(m4a.pathExtension, "m4a")
        XCTAssertFalse(FileManager.default.fileExists(atPath: wav.path))
        let back = try MeetingAudioFiles.wavForAnalysis(m4a)
        defer { try? FileManager.default.removeItem(at: back.url) }
        XCTAssertTrue(back.isTemporary)
        XCTAssertEqual(Double(try WAVAudioLoader.load16kMonoFloat32(from: back.url).count), 16_000, accuracy: 4_096)
    }

    // MARK: CLI and MCP

    private func storeWithAMeeting() throws -> SQLiteMeetingStore {
        let store = try SQLiteMeetingStore(folder: try tempFolder())
        var record = meeting(durationMs: 600_000)
        record.id = "abc123def"
        record.app = "Zoom"
        try store.save(record)
        for i in 0..<40 {
            let track: MeetingTrack = i % 2 == 0 ? .microphone : .system
            let start = Int64(i) * 10_000
            let text = "Line \(i) about the launch checklist and the budget review."
            try store.appendSegment(meetingID: record.id,
                                    NewMeetingSegment(track: track, startMs: start, endMs: start + 5_000, text: text))
        }
        return store
    }

    func testCLIListsShowsAndSearches() throws {
        let store = try storeWithAMeeting()
        var output: [String] = []
        var errors: [String] = []
        var cli = MeetingCLI(store: store, makeProcessor: { fatalError("not used") }, now: { fixedStart })
        cli.out = { output.append($0) }
        cli.err = { errors.append($0) }

        XCTAssertEqual(cli.run(["list"]), 0)
        XCTAssertTrue(output.last?.contains("abc123def · \"Weekly sync\"") == true, output.last ?? "")
        XCTAssertTrue(output.last?.contains("participants: You, Them (Zoom)") == true)

        XCTAssertEqual(cli.run(["show", "abc", "--srt", "--from", "00:10", "--to", "00:25"]), 0)
        XCTAssertTrue(output.last?.hasPrefix("1\n00:00:10,000 --> 00:00:15,000\nThem: Line 1") == true, output.last ?? "")

        XCTAssertEqual(cli.run(["search", "budget", "launch", "--json"]), 0)
        XCTAssertTrue(output.last?.contains("\"meeting\" : \"abc123def\"") == true)

        XCTAssertEqual(cli.run(["show", "nothing-like-this"]), 1)
        XCTAssertEqual(cli.run(["frobnicate"]), 2)
        XCTAssertEqual(cli.run(["list", "--since", "yesterdayish"]), 2)
        XCTAssertFalse(errors.isEmpty)
    }

    private func mcp(_ server: MeetingMCPServer, _ method: String, _ params: [String: Any] = [:]) throws -> [String: Any] {
        let body: [String: Any] = ["jsonrpc": "2.0", "id": 7, "method": method, "params": params]
        let request = try JSONSerialization.data(withJSONObject: body)
        let reply = try XCTUnwrap(server.handle(String(decoding: request, as: UTF8.self)))
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any])
    }

    private func toolText(_ reply: [String: Any]) -> String {
        let result = reply["result"] as? [String: Any]
        let content = result?["content"] as? [[String: Any]]
        return content?.first?["text"] as? String ?? ""
    }

    func testMCPServerAnswersHexsFiveTools() throws {
        let server = MeetingMCPServer(store: try storeWithAMeeting(), version: "1.2.3", now: { fixedStart })
        let hello = try mcp(server, "initialize", ["protocolVersion": "2025-06-18"])
        XCTAssertEqual((hello["result"] as? [String: Any])?["protocolVersion"] as? String, "2025-06-18")
        let tools = (try mcp(server, "tools/list")["result"] as? [String: Any])?["tools"] as? [[String: Any]]
        XCTAssertEqual(tools?.compactMap { $0["name"] as? String },
                       ["list_meetings", "search_transcripts", "get_transcript", "get_meeting_notes", "get_chapters"])

        let list = toolText(try mcp(server, "tools/call", ["name": "list_meetings", "arguments": [String: Any]()]))
        XCTAssertTrue(list.hasPrefix("1 of 1 meetings, newest first:"), list)

        let page = toolText(try mcp(server, "tools/call", ["name": "get_transcript",
                                                           "arguments": ["meeting_id": "latest", "max_chars": 500] as [String: Any]]))
        XCTAssertTrue(page.contains("[00:00] You: Line 0"), page)
        XCTAssertTrue(page.contains("next_cursor: "), page)

        let them = toolText(try mcp(server, "tools/call", ["name": "get_transcript",
                                                           "arguments": ["meeting_id": "abc", "speaker": "them",
                                                                         "start": "01:00", "end": "01:30"]]))
        XCTAssertTrue(them.contains("[01:10] Them: Line 7"), them)
        XCTAssertFalse(them.contains("You:"), them)

        let search = toolText(try mcp(server, "tools/call", ["name": "search_transcripts",
                                                             "arguments": ["query": "budget", "limit": 2] as [String: Any]]))
        XCTAssertTrue(search.hasPrefix("2 of 40 matches"), search)

        let notes = toolText(try mcp(server, "tools/call", ["name": "get_meeting_notes",
                                                            "arguments": ["meeting_id": "latest"]]))
        XCTAssertTrue(notes.contains("No notes"), notes)

        let missing = try mcp(server, "tools/call", ["name": "get_transcript", "arguments": [String: Any]()])
        XCTAssertEqual((missing["result"] as? [String: Any])?["isError"] as? Bool, true)
        XCTAssertNotNil(try mcp(server, "tools/call", ["name": "nope"])["error"])
        XCTAssertNotNil(try mcp(server, "resources/list")["error"])
        XCTAssertNil(server.handle(#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#))
    }

    // MARK: Processor

    func testProcessorLabelsSpeakersExportsAndAppliesColab() async throws {
        let fixture = try MeetingFixture()
        fixture.controller.start()
        let store = fixture.store
        var record = MeetingRecord(id: "p1", title: "Planning", startedAt: fixedStart,
                                   endedAt: fixedStart.addingTimeInterval(20), status: .processing, modelID: "m",
                                   systemAudio: "audio/p1/system.wav")
        try FileManager.default.createDirectory(at: store.audioFolder(for: "p1"), withIntermediateDirectories: true)
        let writer = try WAVTrackWriter(url: try XCTUnwrap(store.audioURL(record.systemAudio)))
        writer.append(silence(seconds: 1))
        try writer.finish()
        try store.save(record)
        try store.appendSegment(meetingID: "p1", NewMeetingSegment(track: .system, startMs: 0, endMs: 4_000, text: "A"))
        try store.appendSegment(meetingID: "p1", NewMeetingSegment(track: .system, startMs: 5_000, endMs: 9_000, text: "B"))
        try store.appendSegment(meetingID: "p1", NewMeetingSegment(track: .microphone, startMs: 9_500, endMs: 10_000,
                                                                    text: "Me"))
        fixture.engine.turns = [WorkerSpeakerSegment(startMs: 0, endMs: 4_500, speaker: 3),
                                WorkerSpeakerSegment(startMs: 4_500, endMs: 9_000, speaker: 1)]
        let processor = fixture.controller.makeProcessor()
        try processor.identifySpeakers(&record)
        XCTAssertEqual(record.remoteSpeakerCount, 2)
        XCTAssertEqual(try store.segments(meetingID: "p1").map(\.speakerKey), ["speaker1", "speaker2", "you"])

        try await processor.writeNotes(&record)
        XCTAssertEqual(record.title, "Release planning")
        record.speakerNames["speaker1"] = "Ana"
        let exported = try processor.export(&record)
        let markdown = try String(contentsOf: exported, encoding: .utf8)
        XCTAssertTrue(markdown.contains("**Ana** · 00:00\nA"), markdown)
        XCTAssertTrue(exported.lastPathComponent.hasSuffix(" Release planning.md"))

        // A new title renames the export instead of leaving the old file behind.
        record.title = "Renamed"
        let renamed = try processor.export(&record)
        XCTAssertFalse(FileManager.default.fileExists(atPath: exported.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: renamed.path))

        let result = try await FakeMeetingColab().transcribe(options: ColabBatchOptions(audioPath: exported))
        try processor.applyColabTranscript(result, to: &record)
        let after = try store.segments(meetingID: "p1")
        XCTAssertEqual(after.map(\.text), ["Hello from Ana.", "And Bob here.", "Me"])
        XCTAssertEqual(after.map(\.speakerKey), ["speaker1", "speaker2", "you"])
        XCTAssertEqual(record.remoteSpeakerCount, 2)
    }

    // MARK: Controller, end to end with fakes

    func testRecordingAMeetingTranscribesBothTracksHidesEchoAndProcesses() throws {
        let fixture = try MeetingFixture()
        let controller = fixture.controller
        controller.start()
        XCTAssertTrue(controller.isSupported)
        try controller.startMeeting(appBundleID: nil)
        XCTAssertNotNil(controller.live)
        XCTAssertEqual(controller.islandStatus()?.state, .busy)

        fixture.system.emit(tone(seconds: 2))
        fixture.microphone.emit(tone(seconds: 2))
        controller.stopMeeting()
        XCTAssertTrue(fixture.host.wait { controller.live == nil && controller.processing.isEmpty },
                      "the meeting finishes and is processed")

        let record = try XCTUnwrap(try fixture.store.meetings(since: nil, limit: 1).first)
        XCTAssertEqual(record.status, .ready)
        XCTAssertEqual(record.title, "Release planning")
        XCTAssertEqual(record.notes?.decisions, ["Release on Friday"])
        let segments = try fixture.store.segments(meetingID: record.id)
        XCTAssertEqual(segments.count, 2)
        XCTAssertEqual(segments.first { $0.track == .microphone }?.isEcho, true, "the microphone only heard the call")
        XCTAssertEqual(record.echoSuppressed, 1)
        let exportPath = try XCTUnwrap(record.exportPath)
        let markdown = try String(contentsOfFile: exportPath, encoding: .utf8)
        XCTAssertTrue(markdown.contains("**Them** · 00:00\nlet's ship the release on friday"), markdown)
        XCTAssertFalse(markdown.contains("**You**"))
        XCTAssertTrue(FileManager.default.fileExists(
            atPath: fixture.store.audioURL(record.systemAudio)?.path ?? "/missing"), "audio is kept by default")
        XCTAssertTrue(fixture.host.messages.contains { $0.contains("is ready") })
        XCTAssertEqual(fixture.engine.diarized.count, 1, "the call audio went to the speaker model")
        XCTAssertGreaterThanOrEqual(fixture.engine.shutdowns, 2, "both workers were let go")
    }

    func testLiveSpeakersNameTheCallsVoicesDuringTheMeeting() throws {
        let clock = MutableClock()
        let fixture = try MeetingFixture(clock: clock.read)
        let controller = fixture.controller
        controller.start()
        try controller.startMeeting(appBundleID: nil)
        XCTAssertEqual(controller.live?.session.liveSpeakersEnabled, true,
                       "the speaker model is on this Mac, so voices are named as the call goes")

        // Two people on the call, about 14 s of it: one speaks, a pause, the other.
        fixture.system.emit(speech(seconds: 6) + silence(seconds: 1) + speech(seconds: 6) + silence(seconds: 1))
        XCTAssertTrue(fixture.host.wait { (controller.live?.segments.count ?? 0) >= 2 }, "both lines are transcribed")
        XCTAssertNil(controller.live?.segments.first?.speaker, "before a speaker pass the call is \"Them\"")

        fixture.engine.lock.withLock {
            fixture.engine.turns = [WorkerSpeakerSegment(startMs: 0, endMs: 6_500, speaker: 1),
                                    WorkerSpeakerSegment(startMs: 6_500, endMs: 14_000, speaker: 2)]
        }
        controller.tick()
        XCTAssertTrue(fixture.host.wait {
            controller.live?.segments.compactMap(\.speaker) == ["speaker1", "speaker2"]
        }, "a speaker pass names both voices in the live transcript")
        let meetingID = try XCTUnwrap(controller.live?.meetingID)
        XCTAssertEqual(try fixture.store.segments(meetingID: meetingID).compactMap(\.speaker), ["speaker1", "speaker2"],
                       "and in the store")
        XCTAssertTrue(fixture.engine.lock.withLock { fixture.engine.diarized.contains { $0.contains("scribe-live-speakers-") } },
                      "the pass ran on a window of the call audio")

        let passes = fixture.engine.lock.withLock { fixture.engine.diarized.count }
        controller.tick()
        XCTAssertFalse(controller.live?.session.refreshSpeakers() ?? true, "no new pass so soon, with nothing new")
        XCTAssertEqual(fixture.engine.lock.withLock { fixture.engine.diarized.count }, passes)

        controller.stopMeeting()
        XCTAssertTrue(fixture.host.wait { controller.live == nil && controller.processing.isEmpty })
    }

    func testDetectedCallIsOfferedRecordedAndStoppedWhenItEnds() throws {
        let clock = MutableClock()
        let fixture = try MeetingFixture(clock: clock.read)
        let controller = fixture.controller
        controller.start()
        fixture.activity.box.lock.withLock {
            fixture.activity.box.value = [AudioProcessActivity(pid: 9, bundleID: "us.zoom.xos", capturingInput: true,
                                                               playingOutput: true)]
        }
        controller.tick()
        clock.advance(2.5)
        controller.tick()
        XCTAssertEqual(controller.offer, "us.zoom.xos")
        XCTAssertEqual(controller.islandStatus()?.state, .attention)
        let island = String(decoding: try JSONEncoder().encode(UITree(blocks: controller.islandBlocks(sections: true))),
                            as: UTF8.self)
        XCTAssertTrue(island.contains("meeting_offer_record"))

        try controller.acceptOffer()
        XCTAssertEqual(controller.live?.appBundleID, "us.zoom.xos")
        XCTAssertNil(controller.offer)
        XCTAssertTrue(try fixture.store.meetings(since: nil, limit: 1).first?.title.hasPrefix("Zoom call, ") == true)

        fixture.activity.box.lock.withLock { fixture.activity.box.value = [] }
        clock.advance(10)
        controller.tick()
        XCTAssertEqual(controller.live?.stopping, false, "a short gap does not stop the meeting")
        clock.advance(25)
        controller.tick()
        XCTAssertTrue(fixture.host.wait { controller.live == nil }, "the meeting stopped when the call ended")
    }

    func testACallInABrowserTabIsTrustedSoonerAndNamedAfterIt() throws {
        let clock = MutableClock()
        let fixture = try MeetingFixture(clock: clock.read)
        let controller = fixture.controller
        controller.start()
        fixture.webCalls.lock.withLock {
            fixture.webCalls.results["com.google.Chrome"] =
                .read(WebCall(service: "Google Meet", url: "https://meet.google.com/abc-defg-hij"))
        }
        fixture.activity.box.lock.withLock {
            fixture.activity.box.value = [AudioProcessActivity(pid: 7, bundleID: "com.google.Chrome.helper",
                                                               capturingInput: true, playingOutput: true)]
        }
        controller.tick()
        XCTAssertTrue(fixture.host.wait { controller.webCalls["com.google.Chrome"] != nil },
                      "the tabs of the browser using the microphone were read")
        clock.advance(2.5)
        controller.tick()
        XCTAssertEqual(controller.offer, "com.google.Chrome", "a call in a tab is offered after 2 s, not 20")
        XCTAssertTrue(fixture.host.messages.contains("Google Meet call: open Scribe to record it"), "\(fixture.host.messages)")

        try controller.acceptOffer()
        let record = try XCTUnwrap(try fixture.store.meetings(since: nil, limit: 1).first)
        XCTAssertEqual(record.app, "Google Meet")
        XCTAssertTrue(record.title.hasPrefix("Google Meet call, "), record.title)
        controller.stopMeeting()
        XCTAssertTrue(fixture.host.wait { controller.live == nil && controller.processing.isEmpty })
    }

    func testTheCalendarEventNamesTheMeetingAndSaysWhoWasInvited() throws {
        let clock = MutableClock()
        let fixture = try MeetingFixture(clock: clock.read)
        fixture.calendar.lock.withLock {
            fixture.calendar.events = [CalendarMeeting(id: "evt-1", title: "Roadmap review",
                                                       start: fixedStart.addingTimeInterval(-60),
                                                       end: fixedStart.addingTimeInterval(1_800),
                                                       attendees: ["Ana Lima", "Bob Chen"], service: "Zoom")]
        }
        let controller = fixture.controller
        controller.start()
        try controller.startMeeting(appBundleID: nil)
        fixture.system.emit(tone(seconds: 2))
        controller.stopMeeting()
        XCTAssertTrue(fixture.host.wait { controller.live == nil && controller.processing.isEmpty })

        let record = try XCTUnwrap(try fixture.store.meetings(since: nil, limit: 1).first)
        XCTAssertEqual(record.title, "Roadmap review", "the notes' title does not replace the calendar's")
        XCTAssertEqual(record.titleSource, "calendar")
        XCTAssertEqual(record.attendees, ["Ana Lima", "Bob Chen"])
        XCTAssertEqual(record.calendarEvent, "evt-1")
        XCTAssertEqual(record.app, "Zoom", "a meeting started by hand takes the event's call service")
        let markdown = try String(contentsOfFile: try XCTUnwrap(record.exportPath), encoding: .utf8)
        XCTAssertTrue(markdown.contains("- **Invited:** Ana Lima, Bob Chen"), markdown)
        XCTAssertTrue(fixture.generator.lock.withLock {
            fixture.generator.prompts.contains { $0.1.contains("Invited") && $0.1.contains("Bob Chen") }
        }, "the notes model is told who was invited")
    }

    func testWindowListsMeetingsAndRenamesSpeakers() throws {
        let fixture = try MeetingFixture()
        let controller = fixture.controller
        controller.start()
        var record = MeetingRecord(id: "w1", title: "Design review", startedAt: fixedStart,
                                   endedAt: fixedStart.addingTimeInterval(60), status: .ready, modelID: "m")
        try fixture.store.save(record)
        try fixture.store.appendSegment(meetingID: "w1", NewMeetingSegment(track: .system, startMs: 0, endMs: 1_000,
                                                                           text: "Hi", speaker: "speaker1"))
        controller.reloadRecent()
        controller.windowOpened()

        let list = String(decoding: try JSONEncoder().encode(controller.windowPage()), as: UTF8.self)
        XCTAssertTrue(list.contains("m_w1") && list.contains("Design review"), list)

        _ = controller.windowEvent(PanelEvent(block: "mw_list", kind: .tap, value: .string("m_w1")))
        _ = controller.windowEvent(PanelEvent(block: "mw_speakers", kind: .tap, value: .string("s_speaker1")))
        _ = controller.windowEvent(PanelEvent(block: "mw_speaker_name", kind: .submit, value: .string("Ana")))
        record = try XCTUnwrap(try fixture.store.meeting(id: "w1"))
        XCTAssertEqual(record.speakerName("speaker1"), "Ana")

        _ = controller.windowEvent(PanelEvent(block: "mw_actions", kind: .tap, value: .string("copy_text")))
        XCTAssertEqual(fixture.host.copied.last, "[00:00] Ana: Hi")

        _ = controller.windowEvent(PanelEvent(block: "mw_more", kind: .tap, value: .string("delete")))
        _ = controller.windowEvent(PanelEvent(block: "mw_delete_confirm", kind: .tap))
        XCTAssertNil(try fixture.store.meeting(id: "w1"))
    }

    func testScribeOffersMeetingsOnceAttached() throws {
        let fixture = try MeetingFixture()
        let folder = fixture.folder
        let resolver = ModelResolver(dataFolder: folder, huggingFaceHubDir: folder.appendingPathComponent("hf"),
                                     bundleRoot: folder.appendingPathComponent("bundle"))
        let tool = ScribeTool(host: fixture.host, catalog: ModelCatalog(models: []), resolver: resolver,
                              audio: fixture.microphone, engine: fixture.engine, downloader: fixture.downloader,
                              history: try SQLiteHistoryStore(databaseURL: folder.appendingPathComponent("h.sqlite")),
                              colabTranscriber: FakeMeetingColab())
        XCTAssertFalse(tool.runnableCommands().contains("toggleMeeting"))
        tool.attachMeetings(fixture.controller)
        tool.start()
        XCTAssertTrue(tool.runnableCommands().contains("toggleMeeting"))
        let island = String(decoding: try JSONEncoder().encode(tool.islandPage()), as: UTF8.self)
        XCTAssertTrue(island.contains("meeting_start"), island)
        let settings = String(decoding: try JSONEncoder().encode(tool.settingsPage()), as: UTF8.self)
        XCTAssertTrue(settings.contains("mset_provider") && settings.contains("mset_retention"), settings)
        XCTAssertLessThanOrEqual(tool.settingsPage().blocks.count, UILimits.maxBlocks)

        let answer = tool.settingsEvent(PanelEvent(block: "mset_retention", kind: .change, value: .string("month")))
        if case .page = answer {} else { XCTFail("settings redraw") }
        XCTAssertEqual(fixture.settingsStore.load().retention, .month)
    }

    // MARK: oMLX

    func testOMLXSettingsPropertiesCodableRoundTripAndBackwardsCompatibility() throws {
        XCTAssertEqual(SummaryProviderKind.omlx.title, "oMLX (local)")
        XCTAssertEqual(SummaryProviderKind.omlx.defaultModel, "")
        XCTAssertTrue(SummaryProviderKind.omlx.hasModelChoice)
        XCTAssertEqual(SummaryProviderKind.omlx.secretKey, "omlx")
        XCTAssertEqual(SummaryProviderKind.omlx.environmentKeys, ["OMLX_API_KEY"])
        XCTAssertFalse(SummaryProviderKind.omlx.requiresAPIKey)
        XCTAssertFalse(SummaryProviderKind.omlx.sendsTranscriptOffDevice)
        XCTAssertTrue(SummaryProviderKind.anthropic.requiresAPIKey)
        XCTAssertTrue(SummaryProviderKind.openAI.requiresAPIKey)
        XCTAssertTrue(SummaryProviderKind.gemini.requiresAPIKey)
        XCTAssertTrue(SummaryProviderKind.openRouter.requiresAPIKey)
        XCTAssertFalse(SummaryProviderKind.ollama.requiresAPIKey)

        let defaults = MeetingSettings()
        XCTAssertEqual(defaults.omlxBaseURL, "http://127.0.0.1:8000/v1")
        XCTAssertEqual(defaults.summaryModel(for: .omlx), "")

        // Backwards compatibility: older settings files without `omlxBaseURL` keep the default.
        let legacyJSON = #"{"summaryProvider":"ollama","ollamaBaseURL":"http://localhost:11434"}"#
        let legacyDecoded = try JSONDecoder().decode(MeetingSettings.self, from: Data(legacyJSON.utf8))
        XCTAssertEqual(legacyDecoded.omlxBaseURL, "http://127.0.0.1:8000/v1")

        // Round-trip + Equatable for `.omlx`.
        var original = MeetingSettings()
        original.summaryProvider = .omlx
        original.omlxBaseURL = "http://mac-studio.local:8000/v1"
        original.summaryModels["omlx"] = "Qwen4-35B-A3B"
        let data = try JSONEncoder().encode(original)
        let roundTripped = try JSONDecoder().decode(MeetingSettings.self, from: data)
        XCTAssertEqual(roundTripped, original)
        XCTAssertEqual(roundTripped.summaryModel(for: .omlx), "Qwen4-35B-A3B")

        let notesWithModel = MeetingNotes(provider: SummaryProviderKind.omlx.rawValue, model: "Qwen4-35B-A3B",
                                          generatedAt: fixedStart)
        XCTAssertEqual(MeetingFormat.providerCredit(notesWithModel), "oMLX (Qwen4-35B-A3B)")
        let notesWithoutModel = MeetingNotes(provider: SummaryProviderKind.omlx.rawValue, model: nil,
                                             generatedAt: fixedStart)
        XCTAssertEqual(MeetingFormat.providerCredit(notesWithoutModel), "oMLX")
    }

    func testOMLXURLNormalizationAndGeneratorDefaults() throws {
        XCTAssertEqual(try MeetingNotesProviders.normalizedOMLXBaseURL("").absoluteString, "http://127.0.0.1:8000/v1")
        XCTAssertEqual(try MeetingNotesProviders.normalizedOMLXBaseURL("   ").absoluteString, "http://127.0.0.1:8000/v1")
        XCTAssertEqual(try MeetingNotesProviders.normalizedOMLXBaseURL("http://127.0.0.1:8000").absoluteString,
                       "http://127.0.0.1:8000/v1")
        XCTAssertEqual(try MeetingNotesProviders.normalizedOMLXBaseURL("http://127.0.0.1:8000/").absoluteString,
                       "http://127.0.0.1:8000/v1")
        XCTAssertEqual(try MeetingNotesProviders.normalizedOMLXBaseURL("http://127.0.0.1:8000/v1").absoluteString,
                       "http://127.0.0.1:8000/v1")
        XCTAssertEqual(try MeetingNotesProviders.normalizedOMLXBaseURL("http://127.0.0.1:8000/v1///").absoluteString,
                       "http://127.0.0.1:8000/v1")
        XCTAssertEqual(try MeetingNotesProviders.normalizedOMLXBaseURL("http://studio.local:9000/").absoluteString,
                       "http://studio.local:9000/v1")
        XCTAssertThrowsError(try MeetingNotesProviders.normalizedOMLXBaseURL("not a url")) {
            XCTAssertTrue(($0 as? MeetingNotesError)?.errorDescription?.contains("oMLX address") == true)
        }
        XCTAssertThrowsError(try MeetingNotesProviders.normalizedOMLXBaseURL("localhost:8000"))

        let folder = try tempFolder()
        let secrets = SecretStore(dataFolder: folder, environment: [:])
        var settings = MeetingSettings()
        settings.summaryProvider = .omlx
        settings.omlxBaseURL = "http://studio.local:8000/"
        XCTAssertEqual(MeetingNotesProviders.effectiveKind(settings, appleIntelligenceAvailable: false), .omlx)

        let generator = try MeetingNotesProviders.generator(for: .omlx, settings: settings, secrets: secrets, home: folder)
        let openAI = try XCTUnwrap(generator as? OpenAICompatibleGenerator)
        XCTAssertEqual(openAI.baseURL.absoluteString, "http://studio.local:8000/v1")
        XCTAssertEqual(openAI.maxTranscriptChars, 150_000)
        XCTAssertEqual(openAI.name, "oMLX")
        XCTAssertEqual(openAI.model, "")
        XCTAssertEqual(openAI.credit, "oMLX")
        XCTAssertNil(openAI.apiKey)
        let req = try openAI.request(instructions: "I", prompt: "P", model: "Qwen4-35B-A3B")
        XCTAssertNil(req.value(forHTTPHeaderField: "Authorization"))

        settings.summaryModels["omlx"] = "Qwen4-35B-A3B"
        let named = try MeetingNotesProviders.generator(for: .omlx, settings: settings, secrets: secrets, home: folder)
        XCTAssertEqual(named.credit, "oMLX (Qwen4-35B-A3B)")
    }

    func testOMLXAPIKeyResolutionPriority() throws {
        let folder = try tempFolder()
        let omlxDir = folder.appendingPathComponent(".omlx", isDirectory: true)
        try FileManager.default.createDirectory(at: omlxDir, withIntermediateDirectories: true)
        let omlxSettings = omlxDir.appendingPathComponent("settings.json")

        // No key anywhere -> nil.
        let emptySecrets = SecretStore(dataFolder: folder, environment: [:])
        XCTAssertNil(MeetingNotesProviders.resolveOMLXAPIKey(secrets: emptySecrets, home: folder))

        // Empty/whitespace api_key in ~/.omlx/settings.json -> nil.
        try Data(#"{"auth":{"api_key":"   "}}"#.utf8).write(to: omlxSettings)
        XCTAssertNil(MeetingNotesProviders.resolveOMLXAPIKey(secrets: emptySecrets, home: folder))

        // ~/.omlx/settings.json provides auth.api_key when no secret or env var is set.
        try Data(#"{"auth":{"api_key":"omlx-file-key"}}"#.utf8).write(to: omlxSettings)
        XCTAssertEqual(MeetingNotesProviders.resolveOMLXAPIKey(secrets: emptySecrets, home: folder), "omlx-file-key")

        // OMLX_API_KEY env var beats ~/.omlx/settings.json.
        let envSecrets = SecretStore(dataFolder: folder, environment: ["OMLX_API_KEY": "omlx-env-key"])
        XCTAssertEqual(MeetingNotesProviders.resolveOMLXAPIKey(secrets: envSecrets, home: folder), "omlx-env-key")

        // Saved SecretStore key beats both OMLX_API_KEY and ~/.omlx/settings.json.
        try envSecrets.setKey("omlx-saved-key", for: .omlx)
        XCTAssertEqual(MeetingNotesProviders.resolveOMLXAPIKey(secrets: envSecrets, home: folder), "omlx-saved-key")

        // Generator receives the resolved key and sets Bearer auth header.
        var settings = MeetingSettings()
        settings.summaryProvider = .omlx
        let gen = try XCTUnwrap(
            try MeetingNotesProviders.generator(for: .omlx, settings: settings, secrets: envSecrets, home: folder)
                as? OpenAICompatibleGenerator)
        XCTAssertEqual(gen.apiKey, "omlx-saved-key")
        XCTAssertEqual(try gen.request(instructions: "I", prompt: "P", model: "m").value(forHTTPHeaderField: "Authorization"),
                       "Bearer omlx-saved-key")
    }

    func testOMLXFirstChatModelSelectionFiltersNonChatTypes() {
        let mixedPayload = """
            {
              "object": "list",
              "data": [
                {"id": "whisper-large-v3-turbo", "model_type": "audio_stt"},
                {"id": "kokoro-82m", "model_type": "audio_tts"},
                {"id": "qwen3-embedding-0.6b", "model_type": "embedding"},
                {"id": "bge-reranker-v2", "model_type": "reranker"},
                {"id": "Qwen4-35B-A3B", "model_type": "llm"},
                {"id": "second-chat-model", "model_type": "llm"}
              ]
            }
            """
        XCTAssertEqual(OpenAICompatibleGenerator.firstChatModel(in: Data(mixedPayload.utf8)), "Qwen4-35B-A3B")

        let noTypePayload = #"{"data":[{"id":"mlx-community/Llama-4"}]}"#
        XCTAssertEqual(OpenAICompatibleGenerator.firstChatModel(in: Data(noTypePayload.utf8)), "mlx-community/Llama-4")

        let nonChatOnly = """
            {"data":[
              {"id":"tts","model_type":"audio_tts"},
              {"id":"stt","model_type":"audio_stt"},
              {"id":"emb","model_type":"embedding"},
              {"id":"rr","model_type":"reranker"}
            ]}
            """
        XCTAssertNil(OpenAICompatibleGenerator.firstChatModel(in: Data(nonChatOnly.utf8)))
        XCTAssertNil(OpenAICompatibleGenerator.firstChatModel(in: Data(#"{"data":[]}"#.utf8)))
    }

    func testOMLXAutoDiscoversModelAndStripsThinkBlocksEndToEnd() async throws {
        let host = "127.0.0.1"
        let folder = try tempFolder()
        let omlxDir = folder.appendingPathComponent(".omlx", isDirectory: true)
        try FileManager.default.createDirectory(at: omlxDir, withIntermediateDirectories: true)
        try Data(#"{"auth":{"api_key":"omlx-auto-key"}}"#.utf8)
            .write(to: omlxDir.appendingPathComponent("settings.json"))

        // Non-loopback URLs must never inherit ~/.omlx/settings.json's local API key,
        // and non-HTTP(S) schemes must be rejected.
        let remoteURL = try MeetingNotesProviders.normalizedOMLXBaseURL("https://remote-omlx.example/v1")
        XCTAssertNil(MeetingNotesProviders.resolveOMLXAPIKey(
            secrets: SecretStore(dataFolder: folder, environment: [:]),
            baseURL: remoteURL,
            home: folder))
        XCTAssertThrowsError(try MeetingNotesProviders.normalizedOMLXBaseURL("file:///tmp/omlx"))

        let seenRequests = LockedBox<[String]>([])
        StubURLProtocol.register(host: host) { request in
            let path = request.url?.path ?? ""
            var list = seenRequests.get()
            list.append("\(request.httpMethod ?? "") \(path)")
            seenRequests.set(list)
            XCTAssertEqual(request.value(forHTTPHeaderField: "Authorization"), "Bearer omlx-auto-key")

            if path == "/v1/models" {
                let payload = """
                    {"data":[
                      {"id":"whisper-stt","model_type":"audio_stt"},
                      {"id":"kokoro-tts","model_type":"audio_tts"},
                      {"id":"qwen-embed","model_type":"embedding"},
                      {"id":"bge-rerank","model_type":"reranker"},
                      {"id":"Qwen4-35B-A3B","model_type":"llm"}
                    ]}
                    """
                let resp = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, Data(payload.utf8))
            }
            if path == "/v1/chat/completions" {
                let bodyData = request.httpBody ?? Self.readBodyStream(request)
                let body = (try? JSONSerialization.jsonObject(with: bodyData)) as? [String: Any]
                XCTAssertEqual(body?["model"] as? String, "Qwen4-35B-A3B")
                let replyJSON: [String: Any] = [
                    "choices": [[
                        "message": [
                            "role": "assistant",
                            "content": "<think>Drafting notes with {braces} inside thinking...</think>\n"
                                + #"{"title":"Private Sync","summary":"Discussed local MLX notes.","keyPoints":["Single pass"],"decisions":["Use oMLX"],"actionItems":[],"chapters":[{"start":"00:00","title":"Intro"}]}"#,
                        ],
                    ]],
                ]
                let data = try JSONSerialization.data(withJSONObject: replyJSON)
                let resp = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
                return (resp, data)
            }
            let resp = HTTPURLResponse(url: request.url!, statusCode: 404, httpVersion: nil, headerFields: nil)!
            return (resp, Data())
        }
        defer { StubURLProtocol.unregister(host: host) }

        var settings = MeetingSettings()
        settings.summaryProvider = .omlx
        settings.omlxBaseURL = "http://\(host):8000"
        let secrets = SecretStore(dataFolder: folder, environment: [:])
        let generator = try MeetingNotesProviders.generator(for: .omlx, settings: settings, secrets: secrets,
                                                            session: StubURLProtocol.makeSession(), home: folder)
        let segments = [segment(1, .microphone, 0, 4_000, "Let's summarize meetings privately with oMLX.")]
        let notes = try await MeetingNotesWriter.write(meeting: meeting(), segments: segments, generator: generator,
                                                       provider: .omlx, model: nil, now: fixedStart)
        XCTAssertEqual(notes.title, "Private Sync")
        XCTAssertEqual(notes.summary, "Discussed local MLX notes.")
        XCTAssertEqual(notes.decisions, ["Use oMLX"])
        XCTAssertEqual(notes.provider, "omlx")
        XCTAssertEqual(notes.model, "Qwen4-35B-A3B")
        XCTAssertEqual(generator.credit, "oMLX (Qwen4-35B-A3B)")
        XCTAssertEqual(seenRequests.get(), ["GET /v1/models", "POST /v1/chat/completions"])
    }

    func testOMLXModelDiscoveryErrorsWhenUnreachableOrNoChatModels() async throws {
        // 1. Unreachable server
        let unreachableHost = "omlx-unreachable.test"
        StubURLProtocol.register(host: unreachableHost) { _ in
            throw URLError(.cannotConnectToHost)
        }
        defer { StubURLProtocol.unregister(host: unreachableHost) }

        let unreachableGen = OpenAICompatibleGenerator(
            baseURL: URL(string: "http://\(unreachableHost):8000/v1")!,
            apiKey: nil, model: "", name: "oMLX", maxTranscriptChars: 150_000,
            session: StubURLProtocol.makeSession())
        do {
            _ = try await unreachableGen.resolveModel()
            XCTFail("expected unavailable error")
        } catch let error as MeetingNotesError {
            if case .unavailable(let message) = error {
                XCTAssertTrue(message.contains("Could not reach oMLX"), message)
            } else {
                XCTFail("expected .unavailable, got \(error)")
            }
        }

        // 2. Only non-chat models loaded
        let noChatHost = "omlx-nochat.test"
        StubURLProtocol.register(host: noChatHost) { request in
            let payload = #"{"data":[{"id":"kokoro","model_type":"audio_tts"},{"id":"embed","model_type":"embedding"}]}"#
            let resp = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (resp, Data(payload.utf8))
        }
        defer { StubURLProtocol.unregister(host: noChatHost) }

        let noChatGen = OpenAICompatibleGenerator(
            baseURL: URL(string: "http://\(noChatHost):8000/v1")!,
            apiKey: nil, model: "", name: "oMLX", maxTranscriptChars: 150_000,
            session: StubURLProtocol.makeSession())
        do {
            _ = try await noChatGen.resolveModel()
            XCTFail("expected unavailable error")
        } catch let error as MeetingNotesError {
            if case .unavailable(let message) = error {
                XCTAssertTrue(message.contains("No chat models"), message)
            } else {
                XCTFail("expected .unavailable, got \(error)")
            }
        }
    }

    func testThinkTagStrippingHandlesCommonReasoningFormats() {
        XCTAssertEqual(MeetingNotesWriter.stripThinking("<think>plan {x}</think>\n{\"title\":\"Sync\"}"),
                       "{\"title\":\"Sync\"}")
        XCTAssertEqual(MeetingNotesWriter.stripThinking("<THINK>a</THINK>One <think>b</think>Two"), "One Two")
        XCTAssertEqual(MeetingNotesWriter.stripThinking("prefilled reasoning\n</think>\nFinal answer."),
                       "Final answer.")
        XCTAssertEqual(MeetingNotesWriter.stripThinking("<think>unclosed reasoning"), "")
        XCTAssertEqual(MeetingNotesWriter.stripThinking("Plain summary without tags."), "Plain summary without tags.")

        let jsonWithThink = """
            <think>
            Maybe draft {"wrong": true} first.
            </think>
            ```json
            {"title": "Architecture Review", "summary": "Approved local MLX."}
            ```
            """
        let parsed = MeetingNotesWriter.parse(jsonWithThink, provider: .omlx, model: "Qwen4-35B-A3B", now: fixedStart)
        XCTAssertEqual(parsed.title, "Architecture Review")
        XCTAssertEqual(parsed.summary, "Approved local MLX.")

        let markdownWithThink = "<think>Thinking...</think>\nPlain markdown summary."
        let fallback = MeetingNotesWriter.parse(markdownWithThink, provider: .omlx, model: "Qwen4-35B-A3B",
                                                now: fixedStart)
        XCTAssertEqual(fallback.summary, "Plain markdown summary.")
    }

    func testMeetingPagesRendersAndUpdatesOMLXSettings() throws {
        let fixture = try MeetingFixture()
        let controller = fixture.controller
        controller.start()

        // Switch provider to oMLX
        XCTAssertEqual(controller.settingsEvent(PanelEvent(block: "mset_provider", kind: .change, value: .string("omlx"))),
                       .render)
        XCTAssertEqual(controller.settings.summaryProvider, .omlx)

        let blocks = controller.settingsBlocks(choices: true, sections: true)
        XCTAssertLessThanOrEqual(blocks.count, UILimits.maxBlocks)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let rendered = String(decoding: try encoder.encode(UITree(blocks: blocks)), as: UTF8.self)
        XCTAssertTrue(rendered.contains("oMLX (local)"), rendered)
        XCTAssertTrue(rendered.contains("mset_omlx_url"), rendered)
        XCTAssertTrue(rendered.contains("http://127.0.0.1:8000/v1"), rendered)
        XCTAssertTrue(rendered.contains("mset_provider_model"), rendered)
        XCTAssertTrue(rendered.contains("Auto-detect first chat model"), rendered)
        XCTAssertTrue(rendered.contains("mset_provider_key"), rendered)
        XCTAssertTrue(rendered.contains("API key (optional)"), rendered)
        XCTAssertTrue(rendered.contains("~/.omlx/settings.json"), rendered)
        XCTAssertFalse(rendered.contains("mset_ollama_url"), rendered)

        // Update oMLX address, model, and optional API key
        XCTAssertEqual(controller.settingsEvent(PanelEvent(block: "mset_omlx_url", kind: .submit,
                                                           value: .string("  http://mac-studio.local:8000  "))), .render)
        XCTAssertEqual(controller.settings.omlxBaseURL, "http://mac-studio.local:8000")
        XCTAssertEqual(fixture.settingsStore.load().omlxBaseURL, "http://mac-studio.local:8000")

        XCTAssertEqual(controller.settingsEvent(PanelEvent(block: "mset_provider_model", kind: .submit,
                                                           value: .string("Qwen4-35B-A3B"))), .render)
        XCTAssertEqual(controller.settings.summaryModel(for: .omlx), "Qwen4-35B-A3B")

        XCTAssertEqual(controller.settingsEvent(PanelEvent(block: "mset_provider_key", kind: .submit,
                                                           value: .string("omlx-secret-9999"))), .render)
        XCTAssertTrue(controller.env.secrets.hasSavedKey(for: .omlx))
        let afterKey = String(decoding: try JSONEncoder().encode(UITree(blocks: controller.settingsBlocks(choices: true, sections: true))),
                              as: UTF8.self)
        XCTAssertTrue(afterKey.contains("mset_provider_key_clear"), afterKey)
    }

    private static func readBodyStream(_ request: URLRequest) -> Data {
        guard let stream = request.httpBodyStream else { return Data() }
        stream.open()
        defer { stream.close() }
        var data = Data()
        var buffer = [UInt8](repeating: 0, count: 4_096)
        while stream.hasBytesAvailable {
            let count = stream.read(&buffer, maxLength: buffer.count)
            if count > 0 { data.append(buffer, count: count) } else { break }
        }
        return data
    }
}

private final class StubURLProtocol: URLProtocol, @unchecked Sendable {
    typealias Handler = @Sendable (URLRequest) throws -> (HTTPURLResponse, Data)

    private final class Registry: @unchecked Sendable {
        let lock = NSLock()
        var handlers: [String: Handler] = [:]
    }

    private static let registry = Registry()

    static func register(host: String, handler: @escaping Handler) {
        registry.lock.withLock { registry.handlers[host] = handler }
    }

    static func unregister(host: String) {
        registry.lock.withLock { registry.handlers[host] = nil }
    }

    static func makeSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [StubURLProtocol.self]
        return URLSession(configuration: config)
    }

    override class func canInit(with request: URLRequest) -> Bool {
        guard let host = request.url?.host else { return false }
        return registry.lock.withLock { registry.handlers[host] != nil }
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let host = request.url?.host,
              let handler = Self.registry.lock.withLock({ Self.registry.handlers[host] }) else {
            client?.urlProtocol(self, didFailWithError: URLError(.cannotFindHost))
            return
        }
        do {
            let (response, data) = try handler(request)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}
