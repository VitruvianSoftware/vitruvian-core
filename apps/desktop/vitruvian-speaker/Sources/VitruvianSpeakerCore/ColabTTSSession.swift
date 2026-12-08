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

/// Supported TTS model families for opt-in Colab GPU work sessions and offline Voice Lab evaluation.
public enum ColabTTSModel: String, CaseIterable, Codable, Equatable, Hashable, Sendable {
    case qwen3TtsBf16 = "qwen3-tts-bf16"
    case omniVoice = "omnivoice"
    case f5Tts = "f5-tts"

    public init?(cliString: String) {
        let normalized = cliString.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        self.init(rawValue: normalized)
    }

    public var id: String { rawValue }

    public var displayName: String {
        switch self {
        case .qwen3TtsBf16:
            return "Qwen3-TTS 1.7B (BF16)"
        case .omniVoice:
            return "OmniVoice"
        case .f5Tts:
            return "F5-TTS"
        }
    }

    /// Hugging Face model repository identifiers used on CUDA.
    public var huggingFaceRepos: [String] {
        switch self {
        case .qwen3TtsBf16:
            return [
                "Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice",
                "Qwen/Qwen3-TTS-12Hz-1.7B-Base",
                "Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign",
            ]
        case .omniVoice:
            return ["k2-fsa/OmniVoice"]
        case .f5Tts:
            return ["SWivid/F5-TTS"]
        }
    }

    public var supportsVoiceDesign: Bool {
        self == .qwen3TtsBf16
    }

    public var supportsVoiceClone: Bool {
        true
    }

    public var pipPackages: [String] {
        let common = ["fastapi", "uvicorn", "soundfile", "numpy", "scipy"]
        switch self {
        case .qwen3TtsBf16:
            return common + ["qwen-tts", "transformers", "accelerate"]
        case .omniVoice:
            return common + ["omnivoice"]
        case .f5Tts:
            return common + ["f5-tts"]
        }
    }
}

/// Persisted metadata for an opt-in Colab TTS work session (`<data>/colab-tts-session.json`, mode 0600).
public struct ColabTTSSessionInfo: Codable, Equatable, Sendable {
    public let sessionName: String
    public let accelerator: ColabAccelerator
    public let model: ColabTTSModel
    public let localPort: UInt16
    public let remotePort: UInt16
    public let sshPID: Int32?
    public let createdAt: Date
    public let expiresAt: Date
    public let healthURLString: String

    public init(
        sessionName: String,
        accelerator: ColabAccelerator,
        model: ColabTTSModel,
        localPort: UInt16,
        remotePort: UInt16,
        sshPID: Int32?,
        createdAt: Date = Date(),
        expiresAt: Date,
        healthURLString: String
    ) {
        self.sessionName = sessionName
        self.accelerator = accelerator
        self.model = model
        self.localPort = localPort
        self.remotePort = remotePort
        self.sshPID = sshPID
        self.createdAt = createdAt
        self.expiresAt = expiresAt
        self.healthURLString = healthURLString
    }

    public func isExpired(at now: Date = Date()) -> Bool {
        now >= expiresAt
    }

    public var baseURL: URL? {
        URL(string: "http://127.0.0.1:\(localPort)")
    }

    public var speechURL: URL? {
        baseURL?.appendingPathComponent("v1/audio/speech")
    }
}

/// Response returned by `GET /health` on the remote Colab TTS server.
public struct ColabTTSHealthResponse: Codable, Equatable, Sendable {
    public let status: String
    public let model: String
    public let device: String
    public let sampleRate: Int

    enum CodingKeys: String, CodingKey {
        case status, model, device
        case sampleRate = "sample_rate"
    }

    public init(status: String, model: String, device: String, sampleRate: Int) {
        self.status = status
        self.model = model
        self.device = device
        self.sampleRate = sampleRate
    }
}

/// Status of an opt-in Colab TTS work session.
public enum ColabTTSSessionStatus: Equatable, Sendable {
    case active(ColabTTSSessionInfo, health: ColabTTSHealthResponse)
    case inactive(staleReason: String? = nil)
}

