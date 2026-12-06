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
import Foundation
import Testing
@testable import VitruvianSpeakerCore

// The AI voice on this Mac. Nothing here starts Python, opens a port or
// touches the network: the server, the download, the processes and the
// audio output are all stand-ins, and every file is in a scratch folder.

// MARK: - Stand-ins

private func scratch() throws -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("aivoice-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private final class FakeAIVoice: AIVoiceSpeaking, @unchecked Sendable {
    let log: EventLog
    var error: Error?
    private(set) var voices: [String] = []
    /// Whom each announcement was for, as a kept clip would record it.
    private(set) var sources: [String?] = []
    /// Whether each announcement asked for a clip to be kept.
    private(set) var keeps: [Bool] = []

    init(log: EventLog) { self.log = log }

    func speak(_ text: String, voiceID: String, started: @escaping @Sendable (Double) async -> Void) async throws {
        voices.append(voiceID)
        sources.append(SpokenClipContext.source)
        keeps.append(SpokenClipContext.keep)
        log.add("ai:start")
        if let error { log.add("ai:failed"); throw error }
        await started(2)
        log.add("ai:done")
    }
}

private final class RecordingLauncher: AIVoiceLaunching, @unchecked Sendable {
    private let lock = NSLock()
    private var _launches: [[String]] = []
    var launches: [[String]] { lock.withLock { _launches } }
    func launchSupervisor(arguments: [String]) throws { lock.withLock { _launches.append(arguments) } }
}

private struct NoServer: AIVoiceHTTP {
    func send(_ request: URLRequest) async throws -> (Data, Int) { throw URLError(.cannotConnectToHost) }
}

private final class FakeDownloader: AIVoiceDownloading, @unchecked Sendable {
    let data: Data
    private(set) var urls: [URL] = []
    init(_ data: Data) { self.data = data }
    func download(_ url: URL, timeout: TimeInterval) async throws -> Data {
        urls.append(url)
        return data
    }
}

private final class RecordingRunner: AIVoiceProcessRunning, @unchecked Sendable {
    private(set) var runs: [[String]] = []
    func run(_ executable: URL, _ arguments: [String], environment: [String: String],
             workingDirectory: URL?, log: URL?, timeout: TimeInterval) async throws -> Int32 {
        runs.append([executable.path] + arguments)
        return 0
    }
}

private final class FakePlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var _pieces: [Data] = []
    private(set) var finished = false
    private(set) var stopped = false
    var pieces: [Data] { lock.withLock { _pieces } }
    func enqueue(_ pcm: Data) throws { lock.withLock { _pieces.append(pcm) } }
    func finish() async throws { finished = true }
    func stop() { stopped = true }
}

private func chunks(_ parts: [Data], failing: Error? = nil) -> AIVoiceAudioStream {
    AIVoiceAudioStream(AsyncThrowingStream { continuation in
        for part in parts { continuation.yield(part) }
        if let failing { continuation.finish(throwing: failing) } else { continuation.finish() }
    })
}

/// `seconds` of a 440 Hz tone at `rate` with `channels`, as a WAV file.
private func toneFile(seconds: Double, rate: Double = 44_100, channels: AVAudioChannelCount = 2, in folder: URL) throws -> URL {
    let url = folder.appendingPathComponent("tone-\(UUID().uuidString).wav")
    let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: channels)!
    let file = try AVAudioFile(forWriting: url, settings: format.settings)
    let frames = AVAudioFrameCount(seconds * rate)
    let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: frames)!
    buffer.frameLength = frames
    for ch in 0..<Int(channels) {
        let out = buffer.floatChannelData![ch]
        for i in 0..<Int(frames) { out[i] = Float(sin(2 * Double.pi * 440 * Double(i) / rate) * 0.3) }
    }
    try file.write(from: buffer)
    return url
}

// MARK: - Which Macs, and the settings

@Suite struct AIVoicePlatformAndSettingsTests {
    @Test func onlyAppleSiliconRunsIt() {
        #expect(AIVoicePlatform.supports(arm64: true))
        #expect(!AIVoicePlatform.supports(arm64: false))
    }

    @Test func intelMacsAreNotOfferedTheEngine() {
        let offered = SettingsCatalog.voiceEngineChoices(supportsAIVoice: true).map(\.value)
        #expect(offered == ["apple", "gemini", "ai"])
        let intel = SettingsCatalog.voiceEngineChoices(supportsAIVoice: false).map(\.value)
        #expect(intel == ["apple", "gemini"])
    }

    @Test func anIntelMacSetToItSaysWhyAndHidesTheVoicePicker() {
        var config = SpeakerConfig()
        config.speakLocal = true
        config.localEngine = .ai
        let catalog = SettingsCatalog(config: config, aiVoices: AIVoiceOptions(supported: false))
        let engine = catalog.entry(.localEngine)
        #expect(engine.choices.map(\.value) == ["apple", "gemini", "ai"])
        #expect(engine.choices.last?.label.contains("needs Apple silicon") == true)
        #expect(engine.note == AIVoicePlatform.unsupportedNote)
        #expect(!catalog.entry(.aiVoice).shown)

        let silicon = SettingsCatalog(config: config, aiVoices: AIVoiceOptions(supported: true))
        #expect(silicon.entry(.aiVoice).shown)
        #expect(silicon.entry(.localEngine).note == nil)
        #expect(silicon.entry(.localVoice).label == "Fallback Mac voice")
    }

    @Test func theVoicePickerListsStockThenSavedVoices() {
        var config = SpeakerConfig()
        config.speakLocal = true
        config.localEngine = .ai
        let saved = [AIVoiceEntry(id: "narrator-0001", name: "Narrator", transcript: "x", source: .designed, created: Date())]
        let entry = SettingsCatalog(config: config, aiVoices: AIVoiceOptions(supported: true, saved: saved)).entry(.aiVoice)
        #expect(entry.choices.map(\.value) == ["aiden", "ryan", "serena", "narrator-0001"])
        #expect(entry.choices.last?.label == "Narrator (designed)")
        #expect(entry.help?.contains("--ai-voice-clone") == true)
        #expect(entry.help?.contains("consent") == true)

        config.aiVoice = "gone-1234"
        let missing = SettingsCatalog(config: config, aiVoices: AIVoiceOptions(supported: true)).entry(.aiVoice)
        #expect(missing.choices.first?.value == "gone-1234")
        #expect(missing.choices.first?.label.contains("not found") == true)
    }

