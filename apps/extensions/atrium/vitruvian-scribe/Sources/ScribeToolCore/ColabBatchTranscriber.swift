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

/// Errors raised by `ColabBatchTranscriber` and `--transcribe-colab` CLI parsing.
public enum ColabBatchError: Error, LocalizedError, Equatable, Sendable {
    case inputFileNotFound(String)
    case missingHuggingFaceToken(envVar: String)
    case missingResultFile(String)
    case invalidResultJSON(String)
    case invalidArguments(String)
    case unsupportedModel(String)
    case unsupportedAccelerator(String)

    public var errorDescription: String? {
        switch self {
        case .inputFileNotFound(let path):
            return "Audio or video file not found: \(path)"
        case .missingHuggingFaceToken(let envVar):
            return "Speaker diarization requires a HuggingFace token in environment variable '\(envVar)'."
        case .missingResultFile(let path):
            return "Colab job completed without producing result file at \(path)."
        case .invalidResultJSON(let detail):
            return "Failed to decode Colab transcription result JSON: \(detail)"
        case .invalidArguments(let detail):
            return detail
        case .unsupportedModel(let model):
            return "Unsupported Colab Whisper model '\(model)'. Expected one of: \(ColabBatchOptions.supportedModels.joined(separator: ", "))."
        case .unsupportedAccelerator(let tier):
            return "Unsupported Colab GPU tier '\(tier)'. Expected one of: T4, L4, A100, H100."
        }
    }
}

/// Options for batch meeting/file transcription and optional diarization on Google Colab GPU.
public struct ColabBatchOptions: Equatable, Sendable {
    public static let supportedModels: [String] = ["large-v3-turbo", "large-v3", "medium"]
    public static let supportedAccelerators: [ColabAccelerator] = [.t4, .l4, .a100, .h100]

    public var audioPath: URL
    public var accelerator: ColabAccelerator
    public var model: String
    public var diarize: Bool
    public var language: String?
    public var huggingFaceTokenEnvVar: String?

    public init(
        audioPath: URL,
        accelerator: ColabAccelerator = .l4,
        model: String = "large-v3-turbo",
        diarize: Bool = false,
        language: String? = nil,
        huggingFaceTokenEnvVar: String? = nil
    ) {
        self.audioPath = audioPath
        self.accelerator = accelerator
        self.model = model
        self.diarize = diarize
        self.language = language
        self.huggingFaceTokenEnvVar = huggingFaceTokenEnvVar
    }

    /// Model identifier recorded in `SQLiteHistoryStore` (`colab:<model>[+diarize]`).
    public var historyModelID: String {
        "colab:\(model)\(diarize ? "+diarize" : "")"
    }
}

/// One timestamped segment (optionally attributed to a speaker) returned by a Colab batch job.
public struct ColabBatchSegment: Codable, Equatable, Sendable {
    public let speaker: String?
    public let start: Double
    public let end: Double
    public let text: String

    public init(speaker: String?, start: Double, end: Double, text: String) {
        self.speaker = speaker
        self.start = start
        self.end = end
        self.text = text
    }
}

/// Full result returned after a Colab batch transcription/diarization job completes.
public struct ColabBatchTranscriptResult: Codable, Equatable, Sendable {
    public let segments: [ColabBatchSegment]
    public let formattedText: String
    public let rawText: String
    public let durationMs: Int
    public let detectedLanguage: String?
    public let modelID: String
    public let diarized: Bool

    public init(
        segments: [ColabBatchSegment],
        formattedText: String,
        rawText: String,
        durationMs: Int,
        detectedLanguage: String?,
        modelID: String,
        diarized: Bool
    ) {
        self.segments = segments
        self.formattedText = formattedText
        self.rawText = rawText
        self.durationMs = durationMs
        self.detectedLanguage = detectedLanguage
        self.modelID = modelID
        self.diarized = diarized
    }
}

/// Snapshot of local `google-colab-cli` availability for settings UI and diagnostics.
public enum ColabCLIAvailability: Equatable, Sendable {
    case available(executablePath: String, version: String, balance: Double?, isAuthenticated: Bool)
    case notInstalled(installHint: String)
    case error(String)