/// Generates the self-contained remote Python FastAPI/uvicorn CUDA TTS server script.
public enum ColabTTSServerScript {
    public static let defaultRemotePort: UInt16 = 8765

    /// Remote Python FastAPI/uvicorn CUDA server source.
    /// Exposes:
    /// - `GET /health` -> `{"status":"ok","model":"...","device":"cuda","sample_rate":24000}`
    /// - `POST /v1/audio/speech` -> 24 kHz mono 16-bit signed LE PCM chunks or WAV
    public static func serverPythonSource(
        model: ColabTTSModel,
        port: UInt16 = defaultRemotePort,
        idleMinutes: Int = 60
    ) -> String {
        """
        import base64
        import io
        import os
        import struct
        import tempfile
        import threading
        import time
        from contextlib import asynccontextmanager

        import numpy as np
        import soundfile as sf
        import torch
        import uvicorn
        from fastapi import FastAPI, HTTPException
        from fastapi.responses import Response, StreamingResponse
        from pydantic import BaseModel

        SELECTED_MODEL = os.environ.get("COLAB_TTS_MODEL", "\(model.rawValue)")
        PORT = int(os.environ.get("COLAB_TTS_PORT", "\(port)"))
        IDLE_SECONDS = max(60, int(os.environ.get("COLAB_TTS_IDLE_MINUTES", "\(idleMinutes)")) * 60)
        TARGET_SAMPLE_RATE = 24000

        state = {
            "last_activity": time.monotonic(),
            "ready": False,
            "models": {},
        }
        state_lock = threading.Lock()


        def resample_to_24k_mono(samples: np.ndarray, sample_rate: int) -> np.ndarray:
            arr = np.asarray(samples, dtype=np.float32)
            if arr.ndim > 1:
                arr = np.mean(arr, axis=-1 if arr.shape[-1] <= 8 else 0)
            arr = np.reshape(arr, (-1,))
            if sample_rate != TARGET_SAMPLE_RATE and len(arr) > 0:
                from scipy.signal import resample_poly
                import math
                g = math.gcd(int(sample_rate), TARGET_SAMPLE_RATE)
                up = TARGET_SAMPLE_RATE // g
                down = int(sample_rate) // g
                arr = resample_poly(arr, up, down).astype(np.float32)
            return np.clip(arr, -1.0, 1.0)


        def to_pcm16_bytes(samples: np.ndarray) -> bytes:
            pcm = (np.clip(samples, -1.0, 1.0) * 32767.0).astype("<i2")
            return pcm.tobytes()


        def to_wav_bytes(samples: np.ndarray) -> bytes:
            buf = io.BytesIO()
            sf.write(buf, samples, TARGET_SAMPLE_RATE, subtype="PCM_16", format="WAV")
            return buf.getvalue()


        def load_qwen3_variant(variant: str):
            with state_lock:
                if variant in state["models"]:
                    return state["models"][variant]
            from qwen_tts import Qwen3TTSModel
            repo_map = {
                "custom": "Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice",
                "base": "Qwen/Qwen3-TTS-12Hz-1.7B-Base",
                "design": "Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign",
            }
            repo = repo_map[variant]
            loaded = Qwen3TTSModel.from_pretrained(
                repo,
                device_map="cuda:0",
                dtype=torch.bfloat16,
            )
            with state_lock:
                state["models"][variant] = loaded
            return loaded


        def load_omnivoice():
            with state_lock:
                if "omnivoice" in state["models"]:
                    return state["models"]["omnivoice"]
            from omnivoice import OmniVoice
            loaded = OmniVoice.from_pretrained(
                "k2-fsa/OmniVoice",
                device_map="cuda:0",
                dtype=torch.bfloat16,
            )
            with state_lock:
                state["models"]["omnivoice"] = loaded
            return loaded


        def load_f5tts():
            with state_lock:
                if "f5tts" in state["models"]:
                    return state["models"]["f5tts"]
            from f5_tts.api import F5TTS
            loaded = F5TTS(device="cuda")
            with state_lock:
                state["models"]["f5tts"] = loaded
            return loaded


        def idle_watchdog():
            while True:
                time.sleep(15)
                if time.monotonic() - state["last_activity"] >= IDLE_SECONDS:
                    os._exit(0)


        @asynccontextmanager
        async def lifespan(_app: FastAPI):
            if not torch.cuda.is_available():
                raise RuntimeError("CUDA GPU is required for Colab TTS server")
            if SELECTED_MODEL == "qwen3-tts-bf16":
                load_qwen3_variant("custom")
            elif SELECTED_MODEL == "omnivoice":
                load_omnivoice()
            elif SELECTED_MODEL == "f5-tts":
                load_f5tts()
            state["ready"] = True
            threading.Thread(target=idle_watchdog, daemon=True).start()
            yield


        app = FastAPI(lifespan=lifespan)


        class SpeechRequest(BaseModel):
            model: str | None = None
            input: str
            voice: str | None = None
            ref_audio: str | None = None
            ref_audio_base64: str | None = None
            ref_text: str | None = None
            instruct: str | None = None
            lang_code: str | None = "english"
            response_format: str = "pcm"
            stream: bool = True
            max_tokens: int | None = None
            streaming_interval: float | None = None


        @app.get("/health")
        def health():
            if not state["ready"]:
                raise HTTPException(status_code=503, detail="Model loading")
            return {
                "status": "ok",
                "model": SELECTED_MODEL,
                "device": "cuda",
                "sample_rate": TARGET_SAMPLE_RATE,
            }


        def synthesize_samples(req: SpeechRequest, ref_wav_path: str | None) -> np.ndarray:
            requested_model = (req.model or SELECTED_MODEL).lower()
            lang = (req.lang_code or "english").capitalize()
            if requested_model in ("qwen3-tts-bf16", "mlx-community/qwen3-tts-12hz-1.7b-customvoice-4bit", "mlx-community/qwen3-tts-12hz-1.7b-base-4bit", "mlx-community/qwen3-tts-12hz-1.7b-voicedesign-4bit") or SELECTED_MODEL == "qwen3-tts-bf16":
                if req.instruct and "voicedesign" in requested_model or (req.instruct and not req.voice and not ref_wav_path):
                    m = load_qwen3_variant("design")
                    wavs, sr = m.generate_voice_design(text=req.input, language=lang, instruct=req.instruct)
                    return resample_to_24k_mono(wavs[0], sr)
                if ref_wav_path:
                    m = load_qwen3_variant("base")
                    wavs, sr = m.generate_voice_clone(
                        text=req.input,
                        language=lang,
                        ref_audio=ref_wav_path,
                        ref_text=req.ref_text or "",
                    )
                    return resample_to_24k_mono(wavs[0], sr)
                m = load_qwen3_variant("custom")
                speaker = req.voice or "Aiden"
                wavs, sr = m.generate_custom_voice(text=req.input, language=lang, speaker=speaker)
                return resample_to_24k_mono(wavs[0], sr)

            if requested_model == "omnivoice" or SELECTED_MODEL == "omnivoice":
                m = load_omnivoice()
                kwargs = {"text": req.input}
                if ref_wav_path:
                    kwargs["ref_audio"] = ref_wav_path
                if req.ref_text:
                    kwargs["ref_text"] = req.ref_text
                if req.instruct:
                    kwargs["instruct"] = req.instruct
                audio, sr = m.generate(**kwargs)
                return resample_to_24k_mono(audio, sr)

            if requested_model == "f5-tts" or SELECTED_MODEL == "f5-tts":
                m = load_f5tts()
                wav, sr, _ = m.infer(
                    ref_file=ref_wav_path or "",
                    ref_text=req.ref_text or "",
                    gen_text=req.input,
                )
                return resample_to_24k_mono(wav, sr)

            raise HTTPException(status_code=400, detail=f"Unsupported model: {requested_model}")


        @app.post("/v1/audio/speech")
        def speech(req: SpeechRequest):
            state["last_activity"] = time.monotonic()
            temp_path = None
            try:
                ref_path = req.ref_audio
                if req.ref_audio_base64:
                    raw = base64.b64decode(req.ref_audio_base64)
                    fd, temp_path = tempfile.mkstemp(suffix=".wav")
                    os.close(fd)
                    with open(temp_path, "wb") as f:
                        f.write(raw)
                    ref_path = temp_path

                samples = synthesize_samples(req, ref_path)
                fmt = (req.response_format or "pcm").lower()
                if fmt == "wav":
                    return Response(content=to_wav_bytes(samples), media_type="audio/wav")

                pcm_bytes = to_pcm16_bytes(samples)
                if not req.stream:
                    return Response(content=pcm_bytes, media_type="audio/pcm")

                chunk_bytes = 8192

                def iter_chunks():
                    for offset in range(0, len(pcm_bytes), chunk_bytes):
                        yield pcm_bytes[offset : offset + chunk_bytes]

                return StreamingResponse(iter_chunks(), media_type="audio/pcm")
            finally:
                if temp_path and os.path.exists(temp_path):
                    try:
                        os.unlink(temp_path)
                    except OSError:
                        pass


        if __name__ == "__main__":
            uvicorn.run(app, host="127.0.0.1", port=PORT, workers=1, log_level="info")
        """
    }

