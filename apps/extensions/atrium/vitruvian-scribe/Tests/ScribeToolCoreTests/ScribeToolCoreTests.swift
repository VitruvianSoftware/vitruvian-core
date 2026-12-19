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

import Foundation
import VitruvianToolKit
import VitruvianToolProtocol
import XCTest

@testable import ScribeToolCore

// MARK: - Test Doubles

private final class FakeHost: ScribeHost, @unchecked Sendable {
    let lock = NSLock()
    var language: String = "en"
    var storage: [String: JSONValue] = [:]
    var messages: [(String, String)] = []
    var openedURLs: [String] = []
    var pastedTexts: [String] = []
    var copiedTexts: [String] = []
    var statuses: [ScribeIslandStatus] = []
    var rendered: [(String, UITree)] = []
    var runnableSnapshots: [[String]] = []
    var logs: [String] = []
    var supportedFeatures: Set<ProtocolFeature> = Set(ProtocolFeature.allCases)
    var pasteOutcome: PasteOutcome = .pasted
    var queuedWork: [@Sendable () -> Void] = []
    var autoFlushScheduled = true

    func value(_ key: String) -> JSONValue? {
        lock.withLock { storage[key] }
    }

    func setValue(_ value: JSONValue, for key: String) {
        lock.withLock { storage[key] = value }
    }

    func showMessage(_ message: String, icon: String) {
        lock.withLock { messages.append((message, icon)) }
    }

    func open(_ url: String) -> Bool {
        lock.withLock { openedURLs.append(url) }
        return true
    }

    func paste(_ text: String) -> PasteOutcome {
        lock.withLock {
            pastedTexts.append(text)
            return pasteOutcome
        }
    }

    func copyText(_ text: String) -> Bool {
        lock.withLock {
            copiedTexts.append(text)
            return true
        }
    }

    func status(_ status: ScribeIslandStatus) {
        lock.withLock { statuses.append(status) }
    }

    func render(panel: String, _ tree: UITree) {
        lock.withLock { rendered.append((panel, tree)) }
    }

    func setRunnable(_ commands: [String]) {
        lock.withLock { runnableSnapshots.append(commands) }
    }

    func supports(_ feature: ProtocolFeature) -> Bool {
        lock.withLock { supportedFeatures.contains(feature) }
    }

    func log(_ message: String) {
        lock.withLock { logs.append(message) }
    }

    func scheduleOnToolThread(_ work: @escaping @Sendable () -> Void) {
        let immediate = lock.withLock { () -> Bool in
            if autoFlushScheduled { return true }
            queuedWork.append(work)
            return false
        }
        if immediate {
            work()
        }
    }

    func flushScheduled() {
        while true {
            let batch = lock.withLock { () -> [@Sendable () -> Void] in
                let copy = queuedWork
                queuedWork.removeAll()
                return copy
            }
            if batch.isEmpty { break }
            for work in batch { work() }
        }
    }

    /// Plays the tool thread, as the real host does: runs queued tool-thread work
    /// on the calling thread, a whole block at a time, until `condition` holds.
    /// Set `autoFlushScheduled = false` before starting the background work;
    /// with it on, that work runs inline on a background thread, and the test
    /// can see a half-finished step (`finishTranscription` sets the transcript
    /// and state before it writes history and pastes).
    @discardableResult
    func runToolThread(until condition: () -> Bool, timeout: TimeInterval = 30) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            flushScheduled()
            if condition() { return true }
            Thread.sleep(forTimeInterval: 0.02)
        }
        flushScheduled()
        return condition()
    }
}

private final class FakeAudioCapture: AudioCapturing, @unchecked Sendable {
    let lock = NSLock()
    var permission: MicrophonePermissionStatus = .authorized
    var devices: [AudioInputDevice] = [
        AudioInputDevice(deviceID: 1, uid: "built-in-mic", name: "MacBook Pro Microphone", isDefault: true),
        AudioInputDevice(deviceID: 2, uid: "usb-mic", name: "Studio USB Mic", isDefault: false),
    ]
    var samplesToReturn: [Float] = [Float](repeating: 0.25, count: 16_000)
    var cancelled = false
    var onSamplesCallback: (@Sendable ([Float]) -> Void)?

    func microphonePermission() -> MicrophonePermissionStatus {
        lock.withLock { permission }
    }