    public static let installHint = "bazel run //tools/devtool -- install colab"
}

/// Abstraction for Colab batch transcription so `ScribeTool` and CLI callers can be tested deterministically.
public protocol ColabBatchTranscribing: Sendable {
    func checkAvailability() async -> ColabCLIAvailability
    func transcribe(
        options: ColabBatchOptions,
        onProgress: (@Sendable (String, Double?) -> Void)?
    ) async throws -> ColabBatchTranscriptResult
}

public extension ColabBatchTranscribing {
    func transcribe(options: ColabBatchOptions) async throws -> ColabBatchTranscriptResult {
        try await transcribe(options: options, onProgress: nil)
    }
}

/// Production `ColabBatchTranscribing` backed by `ColabEphemeralJob` from `ColabGPU`.
public struct ColabBatchTranscriber: ColabBatchTranscribing, Sendable {
    public let cli: ColabCLI
    public let environment: [String: String]

    public init(
        cli: ColabCLI = ColabCLI(),
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) {
        self.cli = cli
        self.environment = environment
    }

    public func checkAvailability() async -> ColabCLIAvailability {
        do {
            let status = try await cli.status()
            return .available(
                executablePath: status.executablePath,
                version: status.version,
                balance: status.usage?.currentBalance,
                isAuthenticated: status.isAuthenticated
            )
        } catch ColabError.cliNotInstalled {
            return .notInstalled(installHint: ColabCLIAvailability.installHint)
        } catch {
            return .error(error.localizedDescription)
        }
    }

    public func transcribe(
        options: ColabBatchOptions,
        onProgress: (@Sendable (String, Double?) -> Void)? = nil
    ) async throws -> ColabBatchTranscriptResult {
        guard FileManager.default.fileExists(atPath: options.audioPath.path) else {
            throw ColabBatchError.inputFileNotFound(options.audioPath.path)
        }
        guard ColabBatchOptions.supportedModels.contains(options.model) else {
            throw ColabBatchError.unsupportedModel(options.model)
        }
        guard ColabBatchOptions.supportedAccelerators.contains(options.accelerator) else {
            throw ColabBatchError.unsupportedAccelerator(options.accelerator.shortLabel)
        }

        // Forward HF_TOKEN only via `colab exec --env HF_TOKEN=...` when diarization is enabled.
        var execEnv: [String: String] = [:]
        if options.diarize {
            let requestedVar = options.huggingFaceTokenEnvVar?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            let resolvedVar = (requestedVar?.isEmpty == false) ? requestedVar! : "HF_TOKEN"
            let rawToken = environment[resolvedVar]
                ?? ((requestedVar == nil || requestedVar?.isEmpty == true) ? environment["HUGGING_FACE_HUB_TOKEN"] : nil)
            let token = rawToken?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            guard !token.isEmpty else {
                throw ColabBatchError.missingHuggingFaceToken(envVar: resolvedVar)
            }
            execEnv["HF_TOKEN"] = token
        }

        let fileManager = FileManager.default
        let stagingDir = fileManager.temporaryDirectory
            .appendingPathComponent("vitruvian-scribe-colab-\(UUID().uuidString)", isDirectory: true)
        try fileManager.createDirectory(at: stagingDir, withIntermediateDirectories: true)
        defer { try? fileManager.removeItem(at: stagingDir) }

        let sanitizedExt = Self.sanitizedExtension(from: options.audioPath)
        let remoteInputName = "scribe_input.\(sanitizedExt)"
        let remoteResultPath = "scribe_out/result.json"
        let localResultURL = stagingDir.appendingPathComponent("result.json")
        let localScriptURL = stagingDir.appendingPathComponent("scribe_colab_worker.py")

        let script = try Self.buildWorkerScript(
            inputFilename: remoteInputName,
            model: options.model,
            diarize: options.diarize,
            language: Self.normalizedLanguage(options.language)
        )
        try script.write(to: localScriptURL, atomically: true, encoding: .utf8)

        let jobConfig = ColabEphemeralJobConfig(
            sessionNamePrefix: "scribe-colab",
            accelerator: options.accelerator,
            uploads: [
                ColabFileTransfer(localPath: options.audioPath.path, remotePath: remoteInputName),
            ],
            scriptPath: localScriptURL.path,
            environment: execEnv,
            downloads: [
                ColabFileTransfer(localPath: localResultURL.path, remotePath: remoteResultPath),
            ],
            execIdleTimeoutSeconds: 0
        )

        let acceleratorLabel = options.accelerator.shortLabel
        let modelLabel = options.model
        let job = ColabEphemeralJob(cli: cli)
        _ = try await job.run(
            jobConfig,
            onPhase: { phase in
                switch phase {
                case .provisioning:
                    onProgress?("Provisioning Colab \(acceleratorLabel) GPU…", 0.05)
                case .uploading:
                    onProgress?("Uploading audio to Colab…", 0.15)
                case .installing:
                    onProgress?("Installing dependencies…", 0.25)
                case .executing:
                    onProgress?("Running \(modelLabel) on Colab \(acceleratorLabel)…", 0.35)
                case .downloading:
                    onProgress?("Downloading transcript…", 0.92)
                case .stopping:
                    onProgress?("Stopping Colab runtime…", 0.98)
                case .completed:
                    onProgress?("Completed", 1.0)
                }
            },
            onOutputLine: { line in
                if let update = Self.parseProgressLine(line) {
                    onProgress?(update.stage, update.progress)
                }
            }
        )

        guard fileManager.fileExists(atPath: localResultURL.path) else {
            throw ColabBatchError.missingResultFile(localResultURL.path)
        }

        let resultData = try Data(contentsOf: localResultURL)
        return try Self.decodeResult(
            from: resultData,
            modelID: options.historyModelID,
            diarizedOverride: options.diarize
        )
    }