    /// Bootstrap inline Python passed to `colab exec` to write and launch the detached server on 127.0.0.1.
    public static func bootstrapScript(
        model: ColabTTSModel,
        port: UInt16 = defaultRemotePort,
        idleMinutes: Int = 60
    ) -> String {
        let serverCode = serverPythonSource(model: model, port: port, idleMinutes: idleMinutes)
        let encoded = Data(serverCode.utf8).base64EncodedString()
        return """
        import base64
        import os
        import subprocess
        import sys
        import time

        script_path = "/tmp/vitruvian_colab_tts_server.py"
        log_path = "/tmp/vitruvian_colab_tts_server.log"
        with open(script_path, "wb") as f:
            f.write(base64.b64decode("\(encoded)"))

        env = os.environ.copy()
        env["COLAB_TTS_MODEL"] = "\(model.rawValue)"
        env["COLAB_TTS_PORT"] = "\(port)"
        env["COLAB_TTS_IDLE_MINUTES"] = "\(idleMinutes)"

        log_file = open(log_path, "ab")
        proc = subprocess.Popen(
            [sys.executable, script_path],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=log_file,
            stderr=log_file,
            start_new_session=True,
        )
        time.sleep(0.5)
        if proc.poll() is not None:
            raise RuntimeError(f"Colab TTS server exited prematurely with code {proc.returncode}")
        print(f"started_pid={proc.pid}")
        """
    }
}

