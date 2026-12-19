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
import VitruvianToolKit
import VitruvianToolProtocol
import XCTest

@testable import ScribeToolCore

// MARK: - Test Doubles

private final class LockedValue<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var value: T

    init(_ value: T) {
        self.value = value
    }

    func withLock<R>(_ body: (inout T) -> R) -> R {
        lock.lock()
        defer { lock.unlock() }
        return body(&value)
    }
}

private final class MockColabCommandRunner: ColabCommandRunning, @unchecked Sendable {
    typealias Handler = @Sendable ([String], (@Sendable (String) -> Void)?) async throws -> ColabCommandResult

    private let lock = NSLock()
    private var recordedArguments: [[String]] = []
    private let handler: Handler

    init(handler: @escaping Handler) {
        self.handler = handler
    }

    var invocations: [[String]] {
        lock.withLock { recordedArguments }
    }

    func run(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?,
        stdinData: Data?,
        timeout: TimeInterval?,
        onOutputLine: (@Sendable (String) -> Void)?
    ) async throws -> ColabCommandResult {
        lock.withLock { recordedArguments.append(arguments) }
        return try await handler(arguments, onOutputLine)
    }

    func spawnLongRunning(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?
    ) throws -> any ColabLongRunningProcess {
        throw ColabError.tunnelFailed(detail: "unused in batch tests")
    }
}

private final class MockColabBatchTranscriber: ColabBatchTranscribing, @unchecked Sendable {
    let lock = NSLock()
    var availability: ColabCLIAvailability = .notInstalled(installHint: ColabCLIAvailability.installHint)
    var delaySeconds: TimeInterval = 0
    var resultToReturn: ColabBatchTranscriptResult?
    var errorToThrow: Error?
    var capturedOptions: [ColabBatchOptions] = []
    var didCancel = false

    func checkAvailability() async -> ColabCLIAvailability {
        lock.withLock { availability }
    }

    func transcribe(
        options: ColabBatchOptions,
        onProgress: (@Sendable (String, Double?) -> Void)?
    ) async throws -> ColabBatchTranscriptResult {
        lock.withLock { capturedOptions.append(options) }
        onProgress?("Provisioning Colab \(options.accelerator.shortLabel) GPU…", 0.25)

        let delay = lock.withLock { delaySeconds }
        if delay > 0 {
            do {
                try await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            } catch {
                lock.withLock { didCancel = true }
                throw error
            }
        }
        if Task.isCancelled {
            lock.withLock { didCancel = true }
            throw CancellationError()
        }

        if let err = lock.withLock({ errorToThrow }) {
            throw err
        }

        onProgress?("Downloading transcript…", 0.92)
        return lock.withLock {
            resultToReturn ?? ColabBatchTranscriptResult(
                segments: [
                    ColabBatchSegment(speaker: "Speaker 1", start: 0.0, end: 3.2, text: "Welcome everyone."),
                ],
                formattedText: "[00:00] Speaker 1: Welcome everyone.",
                rawText: "Welcome everyone.",
                durationMs: 3200,
                detectedLanguage: "en",
                modelID: options.historyModelID,
                diarized: options.diarize
            )
        }
    }
}

private final class TestScribeHost: ScribeHost, @unchecked Sendable {
    let lock = NSLock()
    var language: String = "en"
    var storage: [String: JSONValue] = [:]
    var messages: [(String, String)] = []
    var pastedTexts: [String] = []
    var copiedTexts: [String] = []
    var statuses: [ScribeIslandStatus] = []
    var rendered: [(String, UITree)] = []
    var runnableSnapshots: [[String]] = []
    var logs: [String] = []
    var supportedFeatures: Set<ProtocolFeature> = Set(ProtocolFeature.allCases)