    // MARK: - Formatting, Decoding & History Helpers

    /// Formats seconds as `[MM:SS]` (or `[HH:MM:SS]` when >= 1 hour).
    public static func formatTimestamp(_ seconds: Double) -> String {
        let clamped = max(0, Int(seconds.rounded(.down)))
        let hours = clamped / 3600
        let minutes = (clamped % 3600) / 60
        let secs = clamped % 60
        if hours > 0 {
            return String(format: "%02d:%02d:%02d", hours, minutes, secs)
        }
        return String(format: "%02d:%02d", minutes, secs)
    }

    /// Formats segments into clean speaker-attributed transcript text (`[00:00] Speaker 1: ...`)
    /// when `diarized == true`, or clean plain text otherwise.
    public static func formatTranscript(
        segments: [ColabBatchSegment],
        rawText: String,
        diarized: Bool,
        fallbackFormatted: String? = nil
    ) -> String {
        if diarized {
            let lines: [String] = segments.compactMap { seg in
                let trimmed = seg.text.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty else { return nil }
                let rawSpeaker = seg.speaker?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                let speaker = rawSpeaker.isEmpty ? "Speaker 1" : normalizeSpeakerLabel(rawSpeaker)
                return "[\(formatTimestamp(seg.start))] \(speaker): \(trimmed)"
            }
            if !lines.isEmpty {
                return lines.joined(separator: "\n")
            }
        }

        let trimmedRaw = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedRaw.isEmpty {
            return trimmedRaw
        }

        let joined = segments
            .map { $0.text.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")
        if !joined.isEmpty {
            return joined
        }

        return fallbackFormatted?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    }

    /// Maps raw pyannote speaker IDs (`SPEAKER_00` -> `Speaker 1`) while leaving already-normalized labels untouched.
    public static func normalizeSpeakerLabel(_ rawSpeaker: String) -> String {
        let trimmed = rawSpeaker.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasPrefix("SPEAKER_"), let index = Int(trimmed.dropFirst("SPEAKER_".count)) {
            return "Speaker \(index + 1)"
        }
        return trimmed
    }

    /// Decodes `/content/scribe_out/result.json` produced by the Colab worker script.
    public static func decodeResult(
        from data: Data,
        modelID: String,
        diarizedOverride: Bool? = nil
    ) throws -> ColabBatchTranscriptResult {
        let payload: RemoteResultPayload
        do {
            payload = try JSONDecoder().decode(RemoteResultPayload.self, from: data)
        } catch {
            throw ColabBatchError.invalidResultJSON(error.localizedDescription)
        }

        let isDiarized = diarizedOverride ?? payload.diarized
        let normalizedSegments = payload.segments.map { seg in
            ColabBatchSegment(
                speaker: seg.speaker.map(normalizeSpeakerLabel),
                start: seg.start,
                end: seg.end,
                text: seg.text.trimmingCharacters(in: .whitespacesAndNewlines)
            )
        }
        let rawText = payload.text.trimmingCharacters(in: .whitespacesAndNewlines)
        let formatted = formatTranscript(
            segments: normalizedSegments,
            rawText: rawText,
            diarized: isDiarized,
            fallbackFormatted: payload.formattedText
        )

        return ColabBatchTranscriptResult(
            segments: normalizedSegments,
            formattedText: formatted,
            rawText: rawText.isEmpty ? formatted : rawText,
            durationMs: max(0, payload.durationMs),
            detectedLanguage: payload.language,
            modelID: modelID,
            diarized: isDiarized
        )
    }

    /// Imports a Colab batch transcript into `TranscriptStoring` (`SQLiteHistoryStore`)
    /// using the backwards-compatible `transcripts` schema.
    @discardableResult
    public static func appendToHistory(
        _ result: ColabBatchTranscriptResult,
        into store: TranscriptStoring,
        at date: Date = Date()
    ) throws -> TranscriptEntry? {
        let text = result.formattedText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return nil }
        return try store.append(
            text: text,
            modelID: result.modelID,
            durationMs: result.durationMs,
            at: date
        )
    }

