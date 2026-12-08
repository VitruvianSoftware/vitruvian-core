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
import Darwin
import Foundation
import Testing
@testable import VitruvianSpeakerCore

// MARK: - Test Doubles

private final class MockColabRunner: ColabCommandRunning, @unchecked Sendable {
    private let lock = NSLock()
    private var _commands: [[String]] = []
    private var _spawned: [(executable: String, arguments: [String])] = []
    var spawnedPID: Int32 = 42424
    var spawnedRunning = true
    var stopError: Error?

    var commands: [[String]] { lock.withLock { _commands } }
    var spawned: [(executable: String, arguments: [String])] { lock.withLock { _spawned } }

    func run(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?,
        stdinData: Data?,
        timeout: TimeInterval?,
        onOutputLine: (@Sendable (String) -> Void)?
    ) async throws -> ColabCommandResult {
        lock.withLock { _commands.append(arguments) }
        if arguments.contains("stop"), let stopError {
            throw stopError
        }
        return ColabCommandResult(exitCode: 0, stdout: "ok\n", stderr: "")
    }

    func spawnLongRunning(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?
    ) throws -> any ColabLongRunningProcess {
        lock.withLock { _spawned.append((executable, arguments)) }
        return MockLongRunningProcess(pid: spawnedPID, isRunning: spawnedRunning)
    }
}

private final class MockLongRunningProcess: ColabLongRunningProcess, @unchecked Sendable {
    let processIdentifier: Int32?
    private let lock = NSLock()
    private var _isRunning: Bool
    private(set) var terminated = false

    init(pid: Int32?, isRunning: Bool = true) {
        self.processIdentifier = pid
        self._isRunning = isRunning
    }

    var isRunning: Bool { lock.withLock { _isRunning } }
    var recentStderr: String { "" }

    func terminate() {
        lock.withLock {
            terminated = true
            _isRunning = false
        }
    }

    func waitForExit() async -> Int32 { 0 }
}

private final class MockLoopbackURLProtocol: URLProtocol {
    private static let lock = NSLock()
    private nonisolated(unsafe) static var handler: (@Sendable (URLRequest) throws -> (Int, [Data]))?

    static func setHandler(_ newHandler: (@Sendable (URLRequest) throws -> (Int, [Data]))?) {
        lock.withLock { handler = newHandler }
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let current = Self.lock.withLock { Self.handler }
        guard let current, let url = request.url else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        do {
            let (status, chunks) = try current(request)
            let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: nil)!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            for chunk in chunks {
                client?.urlProtocol(self, didLoad: chunk)
            }
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

private final class RecordingStream: AIVoiceStreaming, @unchecked Sendable {
    private let lock = NSLock()
    private var _requests: [URLRequest] = []
    let chunks: [Data]
    let error: Error?

    var requests: [URLRequest] { lock.withLock { _requests } }

    init(chunks: [Data] = [], error: Error? = nil) {
        self.chunks = chunks
        self.error = error
    }

    func stream(_ request: URLRequest) -> AIVoiceAudioStream {
        lock.withLock { _requests.append(request) }
        let parts = chunks
        let failure = error
        return AIVoiceAudioStream(AsyncThrowingStream { continuation in
            for part in parts {
                continuation.yield(part)
            }
            if let failure {
                continuation.finish(throwing: failure)
            } else {
                continuation.finish()
            }
        })
    }
}

private final class TestPCMPlayer: PCMStreamPlaying, @unchecked Sendable {
    private let lock = NSLock()
    private var _enqueued: [Data] = []
    private(set) var finished = false
    private(set) var stopped = false

    var enqueued: [Data] { lock.withLock { _enqueued } }

    func enqueue(_ pcm: Data) throws { lock.withLock { _enqueued.append(pcm) } }
    func finish() async throws { lock.withLock { finished = true } }
    func stop() { lock.withLock { stopped = true } }
}

private func makeScratchFolder() throws -> URL {
    let dir = FileManager.default.temporaryDirectory
        .appendingPathComponent("colab-tts-test-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

private func makeFakeColabExecutable(in dir: URL) throws -> String {
    let path = dir.appendingPathComponent("colab").path
    let created = FileManager.default.createFile(
        atPath: path,
        contents: Data("#!/bin/sh\nexit 0\n".utf8),
        attributes: [.posixPermissions: 0o755]
    )
    #expect(created)
    return path
}

// MARK: - Tests

@Suite("Colab TTS Session", .serialized)
struct ColabTTSSessionTests {

    @Test("CLI parsing covers start, status, stop, defaults, and rejects invalid flags")
    func cliParsing() {
        #expect(
            VitruvianSpeakerCommandLine.parse(["--colab-tts", "start"])
                == .colabTTS(.success(.start(accelerator: .l4, model: .qwen3TtsBf16, idleMinutes: 60)))
        )
        #expect(
            VitruvianSpeakerCommandLine.parse([
                "--colab-tts", "start", "--gpu", "A100", "--model", "omnivoice", "--idle-minutes", "90",
            ]) == .colabTTS(.success(.start(accelerator: .a100, model: .omniVoice, idleMinutes: 90)))
        )
        #expect(
            VitruvianSpeakerCommandLine.parse(["--colab-tts", "status"])
                == .colabTTS(.success(.status(json: false)))
        )
        #expect(
            VitruvianSpeakerCommandLine.parse(["--colab-tts", "status", "--json"])
                == .colabTTS(.success(.status(json: true)))
        )
        #expect(
            VitruvianSpeakerCommandLine.parse(["--colab-tts", "stop"])
                == .colabTTS(.success(.stop))
        )