/// Manages opt-in Colab TTS work sessions (`--colab-tts start|status|stop`) and `0600` session metadata.
public struct ColabTTSSessionManager: Sendable {
    public typealias HealthCheckHandler = @Sendable (URL) async -> ColabTTSHealthResponse?
    public typealias ProcessAliveHandler = @Sendable (Int32) -> Bool
    public typealias SignalProcessHandler = @Sendable (Int32, Int32) -> Int32
    public typealias PortAllocator = @Sendable () throws -> UInt16

    public let sessionFileURL: URL
    public let cli: ColabCLI
    public let healthCheck: HealthCheckHandler
    public let isProcessAlive: ProcessAliveHandler
    public let signalProcess: SignalProcessHandler
    public let portAllocator: PortAllocator
    public let now: @Sendable () -> Date

    public init(
        sessionFileURL: URL,
        cli: ColabCLI = ColabCLI(),
        healthCheck: HealthCheckHandler? = nil,
        isProcessAlive: @escaping ProcessAliveHandler = ColabTTSSessionManager.defaultIsProcessAlive,
        signalProcess: @escaping SignalProcessHandler = { pid, sig in Darwin.kill(pid, sig) },
        portAllocator: @escaping PortAllocator = ColabTTSSessionManager.allocateEphemeralLoopbackPort,
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.sessionFileURL = sessionFileURL
        self.cli = cli
        self.healthCheck = healthCheck ?? Self.defaultHTTPHealthCheck
        self.isProcessAlive = isProcessAlive
        self.signalProcess = signalProcess
        self.portAllocator = portAllocator
        self.now = now
    }