    // MARK: - Python Worker Script Builder

    /// Builds the self-contained Python worker script executed via `colab exec`.
    /// Secrets such as `HF_TOKEN` are never embedded here; the script reads them from `os.environ`.
    public static func buildWorkerScript(
        inputFilename: String,
        model: String,
        diarize: Bool,
        language: String?
    ) throws -> String {
        struct WorkerConfig: Encodable {
            let inputFilename: String
            let model: String
            let diarize: Bool
            let language: String?
        }
        let config = WorkerConfig(
            inputFilename: inputFilename,
            model: model,
            diarize: diarize,
            language: normalizedLanguage(language)
        )
        let configData = try JSONEncoder().encode(config)
        let configBase64 = configData.base64EncodedString()

        return """
        import base64
        import json
        import os
        import re
        import shutil
        import subprocess
        import sys
        import wave

        CONFIG = json.loads(base64.b64decode("\(configBase64)").decode("utf-8"))
        INPUT_FILENAME = CONFIG["inputFilename"]
        MODEL_NAME = CONFIG["model"]
        DIARIZE = bool(CONFIG["diarize"])
        LANGUAGE = CONFIG.get("language")


        def log_stage(stage, progress=None):
            if progress is not None:
                print(f"[scribe] {progress:.2f} | {stage}", flush=True)
            else:
                print(f"[scribe] {stage}", flush=True)


        def resolve_input_path(filename):
            candidates = [
                os.path.join("/content", filename),
                filename,
                os.path.join(os.getcwd(), filename),
            ]
            for path in candidates:
                if os.path.isfile(path):
                    return path
            raise FileNotFoundError(f"Uploaded input file not found: {candidates}")


        def ensure_package(import_name, pip_package):
            try:
                __import__(import_name)
                return
            except ImportError:
                pass
            log_stage(f"Installing {pip_package} on Colab GPU...", 0.45)
            uv_bin = shutil.which("uv")
            if uv_bin:
                cmd = [uv_bin, "pip", "install", "--system", "-q", pip_package]
            else:
                cmd = [sys.executable, "-m", "pip", "install", "-q", pip_package]
            subprocess.check_call(cmd)


        def convert_to_16k_mono_wav(input_path, wav_path):
            log_stage("Converting media to 16 kHz mono WAV via ffmpeg...", 0.38)
            os.makedirs(os.path.dirname(wav_path), exist_ok=True)
            cmd = [
                "ffmpeg",
                "-y",
                "-loglevel",
                "error",
                "-i",
                input_path,
                "-vn",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-f",
                "wav",
                wav_path,
            ]
            subprocess.check_call(cmd)
            with wave.open(wav_path, "rb") as wf:
                frames = wf.getnframes()
                rate = wf.getframerate() or 16000
                return int(round((frames / float(rate)) * 1000.0))


        def format_timestamp(seconds):
            clamped = max(0, int(seconds))
            hours = clamped // 3600
            minutes = (clamped % 3600) // 60
            secs = clamped % 60
            if hours > 0:
                return f"{hours:02d}:{minutes:02d}:{secs:02d}"
            return f"{minutes:02d}:{secs:02d}"


        def normalize_speaker(raw_speaker, speaker_map):
            if not raw_speaker:
                return "Speaker 1"
            key = str(raw_speaker).strip()
            if key in speaker_map:
                return speaker_map[key]
            m = re.match(r"^SPEAKER_(\\d+)$", key)
            if m:
                label = f"Speaker {int(m.group(1)) + 1}"
            else:
                label = f"Speaker {len(speaker_map) + 1}"
            speaker_map[key] = label
            return label


        def main():
            input_path = resolve_input_path(INPUT_FILENAME)
            work_dir = "/content/scribe_work"
            out_dir = "/content/scribe_out"
            os.makedirs(work_dir, exist_ok=True)
            os.makedirs(out_dir, exist_ok=True)
            wav_path = os.path.join(work_dir, "audio_16k.wav")

            duration_ms = convert_to_16k_mono_wav(input_path, wav_path)

            if DIARIZE:
                hf_token = (
                    os.environ.get("HF_TOKEN") or os.environ.get("HUGGING_FACE_HUB_TOKEN") or ""
                ).strip()
                if not hf_token:
                    raise RuntimeError(
                        "HF_TOKEN environment variable is required when speaker diarization is enabled."
                    )
                ensure_package("whisperx", "whisperx")
            else:
                ensure_package("faster_whisper", "faster-whisper")

            import torch

            device = "cuda" if torch.cuda.is_available() else "cpu"
            compute_type = "float16" if device == "cuda" else "int8"

            segments_out = []
            detected_language = LANGUAGE

            if DIARIZE:
                import whisperx

                log_stage(f"Loading WhisperX {MODEL_NAME} on {device} ({compute_type})...", 0.55)
                audio = whisperx.load_audio(wav_path)
                load_kwargs = {"compute_type": compute_type}
                if LANGUAGE:
                    load_kwargs["language"] = LANGUAGE
                model = whisperx.load_model(MODEL_NAME, device, **load_kwargs)

                log_stage("Transcribing audio on GPU...", 0.65)
                asr_result = model.transcribe(audio, batch_size=16)
                detected_language = asr_result.get("language") or LANGUAGE

                try:
                    align_lang = detected_language or "en"
                    align_model, align_metadata = whisperx.load_align_model(
                        language_code=align_lang,
                        device=device,
                    )
                    asr_result = whisperx.align(
                        asr_result["segments"],
                        align_model,
                        align_metadata,
                        audio,
                        device,
                        return_char_alignments=False,
                    )
                except Exception as exc:
                    print(f"[scribe] Word alignment skipped ({exc})", flush=True)

                log_stage("Running pyannote speaker diarization...", 0.80)
                try:
                    diarize_pipeline = whisperx.diarize.DiarizationPipeline(
                        use_auth_token=hf_token,
                        device=device,
                    )
                except TypeError:
                    diarize_pipeline = whisperx.diarize.DiarizationPipeline(
                        token=hf_token,
                        device=device,
                    )
                diarize_segments = diarize_pipeline(audio)
                asr_result = whisperx.assign_word_speakers(diarize_segments, asr_result)

                speaker_map = {}
                for seg in asr_result.get("segments", []):
                    text = str(seg.get("text", "")).strip()
                    if not text:
                        continue
                    speaker_label = normalize_speaker(seg.get("speaker"), speaker_map)
                    segments_out.append(
                        {
                            "speaker": speaker_label,
                            "start": round(float(seg.get("start", 0.0)), 3),
                            "end": round(float(seg.get("end", 0.0)), 3),
                            "text": text,
                        }
                    )
            else:
                from faster_whisper import WhisperModel

                log_stage(f"Loading faster-whisper {MODEL_NAME} on {device} ({compute_type})...", 0.55)
                model = WhisperModel(MODEL_NAME, device=device, compute_type=compute_type)
                log_stage("Transcribing audio on GPU...", 0.70)
                seg_iter, info = model.transcribe(
                    wav_path,
                    language=LANGUAGE,
                    vad_filter=True,
                )
                detected_language = getattr(info, "language", None) or LANGUAGE
                for seg in seg_iter:
                    text = str(seg.text).strip()
                    if not text:
                        continue
                    segments_out.append(
                        {
                            "speaker": None,
                            "start": round(float(seg.start), 3),
                            "end": round(float(seg.end), 3),
                            "text": text,
                        }
                    )

            raw_text = " ".join(seg["text"] for seg in segments_out).strip()
            if DIARIZE and segments_out:
                formatted_text = "\\n".join(
                    f"[{format_timestamp(seg['start'])}] {seg['speaker']}: {seg['text']}"
                    for seg in segments_out
                )
            else:
                formatted_text = raw_text

            payload = {
                "text": raw_text,
                "formatted_text": formatted_text,
                "duration_ms": duration_ms,
                "language": detected_language,
                "model": MODEL_NAME,
                "diarized": DIARIZE,
                "segments": segments_out,
            }
            out_path = os.path.join(out_dir, "result.json")
            with open(out_path, "w", encoding="utf-8") as f:
                json.dump(payload, f, ensure_ascii=False, indent=2)
            log_stage("Transcription complete.", 0.90)


        if __name__ == "__main__":
            main()
        """
    }