    func availableInputDevices() -> [AudioInputDevice] {
        lock.withLock { devices }
    }

    func startCapture(deviceUID: String?, onSamples: @escaping @Sendable ([Float]) -> Void) throws -> String {
        lock.withLock {
            cancelled = false
            onSamplesCallback = onSamples
            if let uid = deviceUID, let match = devices.first(where: { $0.uid == uid }) {
                return match.name
            }
            return devices.first?.name ?? "Default Mic"
        }
    }

    func stopCapture() -> [Float] {
        lock.withLock {
            onSamplesCallback = nil
            return samplesToReturn
        }
    }

    func cancelCapture() {
        lock.withLock {
            cancelled = true
            onSamplesCallback = nil
        }
    }
}

private final class FakeEngine: TranscriptionEngine, @unchecked Sendable {
    let lock = NSLock()
    var batchResult = "Um, hello world from Vitruvian Scribe."
    var streamFeedResult = "Hello world"
    var streamFinalResult = "Um, hello world from Vitruvian Scribe."
    var resetCount = 0
    var batchCalls = 0
    var streamFinalizeCalls = 0
    var shutdownCalls = 0

    func ensureRuntime(onProgress: @escaping @Sendable (Double) -> Void) throws -> URL {
        URL(fileURLWithPath: "/tmp/fake/libtranscribe.dylib")
    }

    func loadModel(modelPath: String) throws -> LoadedModelInfo {
        LoadedModelInfo(path: modelPath, architecture: "parakeet", variant: "0.6b",
                        backend: "Metal", supportsStreaming: true, supportsLanguageDetect: false,
                        languages: ["en"])
    }

    func transcribeBatch(modelPath: String, pcm: [Float], language: String?, useVad: Bool,
                         vadModelPath: String?) throws -> String {
        lock.withLock {
            batchCalls += 1
            return batchResult
        }
    }

    func streamBegin(modelPath: String, language: String?) throws -> LoadedModelInfo {
        try loadModel(modelPath: modelPath)
    }

    func streamFeed(pcm: [Float]) throws -> String {
        lock.withLock { streamFeedResult }
    }

    func streamFinalize() throws -> String {
        lock.withLock {
            streamFinalizeCalls += 1
            return streamFinalResult
        }
    }

    func streamReset() {
        lock.withLock { resetCount += 1 }
    }

    func shutdown() {
        lock.withLock { shutdownCalls += 1 }
    }
}

private final class FakeDownloader: ModelDownloading, @unchecked Sendable {
    let lock = NSLock()
    var progressHandler: (@Sendable (Double, String) -> Void)?
    var completeHandler: (@Sendable (Result<URL, Error>) -> Void)?
    var startedModelIDs: [String] = []
    var cancelCount = 0

    func startDownload(model: CatalogModel, onProgress: @escaping @Sendable (Double, String) -> Void,
                       onComplete: @escaping @Sendable (Result<URL, Error>) -> Void) {
        lock.withLock {
            startedModelIDs.append(model.id)
            progressHandler = onProgress
            completeHandler = onComplete
        }
    }

    func cancel() {
        let cb = lock.withLock { () -> (@Sendable (Result<URL, Error>) -> Void)? in
            cancelCount += 1
            return completeHandler
        }
        cb?(.failure(ModelDownloadError.cancelled))
    }

    func emitProgress(_ fraction: Double, _ detail: String) {
        let cb = lock.withLock { progressHandler }
        cb?(fraction, detail)
    }

    func emitComplete(_ result: Result<URL, Error>) {
        let cb = lock.withLock { completeHandler }
        cb?(result)
    }
}

private final class FakeClock: @unchecked Sendable {
    private let lock = NSLock()
    private var current: Date

    init(_ start: Date = Date(timeIntervalSince1970: 1_700_000_000)) {
        self.current = start
    }

    func now() -> Date { lock.withLock { current } }
    func advance(by seconds: TimeInterval) { lock.withLock { current = current.addingTimeInterval(seconds) } }
}

// MARK: - Tests