    public init(profile: VitruvianSpeakerProfile, cli: ColabCLI = ColabCLI()) {
        self.init(sessionFileURL: profile.colabTTSSessionURL, cli: cli)
    }

    /// Synchronous check used by `AIVoiceSpeaker` and `AIVoicePlatform`:
    /// returns the session only if `colab-tts-session.json` exists, is non-expired, and has a live SSH PID.
    /// Clears stale files automatically.
    public static func loadActiveSession(
        at sessionFileURL: URL,
        isProcessAlive: ProcessAliveHandler = defaultIsProcessAlive,
        now: Date = Date()
    ) -> ColabTTSSessionInfo? {
        guard let info = try? loadSessionInfo(from: sessionFileURL) else {
            return nil
        }
        guard !info.isExpired(at: now) else {
            removeSessionInfo(at: sessionFileURL)
            return nil
        }
        guard let pid = info.sshPID, pid > 0, isProcessAlive(pid) else {
            removeSessionInfo(at: sessionFileURL)
            return nil
        }
        return info
    }

    public static func hasActiveSession(
        profile: VitruvianSpeakerProfile,
        isProcessAlive: ProcessAliveHandler = defaultIsProcessAlive,
        now: Date = Date()
    ) -> Bool {
        loadActiveSession(at: profile.colabTTSSessionURL, isProcessAlive: isProcessAlive, now: now) != nil
    }

    /// Starts an opt-in Colab GPU TTS work session and persists `0600` metadata.
    @discardableResult
    public func start(
        accelerator: ColabAccelerator = .l4,
        model: ColabTTSModel = .qwen3TtsBf16,
        idleMinutes: Int = 60,
        healthTimeout: TimeInterval = 300
    ) async throws -> ColabTTSSessionInfo {
        guard accelerator.isGPU else {
            throw ColabError.sessionCreationFailed(detail: "Colab TTS requires a GPU accelerator (L4, A100, H100, T4, or G4).")
        }
        guard idleMinutes > 0 else {
            throw ColabError.sessionCreationFailed(detail: "--idle-minutes must be greater than zero.")
        }

        // Clean up any prior session cleanly before starting a new one.
        _ = try? await stop()

        let localPort = try portAllocator()
        let remotePort = ColabTTSServerScript.defaultRemotePort
        let checkHealth = self.healthCheck
        let tunnel = ColabSSHTunnel(cli: cli, healthCheck: { url in
            await checkHealth(url) != nil
        })

        let tunnelConfig = ColabSSHTunnelConfig(
            sessionNamePrefix: "vitruvian-tts",
            accelerator: accelerator,
            highMem: accelerator.supportsHighMemory,
            localPort: localPort,
            remotePort: remotePort,
            healthPath: "/health",
            healthTimeout: healthTimeout,
            healthPollInterval: 1.0,
            pipPackages: model.pipPackages,
            bootstrapInlinePython: ColabTTSServerScript.bootstrapScript(
                model: model,
                port: remotePort,
                idleMinutes: idleMinutes
            ),
            sessionFileURL: nil
        )

        let tunnelSession = try await tunnel.start(tunnelConfig)
        let startedAt = now()
        let info = ColabTTSSessionInfo(
            sessionName: tunnelSession.info.sessionName,
            accelerator: accelerator,
            model: model,
            localPort: localPort,
            remotePort: remotePort,
            sshPID: tunnelSession.info.sshPID,
            createdAt: startedAt,
            expiresAt: startedAt.addingTimeInterval(TimeInterval(idleMinutes * 60)),
            healthURLString: tunnelSession.info.healthURLString
        )
        do {
            try Self.saveSessionInfo(info, to: sessionFileURL)
        } catch {
            await tunnelSession.stop()
            throw error
        }
        return info
    }