    func value(_ key: String) -> JSONValue? { lock.withLock { storage[key] } }
    func setValue(_ value: JSONValue, for key: String) { lock.withLock { storage[key] = value } }
    func showMessage(_ message: String, icon: String) { lock.withLock { messages.append((message, icon)) } }
    func open(_ url: String) -> Bool { true }
    func paste(_ text: String) -> PasteOutcome {
        lock.withLock {
            pastedTexts.append(text)
            return .pasted
        }
    }
    func copyText(_ text: String) -> Bool {
        lock.withLock {
            copiedTexts.append(text)
            return true
        }
    }
    func status(_ status: ScribeIslandStatus) { lock.withLock { statuses.append(status) } }
    func render(panel: String, _ tree: UITree) { lock.withLock { rendered.append((panel, tree)) } }
    func setRunnable(_ commands: [String]) { lock.withLock { runnableSnapshots.append(commands) } }
    func supports(_ feature: ProtocolFeature) -> Bool { lock.withLock { supportedFeatures.contains(feature) } }
    func log(_ message: String) { lock.withLock { logs.append(message) } }
    // Like the real host, tool-thread work runs one block at a time on a single
    // thread: it is queued here and the test thread runs it in
    // `runScheduledWork()`. Running it inline on the caller's thread (the Colab
    // task's) let the test see `state == .idle` from the start of
    // `finishTranscription` before its history write and paste had run.
    var scheduledWork: [@Sendable () -> Void] = []

    func scheduleOnToolThread(_ work: @escaping @Sendable () -> Void) {
        lock.withLock { scheduledWork.append(work) }
    }

    func runScheduledWork() {
        while true {
            let batch = lock.withLock { () -> [@Sendable () -> Void] in
                defer { scheduledWork.removeAll() }
                return scheduledWork
            }
            if batch.isEmpty { return }
            batch.forEach { $0() }
        }
    }
}

private final class TestAudioCapture: AudioCapturing, @unchecked Sendable {
    func microphonePermission() -> MicrophonePermissionStatus { .authorized }
    func availableInputDevices() -> [AudioInputDevice] { [] }
    func startCapture(deviceUID: String?, onSamples: @escaping @Sendable ([Float]) -> Void) throws -> String { "Mic" }
    func stopCapture() -> [Float] { [] }
    func cancelCapture() {}
}

private final class TestEngine: TranscriptionEngine, @unchecked Sendable {
    func ensureRuntime(onProgress: @escaping @Sendable (Double) -> Void) throws -> URL { URL(fileURLWithPath: "/dev/null") }
    func loadModel(modelPath: String) throws -> LoadedModelInfo {
        LoadedModelInfo(path: modelPath, architecture: "parakeet", variant: "0.6b",
                        backend: "Metal", supportsStreaming: true, supportsLanguageDetect: false, languages: ["en"])
    }
    func transcribeBatch(modelPath: String, pcm: [Float], language: String?, useVad: Bool, vadModelPath: String?) throws -> String { "" }
    func streamBegin(modelPath: String, language: String?) throws -> LoadedModelInfo { try loadModel(modelPath: modelPath) }
    func streamFeed(pcm: [Float]) throws -> String { "" }
    func streamFinalize() throws -> String { "" }
    func streamReset() {}
    func shutdown() {}
}

private final class TestDownloader: ModelDownloading, @unchecked Sendable {
    func startDownload(model: CatalogModel, onProgress: @escaping @Sendable (Double, String) -> Void,
                       onComplete: @escaping @Sendable (Result<URL, Error>) -> Void) {}
    func cancel() {}
}

// MARK: - Tests