    @Test func theSettingsKeepOldFilesReadableAndRoundTrip() throws {
        let old = try JSONDecoder().decode(SpeakerConfig.self, from: Data(#"{"enabled":true,"default_target":"","structure_id":"","targets":{}}"#.utf8))
        #expect(old.aiVoice == nil)
        #expect(old.effectiveAIVoice == "aiden")
        #expect(old.effectiveLocalEngine == .apple)

        var config = SpeakerConfig()
        config.localEngine = .ai
        config.aiVoice = "narrator-0001"
        let data = try JSONEncoder().encode(config)
        let object = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(object["local_engine"] as? String == "ai")
        #expect(object["ai_voice"] as? String == "narrator-0001")
        let back = try JSONDecoder().decode(SpeakerConfig.self, from: data)
        #expect(back.effectiveLocalEngine == .ai)
        #expect(back.effectiveAIVoice == "narrator-0001")

        // A newer engine this version does not know reads as Apple.
        let newer = try JSONDecoder().decode(SpeakerConfig.self, from: Data(
            #"{"enabled":true,"default_target":"","structure_id":"","targets":{},"local_engine":"future"}"#.utf8))
        #expect(newer.effectiveLocalEngine == .apple)
    }

    @Test func settingTheVoiceTakesStockAndSavedIdsButNoPaths() throws {
        var config = SpeakerConfig()
        config.speakLocal = true
        config.localEngine = .ai
        _ = try SettingsActions.applySet(key: .aiVoice, value: .string("ryan"), to: &config)
        #expect(config.effectiveAIVoice == "ryan")
        _ = try SettingsActions.applySet(key: .aiVoice, value: .string("narrator-0551"), to: &config)
        #expect(config.effectiveAIVoice == "narrator-0551")
        #expect(throws: SettingsActions.Refusal.self) {
            try SettingsActions.applySet(key: .aiVoice, value: .string("../../secrets"), to: &config)
        }
        #expect(SettingsActions.catalogValue(for: .aiVoice, in: config) == .string("narrator-0551"))
    }

    @Test func theStatusLineNamesTheVoice() {
        var config = SpeakerConfig()
        config.speakLocal = true
        config.localEngine = .ai
        config.aiVoice = "narrator-0001"
        let saved = [AIVoiceEntry(id: "narrator-0001", name: "Narrator", transcript: "x", source: .designed, created: Date())]
        let lines = BroadcastCommand.formatStatus(config: config, aiVoices: AIVoiceOptions(supported: true, saved: saved))
        #expect(lines.contains("This Mac: ON (voice: AI voice (Narrator))"))
        let intel = BroadcastCommand.formatStatus(config: config, aiVoices: AIVoiceOptions(supported: false))
        #expect(intel.contains { $0.contains("needs Apple silicon") })
    }
}

// MARK: - Requests

@Suite struct AIVoiceRequestTests {
    @Test func aStockVoiceStreamsPCMWithItsSpeaker() throws {
        let body = AIVoiceRequest.stock("Hello.", speaker: "Aiden")
        #expect(body["model"] as? String == "mlx-community/Qwen3-TTS-12Hz-1.7B-CustomVoice-4bit")
        #expect(body["input"] as? String == "Hello.")
        #expect(body["voice"] as? String == "Aiden")
        #expect(body["response_format"] as? String == "pcm")
        #expect(body["stream"] as? Bool == true)
        #expect(body["streaming_interval"] as? Double == 0.32)
        #expect(body["lang_code"] as? String == "english")
        #expect(body["ref_audio"] == nil)
        #expect(body["instruct"] == nil)
    }

    @Test func aCloneSendsItsClipAndTranscriptAndNoVoice() {
        let body = AIVoiceRequest.clone("Hi.", referenceAudio: URL(fileURLWithPath: "/data/ai-voices/n-1/reference.wav"),
                                        referenceText: "Good evening.")
        #expect(body["model"] as? String == "mlx-community/Qwen3-TTS-12Hz-1.7B-Base-4bit")
        #expect(body["ref_audio"] as? String == "/data/ai-voices/n-1/reference.wav")
        #expect(body["ref_text"] as? String == "Good evening.")
        #expect(body["voice"] == nil, "the Base model refuses a voice alongside a reference clip")
        #expect(body["stream"] as? Bool == true)
    }

    @Test func aDesignAsksForOneWAVInTheDescribedVoice() {
        let body = AIVoiceRequest.design(AIVoiceCommand.referenceSentence, description: "A deep warm voice.")
        #expect(body["model"] as? String == "mlx-community/Qwen3-TTS-12Hz-1.7B-VoiceDesign-4bit")
        #expect(body["instruct"] as? String == "A deep warm voice.")
        #expect(body["input"] as? String == AIVoiceCommand.referenceSentence)
        #expect(body["response_format"] as? String == "wav")
        #expect(body["stream"] as? Bool == false)
        #expect(body["voice"] == nil)
    }

    @Test func theRequestPostsJSONToTheSpeechEndpoint() throws {
        let request = try AIVoiceRequest.urlRequest(
            base: URL(string: "http://127.0.0.1:5000/")!, body: AIVoiceRequest.stock("Hi.", speaker: "Ryan"), timeout: 9)
        #expect(request.url?.absoluteString == "http://127.0.0.1:5000/v1/audio/speech")
        #expect(request.httpMethod == "POST")
        #expect(request.value(forHTTPHeaderField: "Content-Type") == "application/json")
        #expect(request.timeoutInterval == 9)
        let sent = try #require(JSONSerialization.jsonObject(with: request.httpBody ?? Data()) as? [String: Any])
        #expect(sent["voice"] as? String == "Ryan")
    }

    @Test func eachVoiceResolvesToItsModel() throws {
        let root = try scratch()
        let store = AIVoiceStore(root: root)
        let saved = [AIVoiceEntry(id: "n-0001", name: "N", transcript: "Words.", source: .recorded, created: Date())]
        let stock = AIVoiceChoice.resolve("serena", saved: saved)
        #expect(stock.model == .stock)
        #expect(AIVoiceRequest.speech("x", choice: stock, store: store)?["voice"] as? String == "Serena")
        let mine = AIVoiceChoice.resolve("n-0001", saved: saved)
        #expect(mine.model == .clone)
        #expect(AIVoiceRequest.speech("x", choice: mine, store: store)?["ref_text"] as? String == "Words.")
        let missing = AIVoiceChoice.resolve("gone-0001", saved: saved)
        #expect(missing.model == nil)
        #expect(AIVoiceRequest.speech("x", choice: missing, store: store) == nil)
    }

    /// A streamed request says how much audio the text may take, so a voice
    /// that never says it is done stops near there, not at the model's own
    /// 655 s. A design (one short WAV, not streamed) is left as it was.
    @Test func aStreamedRequestCarriesTheTextsAllowance() throws {
        let root = try scratch()
        let store = AIVoiceStore(root: root)
        let saved = [AIVoiceEntry(id: "n-0001", name: "N", transcript: "Words.", source: .recorded, created: Date())]
        let text = Array(repeating: "word", count: 120).joined(separator: " ")
        // Serena is measured at 2.54 words a second: 979 frames (78.3 s).
        let serena = AIVoiceRequest.speech(text, choice: AIVoiceChoice.resolve("serena", saved: saved), store: store)
        #expect(serena?["max_tokens"] as? Int == 979)
        // A saved voice with no clip to measure is taken at 1 word a second: 162 s.
        let mine = AIVoiceRequest.speech(text, choice: AIVoiceChoice.resolve("n-0001", saved: saved), store: store)
        #expect(mine?["max_tokens"] as? Int == 2025)
        #expect(AIVoiceRequest.stock("Hi.", speaker: "Ryan", maxTokens: 300)["max_tokens"] as? Int == 300)
        #expect(AIVoiceRequest.design("Hi.", description: "Warm.")["max_tokens"] == nil)
    }

    @Test func theStreamIsTwentyFourKilohertzSixteenBitMono() {
        #expect(AIVoiceAudio.sampleRate == 24_000)
        #expect(AIVoiceAudio.seconds(ofPCMBytes: 48_000) == 1)
    }

    @Test func theLoadedModelsAreReadFromTheServersList() {
        let data = Data(#"{"object":"list","data":[{"id":"mlx-community/Qwen3-TTS-12Hz-1.7B-Base-4bit","object":"model"}]}"#.utf8)
        #expect(AIVoiceRuntime.loadedModels(data) == ["mlx-community/Qwen3-TTS-12Hz-1.7B-Base-4bit"])
        #expect(AIVoiceRuntime.loadedModels(Data("nope".utf8)) == nil)
    }
}

// MARK: - The voice library

@Suite struct AIVoiceStoreTests {
    @Test func aVoiceRoundTrips() throws {
        let root = try scratch()
        let store = AIVoiceStore(root: root)
        #expect(store.list().isEmpty)
        let wav = AIVoiceClip.wav(int16: Array(repeating: 100, count: 24_000 * 4))
        let when = Date(timeIntervalSince1970: 1_800_000_000)
        let saved = try store.save(name: "  Narrator ", transcript: " Good evening. ", source: .designed,
                                   description: "Deep and warm.", wav: wav, now: when, random: { 0x0551 })
        #expect(saved.id == "narrator-0551")
        #expect(saved.name == "Narrator")
        #expect(saved.transcript == "Good evening.")
        let listed = store.list()
        #expect(listed == [saved])
        #expect(store.entry("narrator-0551") == saved)
        #expect(try Data(contentsOf: store.referenceURL(saved.id)) == wav)

        let json = try #require(JSONSerialization.jsonObject(
            with: Data(contentsOf: store.folder(saved.id).appendingPathComponent("voice.json"))) as? [String: Any])
        #expect(Set(json.keys) == ["name", "transcript", "source", "description", "created", "wordsPerSecond"])
        #expect(json["wordsPerSecond"] as? Double == 0.5, "2 words in a 4 s clip")
        #expect(json["source"] as? String == "designed")

        #expect(try store.remove(saved.id))
        #expect(store.list().isEmpty)
        #expect(try !store.remove(saved.id))
    }

    @Test func writesLeaveNoHalfVoices() throws {
        let root = try scratch()
        let store = AIVoiceStore(root: root)
        try store.save(name: "A", transcript: "t", source: .recorded, wav: Data([1, 2]), random: { 1 })
        let names = try FileManager.default.contentsOfDirectory(atPath: root.path)
        #expect(names == ["a-0001"], "the staging folder is renamed into place, not left behind")

        // A folder another writer left half done is never listed.
        let half = root.appendingPathComponent("half-0002", isDirectory: true)
        try FileManager.default.createDirectory(at: half, withIntermediateDirectories: true)
        try Data("{}".utf8).write(to: half.appendingPathComponent("voice.json"))
        let staging = root.appendingPathComponent(".incoming-x", isDirectory: true)
        try FileManager.default.createDirectory(at: staging, withIntermediateDirectories: true)
        #expect(store.list().map(\.id) == ["a-0001"])
    }

    @Test func aSaveThatCannotFinishLeavesNothing() throws {
        let root = try scratch()
        let store = AIVoiceStore(root: root)
        #expect(throws: AIVoiceError.emptyTranscript) {
            try store.save(name: "A", transcript: "  ", source: .recorded, wav: Data([1]))
        }
        #expect(throws: AIVoiceError.emptyName) {
            try store.save(name: "", transcript: "t", source: .recorded, wav: Data([1]))
        }
        #expect(store.list().isEmpty)
    }