        // Reject invalid inputs
        if case .colabTTS(.failure) = VitruvianSpeakerCommandLine.parse(["--colab-tts", "start", "--gpu", "cpu"]) {} else {
            Issue.record("Expected failure for --gpu cpu")
        }
        if case .colabTTS(.failure) = VitruvianSpeakerCommandLine.parse(["--colab-tts", "start", "--model", "unknown"]) {} else {
            Issue.record("Expected failure for unknown model")
        }
        if case .colabTTS(.failure) = VitruvianSpeakerCommandLine.parse(["--colab-tts", "start", "--idle-minutes", "0"]) {} else {
            Issue.record("Expected failure for 0 idle-minutes")
        }
        if case .colabTTS(.failure) = VitruvianSpeakerCommandLine.parse(["--colab-tts"]) {} else {
            Issue.record("Expected failure for missing subcommand")
        }

        // Free-form --say text mentioning --colab-tts must still parse as --say
        #expect(
            VitruvianSpeakerCommandLine.parse(["--say", "run --colab-tts status"])
                == .say("run --colab-tts status", records: true)
        )
    }

    @Test("LoopbackHTTPStreamer enforces 127.0.0.1 / localhost only and streams PCM chunks")
    func loopbackEnforcementAndStreaming() async throws {
        #expect(LoopbackHTTPStreamer.isLoopbackURL(URL(string: "http://127.0.0.1:8765/health")))
        #expect(LoopbackHTTPStreamer.isLoopbackURL(URL(string: "http://localhost:8765/v1/audio/speech")))
        #expect(!LoopbackHTTPStreamer.isLoopbackURL(URL(string: "https://127.0.0.1:8765/health")))
        #expect(!LoopbackHTTPStreamer.isLoopbackURL(URL(string: "http://example.com:8765/v1/audio/speech")))
        #expect(!LoopbackHTTPStreamer.isLoopbackURL(URL(string: "http://192.168.1.10:8765/health")))
        #expect(!LoopbackHTTPStreamer.isLoopbackURL(URL(string: "http://user@127.0.0.1:8765/health")))
        #expect(!LoopbackHTTPStreamer.isLoopbackURL(nil))

        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [MockLoopbackURLProtocol.self]
        let streamer = LoopbackHTTPStreamer(configuration: config)

        // Non-loopback URL must be rejected before hitting network
        let remoteReq = URLRequest(url: URL(string: "http://10.0.0.5:8765/v1/audio/speech")!)
        do {
            _ = try await streamer.send(remoteReq)
            Issue.record("Expected non-loopback send to fail")
        } catch let err as AIVoiceError {
            #expect(err.localizedDescription.contains("loopback"))
        }

        do {
            for try await _ in streamer.stream(remoteReq) {}
            Issue.record("Expected non-loopback stream to fail")
        } catch let err as AIVoiceError {
            #expect(err.localizedDescription.contains("loopback"))
        }

        // Loopback streaming yields chunks in order
        let chunk1 = Data(repeating: 0x11, count: 4096)
        let chunk2 = Data(repeating: 0x22, count: 4096)
        MockLoopbackURLProtocol.setHandler { _ in
            (200, [chunk1, chunk2])
        }
        defer { MockLoopbackURLProtocol.setHandler(nil) }

        let localReq = URLRequest(url: URL(string: "http://127.0.0.1:9999/v1/audio/speech")!)
        var received = Data()
        for try await chunk in streamer.stream(localReq) {
            received.append(chunk)
        }
        #expect(received == chunk1 + chunk2)
    }

    @Test("AIVoiceRequest.remoteSpeech embeds ref_audio_base64 and ref_text for saved voices")
    func remoteSpeechPayloadConstruction() throws {
        let dir = try makeScratchFolder()
        defer { try? FileManager.default.removeItem(at: dir) }

        let store = AIVoiceStore(root: dir.appendingPathComponent("ai-voices", isDirectory: true))
        let wav = AIVoiceClip.wav(int16: [Int16](repeating: 1000, count: 24_000 * 4))
        let saved = try store.save(
            name: "Velvet",
            transcript: "Testing one two three four.",
            source: .recorded,
            wav: wav
        )

        let savedBody = try #require(
            try AIVoiceRequest.remoteSpeech(
                "Hello world",
                choice: .saved(saved),
                store: store,
                model: .qwen3TtsBf16
            )
        )
        #expect(savedBody["model"] as? String == "qwen3-tts-bf16")
        #expect(savedBody["ref_audio_base64"] as? String == wav.base64EncodedString())
        #expect(savedBody["ref_text"] as? String == "Testing one two three four.")
        #expect(savedBody["voice"] == nil)
        #expect(savedBody["ref_audio"] == nil)
        #expect(savedBody["response_format"] as? String == "pcm")
        #expect(savedBody["stream"] as? Bool == true)

        let stockBody = try #require(
            try AIVoiceRequest.remoteSpeech(
                "Hello stock",
                choice: .stock(.aiden),
                store: store,
                model: .omniVoice
            )
        )
        #expect(stockBody["model"] as? String == "omnivoice")
        #expect(stockBody["voice"] as? String == "Aiden")
        #expect(stockBody["ref_audio_base64"] == nil)
    }

    @Test("Remote CUDA server script exposes /health and /v1/audio/speech on 127.0.0.1")
    func generatedServerScriptContract() {
        let source = ColabTTSServerScript.serverPythonSource(model: .qwen3TtsBf16, port: 8765, idleMinutes: 45)
        #expect(source.contains("@app.get(\"/health\")"))
        #expect(source.contains("@app.post(\"/v1/audio/speech\")"))
        #expect(source.contains("ref_audio_base64"))
        #expect(source.contains("torch.bfloat16"))
        #expect(source.contains("\"device\": \"cuda\""))
        #expect(source.contains("TARGET_SAMPLE_RATE = 24000"))
        #expect(source.contains("host=\"127.0.0.1\""))
    }

    @Test("ColabTTSSessionManager start/status/stop lifecycle persists 0600 metadata and clears stale files")
    func sessionManagerLifecycleAndPermissions() async throws {
        let dir = try makeScratchFolder()
        defer { try? FileManager.default.removeItem(at: dir) }

        let colabBin = try makeFakeColabExecutable(in: dir)
        let runner = MockColabRunner()
        let cli = ColabCLI(runner: runner, executablePath: colabBin)
        let sessionFile = dir.appendingPathComponent("colab-tts-session.json")

        let lock = NSLock()
        let alive = true
        let healthOK = true
        let currentNow = Date(timeIntervalSince1970: 1_700_000_000)
        nonisolated(unsafe) var signalled: [(Int32, Int32)] = []

        let manager = ColabTTSSessionManager(
            sessionFileURL: sessionFile,
            cli: cli,
            healthCheck: { _ in
                guard healthOK else { return nil }
                return ColabTTSHealthResponse(status: "ok", model: "qwen3-tts-bf16", device: "cuda", sampleRate: 24000)
            },
            isProcessAlive: { pid in
                alive && pid == 42424
            },
            signalProcess: { pid, sig in
                lock.withLock { signalled.append((pid, sig)) }
                return 0
            },
            portAllocator: { 54321 },
            now: { currentNow }
        )

        let started = try await manager.start(accelerator: .l4, model: .qwen3TtsBf16, idleMinutes: 60, healthTimeout: 5)
        #expect(started.localPort == 54321)
        #expect(started.model == .qwen3TtsBf16)
        #expect(started.accelerator == .l4)
        #expect(started.sshPID == 42424)
        #expect(started.expiresAt == Date(timeIntervalSince1970: 1_700_000_000 + 3600))

        // Verify 0600 owner-only permissions
        let attrs = try FileManager.default.attributesOfItem(atPath: sessionFile.path)
        let posixMode = (attrs[.posixPermissions] as? NSNumber)?.intValue ?? 0
        #expect(posixMode & 0o777 == 0o600)

        // Status active while live + non-expired + healthy
        let activeStatus = await manager.status()
        if case .active(let info, let health) = activeStatus {
            #expect(info.sessionName == started.sessionName)
            #expect(health.sampleRate == 24000)
        } else {
            Issue.record("Expected active status")
        }

        // Stop signals PID, calls colab stop, and removes file
        let stopped = try await manager.stop()
        #expect(stopped?.sessionName == started.sessionName)
        #expect(!FileManager.default.fileExists(atPath: sessionFile.path))
        #expect(lock.withLock { signalled.contains { $0.0 == 42424 && $0.1 == SIGTERM } })
        #expect(runner.commands.contains { $0.contains("stop") && $0.contains(started.sessionName) })

        // Stale session (expired) is cleared on status()
        let expiredInfo = ColabTTSSessionInfo(
            sessionName: "vitruvian-tts-expired",
            accelerator: .t4,
            model: .f5Tts,
            localPort: 54322,
            remotePort: 8765,
            sshPID: 42424,
            createdAt: currentNow.addingTimeInterval(-7200),
            expiresAt: currentNow.addingTimeInterval(-60),
            healthURLString: "http://127.0.0.1:54322/health"
        )
        try ColabTTSSessionManager.saveSessionInfo(expiredInfo, to: sessionFile)
        let staleStatus = await manager.status()
        if case .inactive(let reason) = staleStatus {
            #expect(reason?.contains("expired") == true)
        } else {
            Issue.record("Expected inactive status for expired session")
        }
        #expect(!FileManager.default.fileExists(atPath: sessionFile.path))
    }

    @Test("Active Colab session unlocks AI voice on Intel Macs and falls back transparently on pre-audio failure")
    func intelMacUnlockAndFallback() async throws {
        let dir = try makeScratchFolder()
        defer { try? FileManager.default.removeItem(at: dir) }

        #expect(AIVoicePlatform.supports(arm64: false, colabSessionActive: false) == false)
        #expect(AIVoicePlatform.supports(arm64: false, colabSessionActive: true) == true)

        let store = AIVoiceStore(root: dir.appendingPathComponent("ai-voices", isDirectory: true))
        let savedWav = AIVoiceClip.wav(int16: [Int16](repeating: 800, count: 24_000 * 4))
        let saved = try store.save(name: "Studio", transcript: "Studio test voice sample.", source: .recorded, wav: savedWav)

        let sessionFile = dir.appendingPathComponent("colab-tts-session.json")
        let activeInfo = ColabTTSSessionInfo(
            sessionName: "vitruvian-tts-intel",
            accelerator: .l4,
            model: .qwen3TtsBf16,
            localPort: 55111,
            remotePort: 8765,
            sshPID: 77777,
            createdAt: Date(),
            expiresAt: Date().addingTimeInterval(3600),
            healthURLString: "http://127.0.0.1:55111/health"
        )
        try ColabTTSSessionManager.saveSessionInfo(activeInfo, to: sessionFile)

        // 1) Intel Mac (supported: false) WITH active Colab session speaks via remoteStreamer
        let intelRuntime = AIVoiceRuntime(
            layout: AIVoiceLayout(root: dir.appendingPathComponent("runtime-intel", isDirectory: true)),
            supported: false
        )
        let pcmChunk = Data(repeating: 0x01, count: 16_000)
        let colabStream = RecordingStream(chunks: [pcmChunk])
        let player = TestPCMPlayer()
        let clips = SpokenClipStore(root: dir.appendingPathComponent("spoken-clips", isDirectory: true))

        let intelSpeaker = AIVoiceSpeaker(
            runtime: intelRuntime,
            store: store,
            streamer: RecordingStream(error: AIVoiceError.unsupported),
            remoteStreamer: colabStream,
            activeColabSession: {
                ColabTTSSessionManager.loadActiveSession(
                    at: sessionFile,
                    isProcessAlive: { $0 == 77777 }
                )
            },
            makePlayer: { player },
            clips: clips
        )

        final class FlagBox: @unchecked Sendable {
            private let lock = NSLock()
            private var _value = false
            var value: Bool { lock.withLock { _value } }
            func set() { lock.withLock { _value = true } }
        }
        let startedCalled = FlagBox()
        try await SpokenClipContext.$keep.withValue(true) {
            try await intelSpeaker.speak("Testing Intel Colab TTS.", voiceID: saved.id) { _ in
                startedCalled.set()
            }
        }
        #expect(startedCalled.value)
        #expect(player.finished)
        #expect(player.enqueued == [pcmChunk])
        #expect(colabStream.requests.count == 1)

        let reqURL = try #require(colabStream.requests.first?.url)
        #expect(reqURL.absoluteString == "http://127.0.0.1:55111/v1/audio/speech")
        let reqBodyData = try #require(colabStream.requests.first?.httpBody)
        let reqJSON = try #require(JSONSerialization.jsonObject(with: reqBodyData) as? [String: Any])
        #expect(reqJSON["ref_audio_base64"] as? String == savedWav.base64EncodedString())
        #expect(reqJSON["ref_text"] as? String == "Studio test voice sample.")

        // 2) Intel Mac with failing Colab TTS before first audio throws so Announcer falls back to Apple voice
        let failingColabStream = RecordingStream(error: AIVoiceError.server("connection refused"))
        let intelFailingSpeaker = AIVoiceSpeaker(
            runtime: intelRuntime,
            store: store,
            remoteStreamer: failingColabStream,
            activeColabSession: { activeInfo },
            makePlayer: { TestPCMPlayer() }
        )
        do {
            try await intelFailingSpeaker.speak("Should fall back", voiceID: "aiden") { _ in }
            Issue.record("Expected error when Colab fails on Intel Mac")
        } catch {
            #expect(error.localizedDescription.contains("connection refused"))
        }

        // 3) Apple Silicon Mac (supported: true) falls back transparently to local MLX runtime when Colab fails before first audio
        let localLayout = AIVoiceLayout(root: dir.appendingPathComponent("runtime-arm64", isDirectory: true))
        try FileManager.default.createDirectory(at: localLayout.socketFolder, withIntermediateDirectories: true)
        let supervisorLock = try LiveLock.hold(at: localLayout.supervisorLock)
        defer { supervisorLock.release() }
        let localInfo = AIVoiceServerRecord(supervisorPID: getpid(), pythonPID: getpid(), started: Date())
        let serverEncoder = JSONEncoder()
        serverEncoder.dateEncodingStrategy = .iso8601
        let serverData = try serverEncoder.encode(localInfo)
        try serverData.write(to: localLayout.serverFile)

        struct ReadyHTTP: AIVoiceHTTP {
            func send(_ request: URLRequest) async throws -> (Data, Int) {
                let json = #"{"data":[{"id":"\#(AIVoiceModel.stock.id)"}]}"#
                return (Data(json.utf8), 200)
            }
        }
        let arm64Runtime = AIVoiceRuntime(
            layout: localLayout,
            supported: true,
            http: ReadyHTTP()
        )
        let localChunk = Data(repeating: 0x02, count: 12_000)
        let localStream = RecordingStream(chunks: [localChunk])
        let fallbackPlayer = TestPCMPlayer()
        let arm64Speaker = AIVoiceSpeaker(
            runtime: arm64Runtime,
            store: store,
            streamer: localStream,
            remoteStreamer: RecordingStream(error: AIVoiceError.server("tunnel dropped")),
            activeColabSession: { activeInfo },
            makePlayer: { fallbackPlayer }
        )
        try await arm64Speaker.speak("Fallback to local MLX", voiceID: "aiden") { _ in }
        #expect(fallbackPlayer.finished)
        #expect(fallbackPlayer.enqueued == [localChunk])
        #expect(localStream.requests.count == 1)
    }
}