final class ColabBatchTranscriberTests: XCTestCase {
    private func makeTempDir(_ name: String) throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-scribe-colab-test-\(name)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return dir
    }

    func testDiarizationFormattingMapsSpeakersAndTimestamps() throws {
        XCTAssertEqual(ColabBatchTranscriber.formatTimestamp(0), "00:00")
        XCTAssertEqual(ColabBatchTranscriber.formatTimestamp(65.9), "01:05")
        XCTAssertEqual(ColabBatchTranscriber.formatTimestamp(3661.2), "01:01:01")

        XCTAssertEqual(ColabBatchTranscriber.normalizeSpeakerLabel("SPEAKER_00"), "Speaker 1")
        XCTAssertEqual(ColabBatchTranscriber.normalizeSpeakerLabel("SPEAKER_01"), "Speaker 2")
        XCTAssertEqual(ColabBatchTranscriber.normalizeSpeakerLabel("Speaker 3"), "Speaker 3")

        let json = """
        {
          "text": "Hello team. Let's get started.",
          "formatted_text": "",
          "duration_ms": 12450,
          "language": "en",
          "model": "large-v3-turbo",
          "diarized": true,
          "segments": [
            { "speaker": "SPEAKER_00", "start": 0.4, "end": 4.2, "text": "Hello team." },
            { "speaker": "SPEAKER_01", "start": 65.0, "end": 70.1, "text": "Let's get started." }
          ]
        }
        """.data(using: .utf8)!

        let decoded = try ColabBatchTranscriber.decodeResult(
            from: json,
            modelID: "colab:large-v3-turbo+diarize"
        )
        XCTAssertTrue(decoded.diarized)
        XCTAssertEqual(decoded.durationMs, 12450)
        XCTAssertEqual(decoded.detectedLanguage, "en")
        XCTAssertEqual(decoded.modelID, "colab:large-v3-turbo+diarize")
        XCTAssertEqual(
            decoded.formattedText,
            "[00:00] Speaker 1: Hello team.\n[01:05] Speaker 2: Let's get started."
        )
    }

    func testColabBatchTranscriberHappyPathWithDiarizationAndTokenForwarding() async throws {
        let dir = try makeTempDir("happy")
        let audioURL = dir.appendingPathComponent("meeting.m4a")
        try Data("FAKE_M4A".utf8).write(to: audioURL)

        let capturedScript = LockedValue<String>("")
        let runner = MockColabCommandRunner { args, onOutputLine in
            let sub = args.first ?? ""
            switch sub {
            case "exec":
                if let fIdx = args.firstIndex(of: "-f"), fIdx + 1 < args.count {
                    let scriptPath = args[fIdx + 1]
                    let text = (try? String(contentsOfFile: scriptPath, encoding: .utf8)) ?? ""
                    capturedScript.withLock { $0 = text }
                }
                onOutputLine?("[scribe] 0.65 | Transcribing audio on GPU...")
                onOutputLine?("[scribe] 0.80 | Running pyannote speaker diarization...")
                return ColabCommandResult(exitCode: 0, stdout: "ok\n", stderr: "")
            case "download":
                if args.count >= 5 {
                    let localDest = args[4]
                    let payload = """
                    {
                      "text": "Good morning. Thanks for joining.",
                      "formatted_text": "[00:00] Speaker 1: Good morning.\\n[00:04] Speaker 2: Thanks for joining.",
                      "duration_ms": 42500,
                      "language": "en",
                      "model": "large-v3-turbo",
                      "diarized": true,
                      "segments": [
                        { "speaker": "SPEAKER_00", "start": 0.0, "end": 3.5, "text": "Good morning." },
                        { "speaker": "SPEAKER_01", "start": 4.2, "end": 8.0, "text": "Thanks for joining." }
                      ]
                    }
                    """
                    try Data(payload.utf8).write(to: URL(fileURLWithPath: localDest))
                }
                return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
            default:
                return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
            }
        }

        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let transcriber = ColabBatchTranscriber(
            cli: cli,
            environment: ["MY_CUSTOM_HF_TOKEN": "hf_secret_do_not_embed"]
        )

        let progressStages = LockedValue<[String]>([])
        let result = try await transcriber.transcribe(
            options: ColabBatchOptions(
                audioPath: audioURL,
                accelerator: .a100,
                model: "large-v3-turbo",
                diarize: true,
                language: "en",
                huggingFaceTokenEnvVar: "MY_CUSTOM_HF_TOKEN"
            ),
            onProgress: { stage, _ in
                progressStages.withLock { $0.append(stage) }
            }
        )

        XCTAssertEqual(result.modelID, "colab:large-v3-turbo+diarize")
        XCTAssertEqual(result.durationMs, 42500)
        XCTAssertTrue(result.diarized)
        XCTAssertEqual(
            result.formattedText,
            "[00:00] Speaker 1: Good morning.\n[00:04] Speaker 2: Thanks for joining."
        )

        let invocations = runner.invocations
        XCTAssertEqual(invocations.map { $0.first ?? "" }, ["new", "upload", "exec", "download", "stop"])
        XCTAssertTrue(invocations[0].contains("A100"))
        XCTAssertEqual(invocations[1].last, "scribe_input.m4a")
        XCTAssertTrue(invocations[2].contains("HF_TOKEN=hf_secret_do_not_embed"))
        XCTAssertEqual(invocations[3][3], "scribe_out/result.json")

        let script = capturedScript.withLock { $0 }
        XCTAssertFalse(script.contains("hf_secret_do_not_embed"), "Token must NEVER be embedded in generated Python script")
        XCTAssertTrue(script.contains("whisperx"))
        XCTAssertTrue(script.contains("DiarizationPipeline"))
        XCTAssertFalse(progressStages.withLock { $0 }.isEmpty)
    }

    func testColabBatchTranscriberFailsFastWhenHFTokenMissing() async throws {
        let dir = try makeTempDir("missing-token")
        let audioURL = dir.appendingPathComponent("meeting.wav")
        try Data("RIFF".utf8).write(to: audioURL)

        let runner = MockColabCommandRunner { _, _ in
            XCTFail("colab CLI must not be invoked when HF_TOKEN is missing")
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }
        let cli = ColabCLI(
            runner: runner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let transcriber = ColabBatchTranscriber(cli: cli, environment: [:])

        do {
            _ = try await transcriber.transcribe(
                options: ColabBatchOptions(audioPath: audioURL, diarize: true)
            )
            XCTFail("Expected missingHuggingFaceToken error")
        } catch let error as ColabBatchError {
            XCTAssertEqual(error, .missingHuggingFaceToken(envVar: "HF_TOKEN"))
        }
        XCTAssertTrue(runner.invocations.isEmpty)
    }

    func testColabBatchTranscriberAlwaysStopsOnExecFailureAndCancellation() async throws {
        let dir = try makeTempDir("cleanup")
        let audioURL = dir.appendingPathComponent("call.mp3")
        try Data("MP3".utf8).write(to: audioURL)

        // 1. Failure during exec still triggers `colab stop`.
        let failRunner = MockColabCommandRunner { args, _ in
            if args.first == "exec" {
                return ColabCommandResult(exitCode: 1, stdout: "", stderr: "CUDA out of memory")
            }
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }
        let failCLI = ColabCLI(
            runner: failRunner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let failTranscriber = ColabBatchTranscriber(cli: failCLI, environment: [:])

        do {
            _ = try await failTranscriber.transcribe(
                options: ColabBatchOptions(audioPath: audioURL, accelerator: .t4, model: "medium", diarize: false)
            )
            XCTFail("Expected exec failure")
        } catch is ColabError {
            // Expected
        }
        XCTAssertEqual(failRunner.invocations.map { $0.first ?? "" }, ["new", "upload", "exec", "stop"])

        // 2. Task cancellation during exec still triggers `colab stop`.
        let execEntered = expectation(description: "exec entered")
        let cancelRunner = MockColabCommandRunner { args, _ in
            if args.first == "exec" {
                execEntered.fulfill()
                while !Task.isCancelled {
                    try await Task.sleep(nanoseconds: 20_000_000)
                }
                throw ColabError.cancelled
            }
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }
        let cancelCLI = ColabCLI(
            runner: cancelRunner,
            executablePath: "/opt/homebrew/bin/colab",
            isExecutableFile: { $0 == "/opt/homebrew/bin/colab" }
        )
        let cancelTranscriber = ColabBatchTranscriber(cli: cancelCLI, environment: [:])

        let task = Task {
            try await cancelTranscriber.transcribe(
                options: ColabBatchOptions(audioPath: audioURL, accelerator: .l4, model: "large-v3")
            )
        }
        await fulfillment(of: [execEntered], timeout: 5)
        task.cancel()

        do {
            _ = try await task.value
            XCTFail("Expected cancellation")
        } catch is CancellationError {
            // Expected
        } catch ColabError.cancelled {
            // Expected
        }
        XCTAssertEqual(cancelRunner.invocations.map { $0.first ?? "" }, ["new", "upload", "exec", "stop"])
    }

    func testWorkerScriptGenerationCoversFasterWhisperAndWhisperXBranches() throws {
        let nonDiarize = try ColabBatchTranscriber.buildWorkerScript(
            inputFilename: "scribe_input.mp4",
            model: "medium",
            diarize: false,
            language: nil
        )
        XCTAssertTrue(nonDiarize.contains("ffmpeg"))
        XCTAssertTrue(nonDiarize.contains("16000"))
        XCTAssertTrue(nonDiarize.contains("faster-whisper"))
        XCTAssertTrue(nonDiarize.contains("WhisperModel"))
        XCTAssertTrue(nonDiarize.contains("/content/scribe_out"))

        let diarize = try ColabBatchTranscriber.buildWorkerScript(
            inputFilename: "scribe_input.wav",
            model: "large-v3",
            diarize: true,
            language: "es"
        )
        XCTAssertTrue(diarize.contains("whisperx"))
        XCTAssertTrue(diarize.contains("DiarizationPipeline"))
        XCTAssertTrue(diarize.contains("HF_TOKEN"))
    }

    func testSQLiteHistoryImportPreservesSchemaAndModelID() throws {
        let dir = try makeTempDir("history")
        let dbURL = dir.appendingPathComponent("history.sqlite")
        let store = try SQLiteHistoryStore(databaseURL: dbURL)

        // Existing local dictation entry
        _ = try store.append(text: "Local note", modelID: "parakeet-unified-en-0.6b", durationMs: 1200)

        let colabResult = ColabBatchTranscriptResult(
            segments: [
                ColabBatchSegment(speaker: "Speaker 1", start: 0.0, end: 5.0, text: "Agenda item one."),
            ],
            formattedText: "[00:00] Speaker 1: Agenda item one.",
            rawText: "Agenda item one.",
            durationMs: 5000,
            detectedLanguage: "en",
            modelID: "colab:large-v3-turbo+diarize",
            diarized: true
        )
        let imported = try ColabBatchTranscriber.appendToHistory(colabResult, into: store)
        XCTAssertEqual(imported?.modelID, "colab:large-v3-turbo+diarize")
        XCTAssertEqual(imported?.durationMs, 5000)

        let recent = try store.recent(limit: 10)
        XCTAssertEqual(recent.count, 2)
        XCTAssertEqual(recent[0].text, "[00:00] Speaker 1: Agenda item one.")
        XCTAssertEqual(recent[0].modelID, "colab:large-v3-turbo+diarize")
        XCTAssertEqual(recent[1].text, "Local note")
    }

    func testCLIFlagParsingAndDataFolderResolution() throws {
        let parsed = try ColabTranscribeCLIOptions.parse([
            "--transcribe-colab", "/tmp/all-hands.mp4",
            "--gpu", "a100",
            "--model", "large-v3",
            "--diarize",
            "--language", "auto",
            "--hf-token-env", "WORK_HF_TOKEN",
            "--no-history",
            "--json",
        ])
        XCTAssertEqual(parsed.audioPath, "/tmp/all-hands.mp4")
        XCTAssertEqual(parsed.accelerator, .a100)
        XCTAssertEqual(parsed.model, "large-v3")
        XCTAssertTrue(parsed.diarize)
        XCTAssertNil(parsed.language)
        XCTAssertEqual(parsed.hfTokenEnvVar, "WORK_HF_TOKEN")
        XCTAssertFalse(parsed.saveHistory)
        XCTAssertTrue(parsed.jsonOutput)

        let explicitLang = try ColabTranscribeCLIOptions.parse([
            "--transcribe-colab", "/tmp/sample.wav",
            "--gpu", "H100",
            "--language", "ja",
        ])
        XCTAssertEqual(explicitLang.accelerator, .h100)
        XCTAssertEqual(explicitLang.model, "large-v3-turbo")
        XCTAssertEqual(explicitLang.language, "ja")
        XCTAssertTrue(explicitLang.saveHistory)

        XCTAssertThrowsError(try ColabTranscribeCLIOptions.parse(["--transcribe-colab", "/tmp/a.wav", "--gpu", "CPU"]))
        XCTAssertThrowsError(try ColabTranscribeCLIOptions.parse(["--transcribe-colab", "/tmp/a.wav", "--model", "tiny"]))
        XCTAssertThrowsError(try ColabTranscribeCLIOptions.parse(["--transcribe-colab"]))

        let home = URL(fileURLWithPath: "/Users/tester", isDirectory: true)
        XCTAssertEqual(
            ColabTranscribeCLIOptions.historyDatabaseURL(environment: [:], homeDirectory: home).path,
            "/Users/tester/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.scribe/history.sqlite"
        )
        XCTAssertEqual(
            ColabTranscribeCLIOptions.historyDatabaseURL(
                environment: ["VITRUVIAN_SCRIBE_DATA_FOLDER": "/tmp/custom-scribe-data"],
                homeDirectory: home
            ).path,
            "/tmp/custom-scribe-data/history.sqlite"
        )
    }

    func testScribeToolColabOffloadStateTransitionsPreferencesAndPanels() throws {
        let dir = try makeTempDir("tool")
        let dataDir = dir.appendingPathComponent("ToolData", isDirectory: true)
        let host = TestScribeHost()
        host.storage["colabGpuTier"] = .string("A100")
        host.storage["colabModel"] = .string("large-v3")
        host.storage["colabDiarize"] = .bool(true)

        let mockColab = MockColabBatchTranscriber()
        mockColab.delaySeconds = 0.15
        mockColab.availability = .notInstalled(installHint: ColabCLIAvailability.installHint)

        let history = try SQLiteHistoryStore(databaseURL: dataDir.appendingPathComponent("history.sqlite"))
        let scribe = ScribeTool(
            host: host,
            catalog: ModelCatalog(schema: 2, models: []),
            resolver: ModelResolver(dataFolder: dataDir, huggingFaceHubDir: dir, bundleRoot: dir),
            audio: TestAudioCapture(),
            engine: TestEngine(),
            downloader: TestDownloader(),
            history: history,
            colabTranscriber: mockColab
        )
        scribe.start()

        XCTAssertEqual(scribe.prefs.colabGpuTier, "A100")
        XCTAssertEqual(scribe.prefs.colabModel, "large-v3")
        XCTAssertTrue(scribe.prefs.colabDiarize)

        // Missing file path refuses cleanly.
        XCTAssertThrowsError(try scribe.transcribeFileOnColab()) { err in
            XCTAssertTrue(err is CommandRefused)
        }

        // Settings panel renders Colab install hint and controls.
        let settingsBefore = scribe.settingsPage()
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.withoutEscapingSlashes]
        let settingsJSON = String(data: try encoder.encode(settingsBefore), encoding: .utf8) ?? ""
        XCTAssertTrue(settingsJSON.contains(ColabCLIAvailability.installHint))
        XCTAssertTrue(settingsJSON.contains("settings_colab_gpu"))
        XCTAssertTrue(settingsJSON.contains("settings_colab_model"))
        XCTAssertTrue(settingsJSON.contains("settings_colab_diarize"))

        // Start Colab offload via island field submit.
        let meetingURL = dir.appendingPathComponent("standup.m4a")
        try Data("audio".utf8).write(to: meetingURL)
        _ = scribe.islandEvent(PanelEvent(block: "colab_file_path", kind: .submit, value: .string(meetingURL.path)))

        guard case .offloadingToColab(let fileName, _, _) = scribe.state else {
            return XCTFail("Expected .offloadingToColab state, got \(scribe.state)")
        }
        XCTAssertEqual(fileName, "standup.m4a")
        XCTAssertEqual(host.statuses.last?.state, .busy)
        XCTAssertLessThanOrEqual(host.statuses.last?.activity?.text(for: "en").count ?? 99, 6)
        XCTAssertEqual(host.runnableSnapshots.last?.contains("cancelDictation"), true)

        // Wait for completion. The test thread plays the tool thread, so the
        // completion block (state, history, paste) runs whole before the state
        // is read again. The deadline only bounds the mock's 0.15 s job.
        let deadline = Date().addingTimeInterval(30.0)
        while Date() < deadline {
            host.runScheduledWork()
            if scribe.state == .idle { break }
            Thread.sleep(forTimeInterval: 0.02)
        }
        XCTAssertEqual(scribe.state, .idle)
        XCTAssertEqual(scribe.lastTranscript, "[00:00] Speaker 1: Welcome everyone.")
        XCTAssertEqual(host.pastedTexts, ["[00:00] Speaker 1: Welcome everyone."])
        XCTAssertEqual(try history.latest()?.modelID, "colab:large-v3+diarize")

        let captured = mockColab.lock.withLock { mockColab.capturedOptions.last }
        XCTAssertEqual(captured?.accelerator, .a100)
        XCTAssertEqual(captured?.model, "large-v3")
        XCTAssertEqual(captured?.diarize, true)

        // Test cancellation during .offloadingToColab.
        mockColab.delaySeconds = 5.0
        try scribe.transcribeFileOnColab(fileURL: meetingURL)
        guard case .offloadingToColab = scribe.state else {
            return XCTFail("Expected .offloadingToColab state")
        }
        scribe.cancelDictation()
        XCTAssertEqual(scribe.state, .idle)

        let cancelDeadline = Date().addingTimeInterval(2.0)
        while mockColab.lock.withLock({ !mockColab.didCancel }) && Date() < cancelDeadline {
            Thread.sleep(forTimeInterval: 0.02)
        }
        XCTAssertTrue(mockColab.lock.withLock { mockColab.didCancel })
    }
}