    @Test func idsAreFolderSafeAndNeverClash() {
        #expect(AIVoiceStore.makeID(name: "Grand Père's  Voice!", existing: [], random: { 0xab }) == "grand-pere-s-voice-00ab")
        #expect(AIVoiceStore.makeID(name: "日本", existing: [], random: { 1 }) == "voice-0001")
        var next: UInt32 = 0
        let id = AIVoiceStore.makeID(name: "A", existing: ["a-0000"], random: { defer { next += 1 }; return next })
        #expect(id == "a-0001")
        #expect(AIVoiceStore.isValidID("narrator-0551"))
        for bad in ["", "../x", "a/b", ".hidden", "Upper", "a b", String(repeating: "a", count: 65)] {
            #expect(!AIVoiceStore.isValidID(bad), "\(bad)")
        }
    }
}

// MARK: - Reference clips

@Suite struct AIVoiceClipTests {
    @Test func tooShortAndTooLongAreRefusedNotCut() throws {
        #expect(throws: AIVoiceError.clipTooShort(2.5)) { try AIVoiceClip.keptSeconds(of: 2.5) }
        #expect(try AIVoiceClip.keptSeconds(of: 3) == 3)
        #expect(try AIVoiceClip.keptSeconds(of: 12) == 12)
        #expect(try AIVoiceClip.keptSeconds(of: 20) == 20)
        // A clip cut to 20 s would be paired with the transcript of all of it.
        #expect(throws: AIVoiceError.clipTooLong(45)) { try AIVoiceClip.keptSeconds(of: 45) }
        #expect(throws: AIVoiceError.clipTooLong(20.5)) { try AIVoiceClip.keptSeconds(of: 20.5) }
        #expect(AIVoiceError.clipTooLong(35).errorDescription?.contains("at most 20 seconds") == true)
    }