final class ScribeToolCoreTests: XCTestCase {
    private func makeTempDir(_ name: String) throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-scribe-test-\(name)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    private func sampleCatalog() -> ModelCatalog {
        let parakeet = CatalogModel(
            id: "parakeet-unified-en-0.6b",
            name: "Parakeet Unified English 0.6B",
            description: "Best all-around choice for English dictation",
            repository: "handy-computer/parakeet-unified-en-0.6b-gguf",
            revision: "7e948f21b7bdbac698d3318db9d350f1096f3b6c",
            languages: ["en"],
            capabilities: ModelCapabilities(streaming: true, translate: false, languageDetection: false, timestamps: true),
            quant: "Q8_0",
            role: "asr",
            curated: true,
            files: [
                "Q8_0": ModelFileVariant(
                    filename: "parakeet-unified-en-0.6b-Q8_0.gguf",
                    size: 731_357_568,
                    sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795"
                )
            ]
        )
        let canary = CatalogModel(
            id: "canary-180m-flash",
            name: "Canary 180M Flash",
            description: "Fast compact model",
            repository: "handy-computer/canary-180m-flash-gguf",
            revision: "abc123",
            languages: ["en", "de", "es", "fr"],
            capabilities: ModelCapabilities(streaming: false),
            quant: "Q8_0",
            role: "asr",
            curated: true,
            files: [
                "Q8_0": ModelFileVariant(
                    filename: "canary-180m-flash-Q8_0.gguf",
                    size: 218_103_808,
                    sha256: "0000000000000000000000000000000000000000000000000000000000000000"
                )
            ]
        )
        return ModelCatalog(schema: 2, models: [parakeet, canary])
    }

    private func installFakeHFModel(hubDir: URL, model: CatalogModel) throws -> URL {
        let variant = try XCTUnwrap(model.defaultFile)
        let snapDir = hubDir
            .appendingPathComponent(model.hfCacheDirectoryName, isDirectory: true)
            .appendingPathComponent("snapshots", isDirectory: true)
            .appendingPathComponent(model.revision, isDirectory: true)
        try FileManager.default.createDirectory(at: snapDir, withIntermediateDirectories: true)
        let fileURL = snapDir.appendingPathComponent(variant.filename)
        try Data("GGUF-fake".utf8).write(to: fileURL)
        return fileURL
    }

    func testTextPostProcessorRemovesFillersAndPreservesRealWords() {
        XCTAssertEqual(
            TextPostProcessor.clean("Um, hello uh world, hmm how are you?", removeFillerWords: true),
            "Hello world, how are you?"
        )
        XCTAssertEqual(
            TextPostProcessor.clean("Bring an umbrella and hum a tune.", removeFillerWords: true),
            "Bring an umbrella and hum a tune."
        )
        XCTAssertEqual(
            TextPostProcessor.clean("Um, keep this um filler", removeFillerWords: false),
            "Um, keep this um filler"
        )
        XCTAssertEqual(TextPostProcessor.clean("   uh   um   ", removeFillerWords: true), "")
    }