    /// Validates live PID, expiry, and loopback `/health`. Clears stale session files.
    public func status() async -> ColabTTSSessionStatus {
        guard let info = try? Self.loadSessionInfo(from: sessionFileURL) else {
            return .inactive(staleReason: nil)
        }

        let currentTime = now()
        if info.isExpired(at: currentTime) {
            await cleanupStaleSession(info, stopRemoteVM: true)
            return .inactive(staleReason: "Previous Colab TTS session '\(info.sessionName)' expired and was cleared.")
        }

        guard let pid = info.sshPID, pid > 0, isProcessAlive(pid) else {
            await cleanupStaleSession(info, stopRemoteVM: false)
            return .inactive(staleReason: "Previous Colab TTS tunnel (session '\(info.sessionName)') is no longer running; cleared stale session.")
        }

        guard let healthURL = URL(string: info.healthURLString),
              LoopbackHTTPStreamer.isLoopbackURL(healthURL),
              let health = await healthCheck(healthURL),
              health.status.lowercased() == "ok" else {
            await cleanupStaleSession(info, stopRemoteVM: false)
            return .inactive(staleReason: "Colab TTS server at \(info.healthURLString) did not answer /health; cleared stale session.")
        }

        return .active(info, health: health)
    }

    /// Stops the SSH tunnel, calls `colab stop -s <name>`, and removes `<data>/colab-tts-session.json`.
    @discardableResult
    public func stop() async throws -> ColabTTSSessionInfo? {
        guard let info = try Self.loadSessionInfo(from: sessionFileURL) else {
            return nil
        }

        defer { Self.removeSessionInfo(at: sessionFileURL) }

        if let pid = info.sshPID, pid > 0, isProcessAlive(pid) {
            _ = signalProcess(pid, SIGTERM)
        }
        try await cli.stop(session: info.sessionName)
        return info
    }

    private func cleanupStaleSession(_ info: ColabTTSSessionInfo, stopRemoteVM: Bool) async {
        if let pid = info.sshPID, pid > 0, isProcessAlive(pid) {
            _ = signalProcess(pid, SIGTERM)
        }
        if stopRemoteVM {
            try? await cli.stop(session: info.sessionName)
        }
        Self.removeSessionInfo(at: sessionFileURL)
    }

    // MARK: - Persistence & System Helpers

    public static func saveSessionInfo(_ info: ColabTTSSessionInfo, to fileURL: URL) throws {
        let dirURL = fileURL.deletingLastPathComponent()
        try FileManager.default.createDirectory(
            at: dirURL,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        let data = try encoder.encode(info)

        let tempURL = dirURL.appendingPathComponent(".\(fileURL.lastPathComponent).tmp-\(UUID().uuidString)")
        let fd = Darwin.open(tempURL.path, O_WRONLY | O_CREAT | O_EXCL, 0o600)
        guard fd >= 0 else {
            throw ColabError.tunnelFailed(detail: "Unable to create session file at \(fileURL.path).")
        }
        var closed = false
        defer { if !closed { Darwin.close(fd) } }
        do {
            try data.withUnsafeBytes { raw in
                guard let base = raw.baseAddress, !raw.isEmpty else { return }
                var written = 0
                while written < raw.count {
                    let n = Darwin.write(fd, base + written, raw.count - written)
                    if n <= 0 {
                        if n < 0 && errno == EINTR { continue }
                        throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
                    }
                    written += n
                }
            }
            Darwin.close(fd)
            closed = true
            guard Darwin.rename(tempURL.path, fileURL.path) == 0 else {
                throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            }
        } catch {
            try? FileManager.default.removeItem(at: tempURL)
            throw error
        }
    }

    public static func loadSessionInfo(from fileURL: URL) throws -> ColabTTSSessionInfo? {
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return nil
        }
        let data = try Data(contentsOf: fileURL)
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode(ColabTTSSessionInfo.self, from: data)
    }

    public static func removeSessionInfo(at fileURL: URL) {
        try? FileManager.default.removeItem(at: fileURL)
    }

    public static let defaultIsProcessAlive: ProcessAliveHandler = { pid in
        guard pid > 0 else { return false }
        if Darwin.kill(pid, 0) == 0 {
            return true
        }
        return errno == EPERM
    }