    @Test func aTwentySecondStereoFileBecomesTwentySecondsOfMono24k() throws {
        let folder = try scratch()
        let file = try toneFile(seconds: 20, in: folder)
        let wav = try AIVoiceClip.referenceWAV(from: file)
        let seconds = try #require(AIVoiceClip.duration(ofWAV: wav))
        #expect(abs(seconds - 20) < 0.05)
        // 24 kHz, mono, 16-bit in the header.
        let b = [UInt8](wav)
        #expect(Int(b[22]) | Int(b[23]) << 8 == 1)
        #expect(Int(b[24]) | Int(b[25]) << 8 | Int(b[26]) << 16 == 24_000)
        #expect(Int(b[34]) | Int(b[35]) << 8 == 16)
    }

    @Test func aLongerFileIsRefusedNotCut() throws {
        let folder = try scratch()
        let file = try toneFile(seconds: 25, in: folder)
        #expect(throws: AIVoiceError.clipTooLong(25)) { try AIVoiceClip.referenceWAV(from: file) }
    }

    @Test func aShortClipIsKeptWhole() throws {
        let folder = try scratch()
        let wav = try AIVoiceClip.referenceWAV(from: toneFile(seconds: 5, rate: 48_000, channels: 1, in: folder))
        #expect(abs((AIVoiceClip.duration(ofWAV: wav) ?? 0) - 5) < 0.05)
    }

    @Test func aClipUnderThreeSecondsIsRefused() throws {
        let folder = try scratch()
        let file = try toneFile(seconds: 2, in: folder)
        #expect(throws: AIVoiceError.self) { try AIVoiceClip.referenceWAV(from: file) }
        #expect(throws: AIVoiceError.self) { try AIVoiceClip.referenceWAV(from: folder.appendingPathComponent("none.wav")) }
    }

    /// A 35 s clone with its 80-word transcript used to be cut to 20 s and
    /// saved with all 80 words: the clone model got audio and words that did
    /// not match, and the voice read as 4.0 words a second instead of 2.3.
    /// Now it is refused with a message, and nothing is saved.
    @Test func cloningAClipOverTwentySecondsIsRefusedAndSavesNothing() throws {
        let folder = try scratch()
        let store = AIVoiceStore(root: folder.appendingPathComponent("ai-voices"))
        let file = try toneFile(seconds: 35, in: folder)
        let transcript = Array(repeating: "word", count: 80).joined(separator: " ")
        let out = AIVoiceCommands.clone(name: "Long", file: file.path, transcript: transcript, store: store)
        #expect(out.exitCode != 0)
        #expect(out.stderr.joined().contains("at most 20 seconds"), "\(out.stderr)")
        #expect(store.list().isEmpty)
    }

    /// The speed is worked out from what is saved, and kept in `voice.json`.
    @Test func aClonedVoiceKeepsTheSpeedOfTheClipAndTranscriptThatWereSaved() throws {
        let folder = try scratch()
        let store = AIVoiceStore(root: folder.appendingPathComponent("ai-voices"))
        let file = try toneFile(seconds: 12, in: folder)
        let transcript = Array(repeating: "word", count: 30).joined(separator: " ")
        let out = AIVoiceCommands.clone(name: "Tone", file: file.path, transcript: transcript, store: store)
        #expect(out.exitCode == 0, "\(out.stderr)")
        let entry = try #require(store.list().first)
        #expect(abs((entry.wordsPerSecond ?? 0) - 2.5) < 0.01, "30 words in 12 s: \(String(describing: entry.wordsPerSecond))")
        let json = try String(contentsOf: store.folder(entry.id).appendingPathComponent(AIVoiceStore.metadataFileName), encoding: .utf8)
        #expect(json.contains("wordsPerSecond"), "\(json)")
        #expect(abs(AIVoiceSpeed.wordsPerSecond(for: .saved(entry), store: store) - 2.5 * 0.85) < 0.01)
    }