    // MARK: - Internal helpers

    private struct RemoteResultPayload: Decodable {
        let text: String
        let formattedText: String?
        let durationMs: Int
        let language: String?
        let model: String?
        let diarized: Bool
        let segments: [ColabBatchSegment]

        private enum CodingKeys: String, CodingKey {
            case text
            case formattedText = "formatted_text"
            case durationMs = "duration_ms"
            case language
            case model
            case diarized
            case segments
        }
    }

    private static func sanitizedExtension(from url: URL) -> String {
        let raw = url.pathExtension.lowercased()
        let filtered = raw.filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        return filtered.isEmpty ? "bin" : filtered
    }

    private static func normalizedLanguage(_ language: String?) -> String? {
        guard let trimmed = language?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty,
              trimmed.lowercased() != "auto" else {
            return nil
        }
        return trimmed
    }

    private static func parseProgressLine(_ line: String) -> (stage: String, progress: Double?)? {
        let prefix = "[scribe] "
        guard line.hasPrefix(prefix) else { return nil }
        let body = String(line.dropFirst(prefix.count)).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty else { return nil }
        let parts = body.components(separatedBy: " | ")
        if parts.count >= 2, let frac = Double(parts[0].trimmingCharacters(in: .whitespaces)) {
            let stage = parts.dropFirst().joined(separator: " | ")
            return (stage, min(1.0, max(0.0, frac)))
        }
        return (body, nil)
    }
}