    public static let allocateEphemeralLoopbackPort: PortAllocator = {
        let fd = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else {
            throw ColabError.tunnelFailed(detail: "Could not create socket for ephemeral loopback port.")
        }
        defer { Darwin.close(fd) }

        var addr = sockaddr_in()
        addr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        addr.sin_family = sa_family_t(AF_INET)
        addr.sin_port = 0
        addr.sin_addr = in_addr(s_addr: inet_addr("127.0.0.1"))

        let bindResult = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard bindResult == 0 else {
            throw ColabError.tunnelFailed(detail: "Could not bind ephemeral loopback port: \(String(cString: strerror(errno)))")
        }

        var boundAddr = sockaddr_in()
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        let nameResult = withUnsafeMutablePointer(to: &boundAddr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.getsockname(fd, $0, &len)
            }
        }
        guard nameResult == 0 else {
            throw ColabError.tunnelFailed(detail: "Could not read ephemeral loopback port.")
        }
        let port = UInt16(bigEndian: boundAddr.sin_port)
        guard port > 0 else {
            throw ColabError.tunnelFailed(detail: "Allocated port was 0.")
        }
        return port
    }

    public static let defaultHTTPHealthCheck: HealthCheckHandler = { url in
        guard LoopbackHTTPStreamer.isLoopbackURL(url) else { return nil }
        var request = URLRequest(url: url, timeoutInterval: 2.0)
        request.httpMethod = "GET"
        do {
            let (data, status) = try await LoopbackHTTPStreamer().send(request)
            guard (200..<300).contains(status) else { return nil }
            return try? JSONDecoder().decode(ColabTTSHealthResponse.self, from: data)
        } catch {
            return nil
        }
    }
}

// MARK: - CLI Parsing and Execution (--colab-tts)

public enum ColabTTSCommand: Equatable, Sendable {
    case start(accelerator: ColabAccelerator, model: ColabTTSModel, idleMinutes: Int)
    case status(json: Bool)
    case stop

    public static let flag = "--colab-tts"

    public static let usageLines = """
      --colab-tts start [--gpu L4|A100|H100|T4] [--model qwen3-tts-bf16|omnivoice|f5-tts] [--idle-minutes 60]
                           start an opt-in Colab GPU TTS work session over loopback SSH
      --colab-tts status [--json]
                           check the active Colab TTS session and /health endpoint
      --colab-tts stop     stop the Colab TTS SSH tunnel and terminate the Colab VM
    """

    public var timeLimit: TimeInterval {
        switch self {
        case .start: return 600
        case .status: return 15
        case .stop: return 90
        }
    }

    public static func parse(_ arguments: [String]) -> Result<ColabTTSCommand, UsageError>? {
        guard arguments.first == flag else { return nil }
        let rest = Array(arguments.dropFirst())
        guard let subcommand = rest.first else {
            return .failure(UsageError("\(flag) requires a subcommand: start, status, or stop"))
        }
        let options = Array(rest.dropFirst())

        switch subcommand {
        case "start":
            var gpu: ColabAccelerator = .l4
            var model: ColabTTSModel = .qwen3TtsBf16
            var idleMinutes = 60
            var sawGPU = false
            var sawModel = false
            var sawIdle = false
            var i = 0
            while i < options.count {
                switch options[i] {
                case "--gpu" where !sawGPU:
                    guard i + 1 < options.count,
                          let parsed = ColabAccelerator(cliString: options[i + 1]),
                          parsed.isGPU else {
                        return .failure(UsageError("--gpu requires L4, A100, H100, T4, or G4"))
                    }
                    gpu = parsed
                    sawGPU = true
                    i += 1
                case "--model" where !sawModel:
                    guard i + 1 < options.count,
                          let parsed = ColabTTSModel(cliString: options[i + 1]) else {
                        let valid = ColabTTSModel.allCases.map(\.rawValue).joined(separator: ", ")
                        return .failure(UsageError("--model requires one of \(valid)"))
                    }
                    model = parsed
                    sawModel = true
                    i += 1
                case "--idle-minutes" where !sawIdle:
                    guard i + 1 < options.count,
                          let minutes = Int(options[i + 1]),
                          minutes > 0 else {
                        return .failure(UsageError("--idle-minutes requires a positive whole number"))
                    }
                    idleMinutes = minutes
                    sawIdle = true
                    i += 1
                default:
                    return .failure(UsageError("unexpected argument \"\(options[i])\" for \(flag) start"))
                }
                i += 1
            }
            return .success(.start(accelerator: gpu, model: model, idleMinutes: idleMinutes))

        case "status":
            var json = false
            for arg in options {
                guard arg == "--json", !json else {
                    return .failure(UsageError("unexpected argument \"\(arg)\" for \(flag) status"))
                }
                json = true
            }
            return .success(.status(json: json))

        case "stop":
            guard options.isEmpty else {
                return .failure(UsageError("unexpected argument \"\(options[0])\" for \(flag) stop"))
            }
            return .success(.stop)

        default:
            return .failure(UsageError("unknown \(flag) subcommand \"\(subcommand)\"; expected start, status, or stop"))
        }
    }
}