    @Test func cloningFromTheCommandLineSavesTheClip() throws {
        let folder = try scratch()
        let store = AIVoiceStore(root: folder.appendingPathComponent("ai-voices"))
        let file = try toneFile(seconds: 6, in: folder)
        let out = AIVoiceCommands.clone(name: "Tone", file: file.path, transcript: "La la la.", store: store)
        #expect(out.exitCode == 0)
        #expect(store.list().first?.source == .recorded)
        #expect(store.list().first?.transcript == "La la la.")
        #expect(out.stdout.last == "Choose it in Settings, or: " + AIVoiceCommands.applyHint(voiceID: store.list()[0].id),
                "the hint it prints is the one --apply is tested to accept")
        let short = AIVoiceCommands.clone(name: "Short", file: try toneFile(seconds: 1, in: folder).path, transcript: "x", store: store)
        #expect(short.exitCode != 0)
        #expect(store.list().count == 1)
    }
}

// MARK: - The fallback

@Suite struct AIVoiceFallbackTests {
    private func config() -> SpeakerConfig {
        var c = SpeakerConfig()
        c.speakHome = false
        c.speakLocal = true
        c.pauseMedia = false
        c.localEngine = .ai
        c.aiVoice = "narrator-0001"
        return c
    }

    private func announcer(_ log: EventLog, local: FakeLocal, ai: FakeAIVoice, supported: Bool = true,
                           messages: EventLog) -> Announcer {
        Announcer(home: FakeHome(log: log), local: local, media: FakeMedia(log: log), ai: ai, aiSupported: supported,
                  log: { messages.add($0) })
    }

    @Test func theAIVoiceIsToldWhomTheAnnouncementIsForSoItsClipSays() async {
        let log = EventLog(), messages = EventLog()
        let local = FakeLocal(log: log), ai = FakeAIVoice(log: log)
        _ = await announcer(log, local: local, ai: ai, messages: messages)
            .announce("Hello there.", config: config(), force: true, source: "Claude Code")
        #expect(ai.sources == ["Claude Code"])
        #expect(ai.keeps == [true], "keep_spoken_clips is on by default")
        #expect(SpokenClipContext.source == nil, "and only for that announcement")
        #expect(!SpokenClipContext.keep)
    }

    @Test func withKeepSpokenClipsOffNoClipIsAskedFor() async throws {
        let log = EventLog(), messages = EventLog()
        let local = FakeLocal(log: log), ai = FakeAIVoice(log: log)
        var off = config()
        _ = try SettingsActions.applySet(key: .keepSpokenClips, value: .bool(false), to: &off)
        #expect(!off.effectiveKeepSpokenClips)
        _ = await announcer(log, local: local, ai: ai, messages: messages)
            .announce("Hello there.", config: off, force: true, source: "Courier")
        #expect(ai.keeps == [false])
        let back = try JSONDecoder().decode(SpeakerConfig.self, from: JSONEncoder().encode(off))
        #expect(back.keepSpokenClips == false, "saved as keep_spoken_clips")
        #expect(SpeakerConfig().effectiveKeepSpokenClips, "on unless set off")
    }

    @Test func theAIVoiceSpeaksWhenItWorks() async {
        let log = EventLog(), messages = EventLog()
        let local = FakeLocal(log: log), ai = FakeAIVoice(log: log)
        let outcome = await announcer(log, local: local, ai: ai, messages: messages)
            .announce("Hello there.", config: config(), force: true)
        #expect(outcome == .announced(home: .off, local: .spoken, phone: .off))
        #expect(ai.voices == ["narrator-0001"])
        #expect(!log.has("local:start"))
    }

    @Test func whileItIsPreparingTheMacVoiceSpeaks() async {
        let log = EventLog(), messages = EventLog()
        let local = FakeLocal(log: log), ai = FakeAIVoice(log: log)
        ai.error = AIVoiceError.notReady("Preparing the AI voice")
        let outcome = await announcer(log, local: local, ai: ai, messages: messages)
            .announce("Hello there.", config: config(), force: true)
        #expect(outcome == .announced(home: .off, local: .spoken, phone: .off))
        #expect(log.events == ["ai:start", "ai:failed", "local:start", "local:done"])
        #expect(messages.events.contains { $0.hasPrefix("Preparing the AI voice") })
        #expect(local.voices == [SpeakerConfig.defaultLocalVoice])
    }

    @Test func whenItFailsOrTimesOutTheMacVoiceSpeaks() async {
        for error in [AIVoiceError.server("boom"), AIVoiceError.timedOut, AIVoiceError.noAudio] {
            let log = EventLog(), messages = EventLog()
            let local = FakeLocal(log: log), ai = FakeAIVoice(log: log)
            ai.error = error
            let outcome = await announcer(log, local: local, ai: ai, messages: messages)
                .announce("Hello there.", config: config(), force: true)
            #expect(outcome == .announced(home: .off, local: .spoken, phone: .off), "\(error)")
            #expect(messages.events.contains { $0.hasPrefix("AI voice failed") })
        }
    }

    @Test func aMacWithoutAppleSiliconNeverTriesIt() async {
        let log = EventLog(), messages = EventLog()
        let local = FakeLocal(log: log), ai = FakeAIVoice(log: log)
        let outcome = await announcer(log, local: local, ai: ai, supported: false, messages: messages)
            .announce("Hello there.", config: config(), force: true)
        #expect(outcome == .announced(home: .off, local: .spoken, phone: .off))
        #expect(ai.voices.isEmpty)
        #expect(messages.events.contains { $0.contains("Apple silicon") })
    }

    @Test func theCommandLineAllowsForTheAIVoicesTime() {
        var apple = config()
        apple.localEngine = .apple
        let base = VitruvianSpeakerCommandLine.announceTimeout("Hello there.", config: apple, aiVoices: noAIVoices)
        let ai = VitruvianSpeakerCommandLine.announceTimeout("Hello there.", config: config(), aiVoices: noAIVoices)
        #expect(ai > base + AIVoiceSpeaker.coldStartWait - 0.001)
    }