    func testModelResolverPrefersHuggingFaceCacheOverToolData() throws {
        let root = try makeTempDir("resolver")
        let dataDir = root.appendingPathComponent("ToolData", isDirectory: true)
        let hfDir = root.appendingPathComponent("hf-hub", isDirectory: true)
        let catalog = sampleCatalog()
        let model = try XCTUnwrap(catalog.model(id: "parakeet-unified-en-0.6b"))
        let resolver = ModelResolver(dataFolder: dataDir, huggingFaceHubDir: hfDir, bundleRoot: root)

        XCTAssertNil(resolver.resolve(model))

        // Install into ToolData first
        let tdDest = try XCTUnwrap(resolver.toolDataDestination(for: model))
        try FileManager.default.createDirectory(at: tdDest.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("tooldata".utf8).write(to: tdDest)
        XCTAssertEqual(resolver.resolve(model)?.source, .toolData)

        // Install into HF cache: HF cache must win!
        _ = try installFakeHFModel(hubDir: hfDir, model: model)
        XCTAssertEqual(resolver.resolve(model)?.source, .huggingFaceCache)

        // Delete removes ToolData only, leaving HF cache intact
        XCTAssertTrue(try resolver.deleteToolDataModel(model))
        XCTAssertEqual(resolver.resolve(model)?.source, .huggingFaceCache)
    }

    func testSHA256VerifierDetectsMatchAndMismatch() throws {
        let dir = try makeTempDir("sha")
        let file = dir.appendingPathComponent("sample.bin")
        let payload = Data("vitruvian-scribe-test".utf8)
        try payload.write(to: file)

        let expected = SHA256Verifier.hexDigest(of: payload)
        XCTAssertEqual(expected.count, 64)
        XCTAssertTrue(try SHA256Verifier.verify(fileAt: file, expectedHex: expected))
        XCTAssertFalse(try SHA256Verifier.verify(fileAt: file, expectedHex: String(repeating: "0", count: 64)))
    }

    func testSQLiteHistoryStoreAppendRecentDeleteAndPrune() throws {
        let dir = try makeTempDir("sqlite")
        let store = try SQLiteHistoryStore(databaseURL: dir.appendingPathComponent("history.sqlite"), maxEntries: 3)

        let e1 = try store.append(text: "First", modelID: "m1", durationMs: 500)
        _ = try store.append(text: "Second", modelID: "m1", durationMs: 600)
        let e3 = try store.append(text: "Third", modelID: "m1", durationMs: 700)
        let e4 = try store.append(text: "Fourth", modelID: "m1", durationMs: 800)

        let recent = try store.recent(limit: 10)
        XCTAssertEqual(recent.map(\.text), ["Fourth", "Third", "Second"])
        XCTAssertEqual(try store.latest()?.id, e4.id)

        try store.delete(id: e3.id)
        XCTAssertEqual(try store.recent(limit: 10).map(\.text), ["Fourth", "Second"])

        // Deleting already-pruned id is a clean no-op
        try store.delete(id: e1.id)
        try store.clear()
        XCTAssertTrue(try store.recent(limit: 10).isEmpty)
    }

    func testWorkerFramingRoundTripOverPipe() throws {
        let pipe = Pipe()
        let req = WorkerRequest(id: 7, op: .transcribeBatch, libraryPath: "/lib.dylib",
                                modelPath: "/model.gguf", language: "en", useVad: true)
        let pcm: [Float] = [0.0, 0.25, -0.5, 1.0, -1.0]
        try WorkerFraming.writeFrame(req, pcm: pcm, to: pipe.fileHandleForWriting.fileDescriptor)
        let (decodedReq, decodedPCM) = try WorkerFraming.readFrame(
            WorkerRequest.self, from: pipe.fileHandleForReading.fileDescriptor
        )
        XCTAssertEqual(decodedReq, req)
        XCTAssertEqual(decodedPCM, pcm)
    }

    func testWAVAudioLoaderParses16BitPCMAndResamples() throws {
        let dir = try makeTempDir("wav")
        let wavURL = dir.appendingPathComponent("tone.wav")
        // Build a valid 16 kHz mono 16-bit PCM WAV with 4 samples
        let samples: [Int16] = [0, 16384, -16384, 32767]
        var data = Data()
        data.append(contentsOf: "RIFF".utf8)
        let dataChunkSize = UInt32(samples.count * 2)
        var riffSize = (36 + dataChunkSize).littleEndian
        withUnsafeBytes(of: &riffSize) { data.append(contentsOf: $0) }
        data.append(contentsOf: "WAVEfmt ".utf8)
        var fmtSize = UInt32(16).littleEndian
        withUnsafeBytes(of: &fmtSize) { data.append(contentsOf: $0) }
        var audioFmt = UInt16(1).littleEndian
        var channels = UInt16(1).littleEndian
        var sampleRate = UInt32(16_000).littleEndian
        var byteRate = UInt32(32_000).littleEndian
        var blockAlign = UInt16(2).littleEndian
        var bitsPerSample = UInt16(16).littleEndian
        withUnsafeBytes(of: &audioFmt) { data.append(contentsOf: $0) }
        withUnsafeBytes(of: &channels) { data.append(contentsOf: $0) }
        withUnsafeBytes(of: &sampleRate) { data.append(contentsOf: $0) }
        withUnsafeBytes(of: &byteRate) { data.append(contentsOf: $0) }
        withUnsafeBytes(of: &blockAlign) { data.append(contentsOf: $0) }
        withUnsafeBytes(of: &bitsPerSample) { data.append(contentsOf: $0) }
        data.append(contentsOf: "data".utf8)
        var dataLenLE = dataChunkSize.littleEndian
        withUnsafeBytes(of: &dataLenLE) { data.append(contentsOf: $0) }
        for s in samples {
            var le = s.littleEndian
            withUnsafeBytes(of: &le) { data.append(contentsOf: $0) }
        }
        try data.write(to: wavURL)

        let loaded = try WAVAudioLoader.load16kMonoFloat32(from: wavURL)
        XCTAssertEqual(loaded.count, 4)
        XCTAssertEqual(loaded[0], 0.0, accuracy: 0.001)
        XCTAssertEqual(loaded[1], 0.5, accuracy: 0.001)
        XCTAssertEqual(loaded[2], -0.5, accuracy: 0.001)
    }

    func testDictationFlowAndAccessibilityFallbackOn32003() throws {
        let root = try makeTempDir("flow")
        let dataDir = root.appendingPathComponent("ToolData", isDirectory: true)
        let hfDir = root.appendingPathComponent("hf-hub", isDirectory: true)
        let catalog = sampleCatalog()
        let model = try XCTUnwrap(catalog.model(id: "parakeet-unified-en-0.6b"))
        _ = try installFakeHFModel(hubDir: hfDir, model: model)

        let host = FakeHost()
        host.pasteOutcome = .permissionDenied // Simulate Atrium -32003 Accessibility refusal
        let audio = FakeAudioCapture()
        let engine = FakeEngine()
        let downloader = FakeDownloader()
        let history = try SQLiteHistoryStore(databaseURL: dataDir.appendingPathComponent("history.sqlite"))
        let clock = FakeClock()

        let scribe = ScribeTool(
            host: host,
            catalog: catalog,
            resolver: ModelResolver(dataFolder: dataDir, huggingFaceHubDir: hfDir, bundleRoot: root),
            audio: audio,
            engine: engine,
            downloader: downloader,
            history: history,
            clock: { clock.now() }
        )
        scribe.start()

        // No history yet -> pasteLastTranscript refuses
        XCTAssertThrowsError(try scribe.pasteLastTranscript()) { err in
            XCTAssertTrue(err is CommandRefused)
        }

        // Start recording
        try scribe.toggleDictation()
        if case .recording(let startedAt, _, _) = scribe.state {
            XCTAssertEqual(startedAt, clock.now())
        } else {
            XCTFail("Expected .recording state, got \(scribe.state)")
        }
        XCTAssertEqual(host.statuses.last?.state, .busy)
        XCTAssertNotNil(host.statuses.last?.since)

        // Stop recording and wait for background streamQueue to finish. The
        // test thread runs the finish step whole, so paste and history are done
        // once the transcript shows.
        clock.advance(by: 1.5)
        host.lock.withLock { host.autoFlushScheduled = false }
        try scribe.toggleDictation()
        host.runToolThread(until: { scribe.lastTranscript != nil })
        host.lock.withLock { host.autoFlushScheduled = true }

        XCTAssertEqual(scribe.state, .idle)
        XCTAssertEqual(scribe.lastTranscript, "Hello world from Vitruvian Scribe.")
        // Tried paste, got -32003, fell back to clipboard + HUD notice!
        XCTAssertEqual(host.pastedTexts, ["Hello world from Vitruvian Scribe."])
        XCTAssertEqual(host.copiedTexts, ["Hello world from Vitruvian Scribe."])
        XCTAssertTrue(scribe.accessibilityNeedsPermission)
        XCTAssertTrue(host.messages.contains { $0.0.contains("grant Accessibility") })
        XCTAssertEqual(try history.latest()?.text, "Hello world from Vitruvian Scribe.")
    }

    func testDownloadProgressThrottlesRenderAndFormatsShortActivity() throws {
        let root = try makeTempDir("throttle")
        let dataDir = root.appendingPathComponent("ToolData", isDirectory: true)
        let hfDir = root.appendingPathComponent("hf-hub", isDirectory: true)
        let catalog = sampleCatalog()

        let host = FakeHost()
        let audio = FakeAudioCapture()
        let engine = FakeEngine()
        let downloader = FakeDownloader()
        let history = try SQLiteHistoryStore(databaseURL: dataDir.appendingPathComponent("history.sqlite"))
        let clock = FakeClock()

        let scribe = ScribeTool(
            host: host,
            catalog: catalog,
            resolver: ModelResolver(dataFolder: dataDir, huggingFaceHubDir: hfDir, bundleRoot: root),
            audio: audio,
            engine: engine,
            downloader: downloader,
            history: history,
            clock: { clock.now() }
        )
        scribe.start()

        scribe.downloadModel(id: "canary-180m-flash")
        let initialIslandRenders = host.rendered.filter { $0.0 == ScribeTool.islandPanel }.count

        // Emit 10 progress ticks within 0.05s: throttling must hold back renders (< 0.30s interval)
        for i in 1...10 {
            clock.advance(by: 0.005)
            downloader.emitProgress(Double(i) * 0.05, "Downloading \(i * 5)%")
        }
        let rendersDuringBurst = host.rendered.filter { $0.0 == ScribeTool.islandPanel }.count
        XCTAssertEqual(rendersDuringBurst, initialIslandRenders, "Throttling must suppress burst ui/render calls")

        // Verify activity string is localized UIText and <= 6 chars
        let lastStatus = try XCTUnwrap(host.statuses.last)
        XCTAssertEqual(lastStatus.state, .busy)
        let activityText = lastStatus.activity?.text(for: "en")
        XCTAssertEqual(activityText, "50%")
        XCTAssertLessThanOrEqual(activityText?.count ?? 99, 6)

        // Advancing >= 0.30s + tick flushes pending render
        clock.advance(by: 0.35)
        scribe.tick()
        let rendersAfterTick = host.rendered.filter { $0.0 == ScribeTool.islandPanel }.count
        XCTAssertEqual(rendersAfterTick, initialIslandRenders + 1)
    }

    func testPanelsRespectOlderAppFeatureGating() throws {
        let root = try makeTempDir("compat")
        let dataDir = root.appendingPathComponent("ToolData", isDirectory: true)
        let hfDir = root.appendingPathComponent("hf-hub", isDirectory: true)
        let catalog = sampleCatalog()

        let host = FakeHost()
        host.supportedFeatures = [] // Older Atrium without choice, sections, openSettings
        let scribe = ScribeTool(
            host: host,
            catalog: catalog,
            resolver: ModelResolver(dataFolder: dataDir, huggingFaceHubDir: hfDir, bundleRoot: root),
            audio: FakeAudioCapture(),
            engine: FakeEngine(),
            downloader: FakeDownloader(),
            history: try SQLiteHistoryStore(databaseURL: dataDir.appendingPathComponent("history.sqlite"))
        )
        scribe.start()

        let island = scribe.islandPage()
        let settings = scribe.settingsPage()
        for tree in [island, settings] {
            for block in tree.blocks {
                switch block.content {
                case .choice:
                    XCTFail("Older app without .choice must not receive a choice block")
                case .heading(let h):
                    XCTAssertNil(h.section, "Older app without .sections must not receive heading.section")
                case .toggle(let t):
                    XCTAssertNil(t.help, "Older app without .sections must not receive toggle.help")
                default:
                    break
                }
            }
        }

        // open_settings on older app keeps panel instead of returning .open("settings")
        let oldAnswer = scribe.islandEvent(PanelEvent(block: "open_settings", kind: .tap))
        XCTAssertEqual(oldAnswer, .keep)

        // On modern app with .openSettings, returns .open("settings")
        host.supportedFeatures = [.openSettings, .choice, .sections]
        let modernAnswer = scribe.islandEvent(PanelEvent(block: "open_settings", kind: .tap))
        XCTAssertEqual(modernAnswer, .open(ScribeTool.settingsPanel))
    }

    func testIdleWorkerUnloadsAfterTimeoutAndRespawnsOnNextDictation() throws {
        let root = try makeTempDir("idle-unload")
        let dataDir = root.appendingPathComponent("ToolData", isDirectory: true)
        let hfDir = root.appendingPathComponent("hf-hub", isDirectory: true)
        let catalog = sampleCatalog()
        let model = try XCTUnwrap(catalog.model(id: "parakeet-unified-en-0.6b"))
        _ = try installFakeHFModel(hubDir: hfDir, model: model)

        let host = FakeHost()
        let audio = FakeAudioCapture()
        let engine = FakeEngine()
        let downloader = FakeDownloader()
        let history = try SQLiteHistoryStore(databaseURL: dataDir.appendingPathComponent("history.sqlite"))
        let clock = FakeClock()

        let scribe = ScribeTool(
            host: host,
            catalog: catalog,
            resolver: ModelResolver(dataFolder: dataDir, huggingFaceHubDir: hfDir, bundleRoot: root),
            audio: audio,
            engine: engine,
            downloader: downloader,
            history: history,
            clock: { clock.now() },
            idleUnloadSeconds: 300
        )
        scribe.start()

        // Complete a dictation so the worker is active.
        try scribe.toggleDictation()
        clock.advance(by: 1.0)
        host.lock.withLock { host.autoFlushScheduled = false }
        try scribe.toggleDictation()
        host.runToolThread(until: { scribe.state == .idle })
        host.lock.withLock { host.autoFlushScheduled = true }
        XCTAssertEqual(scribe.state, .idle)

        // Before the idle timeout expires, tick() must keep the worker warm.
        clock.advance(by: 299)
        scribe.tick()
        Thread.sleep(forTimeInterval: 0.05)
        XCTAssertEqual(engine.lock.withLock { engine.shutdownCalls }, 0)

        // Once idle >= 300s, tick() shuts down the worker once and clears activeBackendName.
        clock.advance(by: 2)
        scribe.tick()
        let shutdownDeadline = Date().addingTimeInterval(3.0)
        while engine.lock.withLock({ engine.shutdownCalls }) < 1 && Date() < shutdownDeadline {
            Thread.sleep(forTimeInterval: 0.02)
        }
        XCTAssertEqual(engine.lock.withLock { engine.shutdownCalls }, 1)
        XCTAssertNil(scribe.activeBackendName)

        // Subsequent ticks while still idle must not call shutdown() repeatedly.
        clock.advance(by: 600)
        scribe.tick()
        Thread.sleep(forTimeInterval: 0.05)
        XCTAssertEqual(engine.lock.withLock { engine.shutdownCalls }, 1)

        // A second dictation re-arms the idle timer and unloads again after 300s.
        try scribe.toggleDictation()
        clock.advance(by: 1.0)
        try scribe.toggleDictation()
        let deadline2 = Date().addingTimeInterval(3.0)
        while (scribe.state != .idle || engine.lock.withLock { engine.streamFinalizeCalls } < 2) && Date() < deadline2 {
            Thread.sleep(forTimeInterval: 0.02)
        }
        clock.advance(by: 301)
        scribe.tick()
        let shutdownDeadline2 = Date().addingTimeInterval(3.0)
        while engine.lock.withLock({ engine.shutdownCalls }) < 2 && Date() < shutdownDeadline2 {
            Thread.sleep(forTimeInterval: 0.02)
        }
        XCTAssertEqual(engine.lock.withLock { engine.shutdownCalls }, 2)
    }

    func testIdleWorkerDoesNotUnloadWhileRecording() throws {
        let root = try makeTempDir("idle-recording")
        let dataDir = root.appendingPathComponent("ToolData", isDirectory: true)
        let hfDir = root.appendingPathComponent("hf-hub", isDirectory: true)
        let catalog = sampleCatalog()
        let model = try XCTUnwrap(catalog.model(id: "parakeet-unified-en-0.6b"))
        _ = try installFakeHFModel(hubDir: hfDir, model: model)

        let host = FakeHost()
        let audio = FakeAudioCapture()
        let engine = FakeEngine()
        let downloader = FakeDownloader()
        let history = try SQLiteHistoryStore(databaseURL: dataDir.appendingPathComponent("history.sqlite"))
        let clock = FakeClock()

        let scribe = ScribeTool(
            host: host,
            catalog: catalog,
            resolver: ModelResolver(dataFolder: dataDir, huggingFaceHubDir: hfDir, bundleRoot: root),
            audio: audio,
            engine: engine,
            downloader: downloader,
            history: history,
            clock: { clock.now() },
            idleUnloadSeconds: 300
        )
        scribe.start()

        try scribe.toggleDictation()
        // Long dictation (> 300s) must never shut down the active worker mid-recording.
        clock.advance(by: 600)
        scribe.tick()
        Thread.sleep(forTimeInterval: 0.05)
        XCTAssertEqual(engine.lock.withLock { engine.shutdownCalls }, 0)

        scribe.cancelDictation()
    }
}