/// Parsed CLI options for `bin/tool --transcribe-colab`.
public struct ColabTranscribeCLIOptions: Equatable, Sendable {
    public var audioPath: String
    public var accelerator: ColabAccelerator
    public var model: String
    public var diarize: Bool
    public var language: String?
    public var hfTokenEnvVar: String?
    public var saveHistory: Bool
    public var jsonOutput: Bool

    public init(
        audioPath: String,
        accelerator: ColabAccelerator = .l4,
        model: String = "large-v3-turbo",
        diarize: Bool = false,
        language: String? = nil,
        hfTokenEnvVar: String? = nil,
        saveHistory: Bool = true,
        jsonOutput: Bool = false
    ) {
        self.audioPath = audioPath
        self.accelerator = accelerator
        self.model = model
        self.diarize = diarize
        self.language = language
        self.hfTokenEnvVar = hfTokenEnvVar
        self.saveHistory = saveHistory
        self.jsonOutput = jsonOutput
    }

    /// Resolves Scribe's `ToolData` directory (`VITRUVIAN_SCRIBE_DATA_FOLDER` or Atrium's standard folder).
    public static func defaultDataFolderURL(
        environment: [String: String] = ProcessInfo.processInfo.environment,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> URL {
        if let override = environment["VITRUVIAN_SCRIBE_DATA_FOLDER"]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !override.isEmpty {
            return URL(fileURLWithPath: override, isDirectory: true)
        }
        return homeDirectory
            .appendingPathComponent("Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.scribe",
                                    isDirectory: true)
    }

    public static func historyDatabaseURL(
        environment: [String: String] = ProcessInfo.processInfo.environment,
        homeDirectory: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> URL {
        defaultDataFolderURL(environment: environment, homeDirectory: homeDirectory)
            .appendingPathComponent("history.sqlite")
    }

    public func toBatchOptions() -> ColabBatchOptions {
        ColabBatchOptions(
            audioPath: URL(fileURLWithPath: audioPath),
            accelerator: accelerator,
            model: model,
            diarize: diarize,
            language: language,
            huggingFaceTokenEnvVar: hfTokenEnvVar
        )
    }

    public static func parse(_ args: [String]) throws -> ColabTranscribeCLIOptions {
        var audioPath: String?
        var accelerator: ColabAccelerator = .l4
        var model = "large-v3-turbo"
        var diarize = false
        var language: String?
        var hfTokenEnvVar: String?
        var saveHistory = true
        var jsonOutput = false

        var i = 0
        while i < args.count {
            let arg = args[i]
            switch arg {
            case "--transcribe-colab":
                i += 1
                guard i < args.count, !args[i].hasPrefix("-") else {
                    throw ColabBatchError.invalidArguments("Missing file path after --transcribe-colab")
                }
                audioPath = args[i]
            case "--gpu":
                i += 1
                guard i < args.count else {
                    throw ColabBatchError.invalidArguments("Missing GPU tier after --gpu")
                }
                let rawGPU = args[i]
                guard let parsed = ColabAccelerator(cliString: rawGPU),
                      ColabBatchOptions.supportedAccelerators.contains(parsed) else {
                    throw ColabBatchError.unsupportedAccelerator(rawGPU)
                }
                accelerator = parsed
            case "--model":
                i += 1
                guard i < args.count else {
                    throw ColabBatchError.invalidArguments("Missing model name after --model")
                }
                let rawModel = args[i]
                guard ColabBatchOptions.supportedModels.contains(rawModel) else {
                    throw ColabBatchError.unsupportedModel(rawModel)
                }
                model = rawModel
            case "--diarize":
                diarize = true
            case "--language":
                i += 1
                guard i < args.count else {
                    throw ColabBatchError.invalidArguments("Missing language code after --language")
                }
                let lang = args[i].trimmingCharacters(in: .whitespacesAndNewlines)
                language = lang.lowercased() == "auto" ? nil : lang
            case "--hf-token-env":
                i += 1
                guard i < args.count else {
                    throw ColabBatchError.invalidArguments("Missing variable name after --hf-token-env")
                }
                hfTokenEnvVar = args[i]
            case "--no-history":
                saveHistory = false
            case "--json":
                jsonOutput = true
            default:
                if arg.hasPrefix("-") {
                    throw ColabBatchError.invalidArguments("Unknown option '\(arg)'")
                } else if audioPath == nil {
                    audioPath = arg
                } else {
                    throw ColabBatchError.invalidArguments("Unexpected positional argument '\(arg)'")
                }
            }
            i += 1
        }

        guard let audioPath, !audioPath.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw ColabBatchError.invalidArguments(
                "usage: tool --transcribe-colab <path> [--gpu L4|T4|A100|H100] [--model large-v3-turbo|large-v3|medium] [--diarize] [--language <code|auto>] [--hf-token-env <VAR>] [--no-history] [--json]"
            )
        }

        return ColabTranscribeCLIOptions(
            audioPath: audioPath,
            accelerator: accelerator,
            model: model,
            diarize: diarize,
            language: language,
            hfTokenEnvVar: hfTokenEnvVar,
            saveHistory: saveHistory,
            jsonOutput: jsonOutput
        )
    }
}