    /// A 50-word announcement in a slow saved voice (1.7 words a second, a
    /// 2.0 words a second clip less the safety) gets a speech limit of about
    /// 103 s, longer than the 75 s the Mac voice's estimate gives. The process
    /// that runs it must be allowed that, not cut off 28 s short of it.
    @Test func theCommandLineAllowsForASlowVoicesOwnTimeLimit() throws {
        let folder = try scratch()
        let store = AIVoiceStore(root: folder.appendingPathComponent("ai-voices"))
        let clip = AIVoiceClip.wav(int16: [Int16](repeating: 0, count: 10 * AIVoiceAudio.sampleRate))
        let slow = try store.save(name: "Fireside", transcript: Array(repeating: "slow", count: 20).joined(separator: " "),
                                  source: .designed, wav: clip)
        var ai = config()
        ai.aiVoice = slow.id
        var apple = ai
        apple.localEngine = .apple
        let text = Array(repeating: "word", count: 50).joined(separator: " ")
        let base = VitruvianSpeakerCommandLine.announceTimeout(text, config: apple, aiVoices: noAIVoices)
        let speechLimit = AIVoiceSpeed.timeLimit(for: text, wordsPerSecond: 1.7)
        #expect(speechLimit > LocalSpeaker.timeLimit(for: text) + 20, "the voice's limit is the longer: \(speechLimit)")
        let timeout = VitruvianSpeakerCommandLine.announceTimeout(text, config: ai, aiVoices: store)
        #expect(timeout >= base + AIVoiceSpeaker.coldStartWait + speechLimit - 0.001, "\(timeout) against \(base) and \(speechLimit)")
        // Through the limit `--say` is given.
        let limit = VitruvianSpeakerCommandLine.timeLimit(for: .say(text), settings: { ai }, aiVoices: store)
        #expect((limit?.seconds ?? 0) >= base + AIVoiceSpeaker.coldStartWait + speechLimit - 0.001)
    }

    @Test func aVoiceThatIsNotReadyAsksForItAndThrowsWithoutWaitingForADownload() async throws {
        let root = try scratch()
        let launcher = RecordingLauncher()
        let runtime = AIVoiceRuntime(layout: AIVoiceLayout(root: root.appendingPathComponent("rt")), supported: true,
                                     http: NoServer(), launcher: launcher, home: root, environment: [:])
        let speaker = AIVoiceSpeaker(runtime: runtime, store: AIVoiceStore(root: root.appendingPathComponent("ai-voices")),
                                     makePlayer: { FakePlayer() }, log: { _ in })
        // Nothing is installed: no waiting at all. The words say which way
        // it went: a wait that ran out says "(the server is still starting)".
        await #expect(throws: AIVoiceError.notReady("Preparing the AI voice")) {
            try await speaker.speak("Hi.", voiceID: "aiden") { _ in }
        }
        let args = try #require(launcher.launches.first)
        #expect(args.first == AIVoiceRuntime.serveFlag)
        #expect(args.contains(AIVoiceModel.stock.id))
        await #expect(throws: AIVoiceError.voiceNotFound("gone-0001")) {
            try await speaker.speak("Hi.", voiceID: "gone-0001") { _ in }
        }
        let intel = AIVoiceSpeaker(runtime: AIVoiceRuntime(layout: runtime.layout, supported: false, http: NoServer(),
                                                           launcher: launcher), store: speaker.store, log: { _ in })
        await #expect(throws: AIVoiceError.unsupported) { try await intel.speak("Hi.", voiceID: "aiden") { _ in } }
    }
}

// MARK: - Streaming playback

@Suite struct AIVoiceStreamTests {
    @Test func piecesArePlayedInWholeSamples() async throws {
        let player = FakePlayer()
        let started = EventLog()
        let messages = EventLog()
        try await AIVoiceSpeaker.play(
            chunks([Data([1, 2, 3]), Data([4]), Data([5, 6, 7, 8, 9]), Data([10])]),
            makePlayer: { player }, text: "Hello there friend.",
            started: { started.add("started:\($0)") }, log: { messages.add($0) })
        #expect(player.pieces.allSatisfy { $0.count % 2 == 0 })
        #expect(player.pieces.reduce(Data(), +) == Data((1...10).map { UInt8($0) }))
        #expect(player.finished)
        #expect(started.events.count == 1)
        #expect(messages.events.first?.hasPrefix("AI voice: first audio after") == true)
    }

    @Test func noAudioIsAFailure() async {
        await #expect(throws: AIVoiceError.noAudio) {
            try await AIVoiceSpeaker.play(chunks([]), makePlayer: { FakePlayer() }, text: "x",
                                          started: { _ in }, log: { _ in })
        }
    }

    @Test func aBrokenStreamStopsThePlayer() async {
        let player = FakePlayer()
        await #expect(throws: AIVoiceError.server("gone")) {
            try await AIVoiceSpeaker.play(chunks([Data(count: 9_600)], failing: AIVoiceError.server("gone")),
                                          makePlayer: { player }, text: "x", started: { _ in }, log: { _ in },
                                          pacing: .fixedPrebuffer)
        }
        #expect(player.stopped)
    }
}

// MARK: - The runtime

@Suite struct AIVoiceRuntimeTests {
    @Test func itStopsAfterFiveIdleMinutes() {
        let policy = AIVoiceIdlePolicy()
        #expect(policy.idle == 5 * 60)
        let start = Date(timeIntervalSince1970: 1_000_000)
        #expect(policy.lastActivity(used: nil, started: start) == start)
        #expect(policy.lastActivity(used: start.addingTimeInterval(-50), started: start) == start)
        let used = start.addingTimeInterval(300)
        #expect(policy.lastActivity(used: used, started: start) == used)
        #expect(!policy.shouldStop(lastActivity: used, now: used.addingTimeInterval(4 * 60 + 59)))
        #expect(policy.shouldStop(lastActivity: used, now: used.addingTimeInterval(5 * 60)))
        #expect(policy.remaining(lastActivity: used, now: used.addingTimeInterval(60)) == 4 * 60)
        #expect(AIVoiceIdlePolicy(idle: 5).idle == 60, "never under a minute")
    }