public enum ColabTTSCommands {
    public static func run(_ command: ColabTTSCommand, manager: ColabTTSSessionManager) async -> CLIOutput {
        switch command {
        case .start(let accelerator, let model, let idleMinutes):
            do {
                let info = try await manager.start(
                    accelerator: accelerator,
                    model: model,
                    idleMinutes: idleMinutes
                )
                return CLIOutput(stdout: [
                    "Started Colab TTS session \(info.sessionName) (\(info.accelerator.shortLabel), model: \(info.model.rawValue)).",
                    "Loopback endpoint: http://127.0.0.1:\(info.localPort)/v1/audio/speech",
                    "Expires at: \(ISO8601DateFormatter().string(from: info.expiresAt))",
                    "Stop when done with: VitruvianSpeaker --colab-tts stop",
                ])
            } catch {
                return .failure(error.localizedDescription)
            }

        case .status(let json):
            let status = await manager.status()
            if json {
                return statusJSONOutput(status)
            }
            switch status {
            case .active(let info, let health):
                return CLIOutput(stdout: [
                    "Colab TTS session is active.",
                    "  Session:  \(info.sessionName)",
                    "  GPU:      \(info.accelerator.shortLabel)",
                    "  Model:    \(info.model.rawValue) (device: \(health.device), \(health.sampleRate) Hz)",
                    "  Endpoint: http://127.0.0.1:\(info.localPort)/v1/audio/speech",
                    "  Expires:  \(ISO8601DateFormatter().string(from: info.expiresAt))",
                ])
            case .inactive(let staleReason):
                var lines = ["Colab TTS session is inactive."]
                if let staleReason {
                    lines.append("  Note: \(staleReason)")
                }
                return CLIOutput(stdout: lines)
            }

        case .stop:
            do {
                if let stopped = try await manager.stop() {
                    return CLIOutput(stdout: [
                        "Stopped Colab TTS session \(stopped.sessionName) and removed session state.",
                    ])
                }
                return CLIOutput(stdout: ["No active Colab TTS session to stop."])
            } catch {
                return .failure(error.localizedDescription)
            }
        }
    }

    private static func statusJSONOutput(_ status: ColabTTSSessionStatus) -> CLIOutput {
        let payload: [String: Any]
        switch status {
        case .active(let info, let health):
            payload = [
                "active": true,
                "session_name": info.sessionName,
                "accelerator": info.accelerator.shortLabel,
                "model": info.model.rawValue,
                "local_port": Int(info.localPort),
                "remote_port": Int(info.remotePort),
                "ssh_pid": info.sshPID as Any,
                "expires_at": ISO8601DateFormatter().string(from: info.expiresAt),
                "health": [
                    "status": health.status,
                    "model": health.model,
                    "device": health.device,
                    "sample_rate": health.sampleRate,
                ],
            ]
        case .inactive(let staleReason):
            var obj: [String: Any] = ["active": false]
            if let staleReason {
                obj["stale_reason"] = staleReason
            }
            payload = obj
        }
        guard let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]),
              let line = String(data: data, encoding: .utf8) else {
            return .failure("Could not serialize Colab TTS status.")
        }
        return CLIOutput(stdout: [line])
    }
}