    @Test func theStatusIsBelievedOnlyWhileTheSupervisorRuns() {
        let file = AIVoiceStatus(phase: .ready)
        #expect(AIVoiceStatus.believed(file: file, supervisorAlive: true, installed: true, supported: true).phase == .ready)
        #expect(AIVoiceStatus.believed(file: file, supervisorAlive: false, installed: true, supported: true).phase == .idle)
        #expect(AIVoiceStatus.believed(file: nil, supervisorAlive: false, installed: false, supported: true).phase == .notInstalled)
        let failed = AIVoiceStatus(phase: .failed, detail: "no disk")
        #expect(AIVoiceStatus.believed(file: failed, supervisorAlive: false, installed: false, supported: true).line == "Error: no disk")
        #expect(AIVoiceStatus.believed(file: file, supervisorAlive: true, installed: true, supported: false).phase == .unsupported)
        #expect(AIVoiceStatus(phase: .preparing, detail: "Loading").line == "Preparing… Loading")
        #expect(AIVoiceStatus(phase: .notInstalled).line == "Not installed")
    }

    @Test func startingAsksForTheModelAndLaunchesOneSupervisor() throws {
        let root = try scratch()
        let launcher = RecordingLauncher()
        let layout = AIVoiceLayout(root: root)
        let runtime = AIVoiceRuntime(layout: layout, supported: true, http: NoServer(), launcher: launcher, home: root, environment: [:])
        try runtime.start(model: .clone, idle: 600)
        #expect(try String(contentsOf: layout.wantedModelFile, encoding: .utf8) == AIVoiceModel.clone.id)
        #expect(FileManager.default.fileExists(atPath: layout.activityFile.path))
        #expect(launcher.launches == [[AIVoiceRuntime.serveFlag, "--folder", root.path, "--model", AIVoiceModel.clone.id,
                                       "--idle", "600", "--door", "app"]])
        let intel = AIVoiceRuntime(layout: layout, supported: false, http: NoServer(), launcher: launcher)
        #expect(throws: AIVoiceError.unsupported) { try intel.start(model: .stock) }
    }

    @Test func theSupervisorsCommandLineReadsBack() {
        let args = AIVoiceRuntime.serveArguments(folder: URL(fileURLWithPath: "/data/rt"), model: .stock, idle: 1200, owner: 42,
                                                 door: .extension)
        guard case .success(.serve(let options))? = AIVoiceCommand.parse(args) else {
            Issue.record("did not parse \(args)")
            return
        }
        #expect(options == AIVoiceSupervisor.Options(folder: URL(fileURLWithPath: "/data/rt", isDirectory: true),
                                                     model: .stock, idle: 1200, owner: 42, door: .extension))
        #expect(AIVoiceSupervisor.Options.parse(["--folder", "relative", "--model", AIVoiceModel.stock.id]) == nil)
        #expect(AIVoiceSupervisor.Options.parse(["--folder", "/x", "--model", "other/model"]) == nil)
        #expect(AIVoiceSupervisor.Options.parse(["--folder", "/x", "--model", AIVoiceModel.stock.id, "--idle", "-1"]) == nil)
    }

    @Test func aModelInTheDownloadCacheIsFound() throws {
        let home = try scratch()
        let runtime = AIVoiceRuntime(layout: AIVoiceLayout(root: home), http: NoServer(), launcher: RecordingLauncher(),
                                     home: home, environment: [:])
        #expect(!runtime.modelDownloaded(.stock))
        let snapshots = home.appendingPathComponent(".cache/huggingface/hub/models--mlx-community--Qwen3-TTS-12Hz-1.7B-CustomVoice-4bit/snapshots")
        // Another revision than the pinned one does not count.
        let other = snapshots.appendingPathComponent("0000000000000000000000000000000000000000")
        try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
        try Data().write(to: other.appendingPathComponent("model.safetensors"))
        #expect(!runtime.modelDownloaded(.stock))
        let snapshot = snapshots.appendingPathComponent(AIVoiceModel.stock.revision)
        try FileManager.default.createDirectory(at: snapshot, withIntermediateDirectories: true)
        try Data().write(to: snapshot.appendingPathComponent("model.safetensors"))
        #expect(runtime.modelDownloaded(.stock))
        #expect(!runtime.modelDownloaded(.clone))
    }

    @Test func theInstallIsPinnedAndHashed() throws {
        let root = try scratch()
        let installer = AIVoiceInstaller(layout: AIVoiceLayout(root: root), runner: RecordingRunner(),
                                         downloader: FakeDownloader(Data()), environment: [:], home: root, lock: "pkg==1 \\\n    --hash=sha256:00\n")
        let commands = installer.commands(uv: URL(fileURLWithPath: "/bin/uv"))
        #expect(commands[0] == ["/bin/uv", "venv", "--python", "3.12", "--clear", root.appendingPathComponent("venv").path])
        #expect(commands[1].contains("--require-hashes"))
        #expect(commands[1].suffix(2) == ["-r", root.appendingPathComponent("requirements.lock").path])
        #expect(!installer.isInstalled)
    }

    @Test func theShippedLockMatchesItsSourceAndPinsMLXAudio() throws {
        let file = packageRoot().appendingPathComponent("Resources/ai-voice/requirements.lock")
        let text = try String(contentsOf: file, encoding: .utf8)
        #expect(AIVoiceLock.requirements == text.trimmingCharacters(in: .newlines),
                "AIVoiceLock.swift must be a copy of Resources/ai-voice/requirements.lock")
        #expect(text.contains("mlx-audio==0.6.8"))
        // Every requirement carries at least one hash, so --require-hashes holds.
        let pins = text.split(separator: "\n").filter { !$0.hasPrefix(" ") && !$0.hasPrefix("#") && $0.contains("==") }
        #expect(pins.count > 20)
        #expect(pins.allSatisfy { $0.hasSuffix("\\") }, "a pin without a hash line after it")
    }
}

// MARK: - uv

@Suite struct AIVoiceUVTests {
    @Test func uvIsFoundOnPathThenTheUsualPlaces() throws {
        let root = try scratch()
        let layout = AIVoiceLayout(root: root)
        let home = URL(fileURLWithPath: "/Users/someone")
        let candidates = AIVoiceUV.candidates(path: "/a:/b", home: home, layout: layout).map(\.path)
        #expect(candidates == ["/a/uv", "/b/uv", "/Users/someone/.local/bin/uv", "/opt/homebrew/bin/uv",
                               root.appendingPathComponent("uv/uv-aarch64-apple-darwin/uv").path])
        #expect(AIVoiceUV.locate(path: "/a:/b", home: home, layout: layout, isExecutable: { $0 == "/opt/homebrew/bin/uv" })?.path
                == "/opt/homebrew/bin/uv")
        #expect(AIVoiceUV.locate(path: nil, home: home, layout: layout, isExecutable: { _ in false }) == nil)
    }

    @Test func theDownloadIsPinnedToARealRelease() {
        #expect(AIVoiceUV.downloadURL.absoluteString.hasPrefix("https://github.com/astral-sh/uv/releases/download/\(AIVoiceUV.version)/"))
        #expect(AIVoiceUV.sha256.count == 64)
        #expect(AIVoiceUV.sha256Hex(Data("abc".utf8)) == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    }

    @Test func aDownloadThatDoesNotMatchIsNeverRun() async throws {
        let root = try scratch()
        let downloader = FakeDownloader(Data("not uv".utf8))
        let runner = RecordingRunner()
        await #expect(throws: AIVoiceError.checksumMismatch) {
            _ = try await AIVoiceUV.fetch(layout: AIVoiceLayout(root: root), downloader: downloader, runner: runner)
        }
        #expect(downloader.urls == [AIVoiceUV.downloadURL])
        #expect(runner.runs.isEmpty, "nothing from the download was unpacked or run")
        #expect(!FileManager.default.fileExists(atPath: root.appendingPathComponent("uv").path))
    }

    @Test func aDownloadThatMatchesIsUnpacked() async throws {
        let root = try scratch()
        let archive = Data("pretend archive".utf8)
        let runner = RecordingRunner()
        // The fake tar unpacks nothing, so the binary is missing: the
        // checksum passed and tar was run on the archive.
        await #expect(throws: AIVoiceError.self) {
            _ = try await AIVoiceUV.fetch(layout: AIVoiceLayout(root: root), downloader: FakeDownloader(archive), runner: runner,
                                          expected: AIVoiceUV.sha256Hex(archive))
        }
        #expect(runner.runs.first?.first == "/usr/bin/tar")
        #expect(runner.runs.first?.contains("-xzf") == true)
    }
}

// MARK: - The command line

@Suite struct AIVoiceCommandTests {
    @Test func theFlagsParse() {
        #expect(AIVoiceCommand.parse(["--ai-voice-design", "Narrator", "A deep voice"]) == .success(.design(name: "Narrator", description: "A deep voice")))
        #expect(AIVoiceCommand.parse(["--ai-voice-clone", "Mum", "~/mum.m4a", "Hello love"]) == .success(.clone(name: "Mum", file: "~/mum.m4a", transcript: "Hello love")))
        #expect(AIVoiceCommand.parse(["--ai-voice-list"]) == .success(.list))
        #expect(AIVoiceCommand.parse(["--ai-voice-remove", "mum-0001"]) == .success(.remove("mum-0001")))
        #expect(AIVoiceCommand.parse(["--ai-voice-prepare"]) == .success(.prepare))
        #expect(AIVoiceCommand.parse(["--say", "--ai-voice-list"]) == nil)
        for bad in [["--ai-voice-design", "Only a name"], ["--ai-voice-clone", "A", "file"], ["--ai-voice-remove", "../x"],
                    ["--ai-voice-list", "extra"], ["--ai-voice-design", " ", "d"], [AIVoiceRuntime.serveFlag]] {
            guard case .failure? = AIVoiceCommand.parse(bad) else {
                Issue.record("\(bad) should be a usage error")
                continue
            }
        }
    }

    @Test func theCommandLineRunsThemAndSaysWhatTextIsNot() {
        #expect(VitruvianSpeakerCommandLine.parse(["--ai-voice-list"]) == .aiVoice(.success(.list)))
        // A flag's name inside `--say` text stays text.
        #expect(VitruvianSpeakerCommandLine.parse(["--say", "--ai-voice-list"]) == .say("--ai-voice-list"))
        #expect(VitruvianSpeakerCommandLine.timeLimit(for: .aiVoice(.success(.list)), settings: { SpeakerConfig() }, aiVoices: noAIVoices) == nil)
        #expect(VitruvianSpeakerCommandLine.timeLimit(for: .aiVoice(.success(.design(name: "a", description: "b"))),
                                                     settings: { SpeakerConfig() }, aiVoices: noAIVoices)?.seconds == 3600)
    }

    @Test func listingAndRemovingUseTheLibrary() throws {
        let root = try scratch()
        let store = AIVoiceStore(root: root)
        #expect(AIVoiceCommands.list(store: store).stdout.contains { $0.contains("none yet") })
        try store.save(name: "Narrator", transcript: "t", source: .designed, wav: Data([0, 0]), random: { 5 })
        let listed = AIVoiceCommands.list(store: store).stdout
        #expect(listed.contains { $0.contains("aiden") })
        #expect(listed.contains { $0.contains("narrator-0005") && $0.contains("Narrator (designed)") })
        #expect(AIVoiceCommands.remove("narrator-0005", store: store).exitCode == 0)
        #expect(AIVoiceCommands.remove("narrator-0005", store: store).exitCode != 0)
    }

    @Test func designingOnAMacThatCannotRunItSaysSo() async throws {
        let root = try scratch()
        let runtime = AIVoiceRuntime(layout: AIVoiceLayout(root: root), supported: false, http: NoServer(), launcher: RecordingLauncher())
        let out = await AIVoiceCommands.design(name: "N", description: "d", runtime: runtime,
                                               store: AIVoiceStore(root: root), progress: { _ in })
        #expect(out.exitCode != 0)
        #expect(out.stderr.first?.contains("Apple silicon") == true)
    }

    @Test func theReferenceSentenceIsAboutEightSeconds() {
        // A calm narrator reads 2.5 to 3 words a second.
        let words = AIVoiceCommand.referenceSentence.split(separator: " ").count
        #expect((20...28).contains(words))
    }
}
