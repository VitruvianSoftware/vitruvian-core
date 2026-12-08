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

// MARK: - CLI Parsing (--voice-lab)

public enum VoiceLabCommand: Equatable, Sendable {
    case eval(
        flagged: Bool,
        texts: [String],
        models: [ColabTTSModel],
        voiceID: String?,
        accelerator: ColabAccelerator,
        outputDirectory: String?
    )
    case design(
        name: String,
        description: String,
        accelerator: ColabAccelerator,
        model: ColabTTSModel
    )
    case clone(
        name: String,
        file: String,
        transcript: String,
        accelerator: ColabAccelerator,
        model: ColabTTSModel
    )

    public static let flag = "--voice-lab"

    public static let usageLines = """
      --voice-lab eval [--flagged | --text "<phrase>" ...] [--models qwen3-tts-bf16,omnivoice,f5-tts] [--voice <id>] [--gpu L4] [--output <dir>]
                           evaluate candidate TTS models on Colab GPU against flagged clips or phrases
      --voice-lab design "<name>" "<description>" [--gpu L4] [--model qwen3-tts-bf16]
                           offload AI voice design to a Colab GPU and save to your voice library
      --voice-lab clone "<name>" <audio file> "<exact transcript>" [--gpu L4] [--model qwen3-tts-bf16|omnivoice]
                           validate a voice clip, run Colab GPU clone verification, and save it
    """

    public var timeLimit: TimeInterval {
        switch self {
        case .eval: return 60 * 60
        case .design, .clone: return 30 * 60
        }
    }

    public static func parse(_ arguments: [String]) -> Result<VoiceLabCommand, UsageError>? {
        guard arguments.first == flag else { return nil }
        let rest = Array(arguments.dropFirst())
        guard let subcommand = rest.first else {
            return .failure(UsageError("\(flag) requires a subcommand: eval, design, or clone"))
        }
        let options = Array(rest.dropFirst())

        switch subcommand {
        case "eval":
            return parseEval(options)
        case "design":
            return parseDesign(options)
        case "clone":
            return parseClone(options)
        default:
            return .failure(UsageError("unknown \(flag) subcommand \"\(subcommand)\"; expected eval, design, or clone"))
        }
    }

    private static func parseEval(_ options: [String]) -> Result<VoiceLabCommand, UsageError> {
        var explicitFlagged = false
        var texts: [String] = []
        var models = ColabTTSModel.allCases
        var sawModels = false
        var voiceID: String?
        var gpu: ColabAccelerator = .l4
        var sawGPU = false
        var outputDir: String?

        var i = 0
        while i < options.count {
            switch options[i] {
            case "--flagged":
                explicitFlagged = true
            case "--text":
                guard i + 1 < options.count,
                      !options[i + 1].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                    return .failure(UsageError("--text requires a non-empty phrase"))
                }
                texts.append(options[i + 1])
                i += 1
            case "--models" where !sawModels:
                guard i + 1 < options.count else {
                    return .failure(UsageError("--models requires a comma-separated list of models"))
                }
                let rawList = options[i + 1]
                    .split(separator: ",")
                    .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                    .filter { !$0.isEmpty }
                guard !rawList.isEmpty else {
                    return .failure(UsageError("--models requires at least one model"))
                }
                var parsedModels: [ColabTTSModel] = []
                for token in rawList {
                    guard let parsed = ColabTTSModel(cliString: token) else {
                        let valid = ColabTTSModel.allCases.map(\.rawValue).joined(separator: ", ")
                        return .failure(UsageError("unknown model \"\(token)\" in --models; expected \(valid)"))
                    }
                    if !parsedModels.contains(parsed) {
                        parsedModels.append(parsed)
                    }
                }
                models = parsedModels
                sawModels = true
                i += 1
            case "--voice" where voiceID == nil:
                guard i + 1 < options.count,
                      !options[i + 1].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                    return .failure(UsageError("--voice requires a voice id"))
                }
                voiceID = options[i + 1].trimmingCharacters(in: .whitespacesAndNewlines)
                i += 1
            case "--gpu" where !sawGPU:
                guard i + 1 < options.count,
                      let parsed = ColabAccelerator(cliString: options[i + 1]),
                      parsed.isGPU else {
                    return .failure(UsageError("--gpu requires L4, A100, H100, T4, or G4"))
                }
                gpu = parsed
                sawGPU = true
                i += 1
            case "--output" where outputDir == nil:
                guard i + 1 < options.count,
                      !options[i + 1].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                    return .failure(UsageError("--output requires a directory path"))
                }
                outputDir = options[i + 1]
                i += 1
            default:
                return .failure(UsageError("unexpected argument \"\(options[i])\" for \(flag) eval"))
            }
            i += 1
        }

        let useFlagged = explicitFlagged || texts.isEmpty
        return .success(.eval(
            flagged: useFlagged,
            texts: texts,
            models: models,
            voiceID: voiceID,
            accelerator: gpu,
            outputDirectory: outputDir
        ))
    }

    private static func parseDesign(_ options: [String]) -> Result<VoiceLabCommand, UsageError> {
        var positionals: [String] = []
        var gpu: ColabAccelerator = .l4
        var sawGPU = false
        var model: ColabTTSModel = .qwen3TtsBf16
        var sawModel = false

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
                    return .failure(UsageError("--model requires qwen3-tts-bf16 for voice design"))
                }
                guard parsed.supportsVoiceDesign else {
                    return .failure(UsageError("voice design is supported only with qwen3-tts-bf16"))
                }
                model = parsed
                sawModel = true
                i += 1
            case let arg where arg.hasPrefix("-"):
                return .failure(UsageError("unexpected argument \"\(arg)\" for \(flag) design"))
            default:
                positionals.append(options[i])
            }
            i += 1
        }

        guard positionals.count == 2,
              !positionals[0].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !positionals[1].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return .failure(UsageError("\(flag) design takes a name and description: \(flag) design \"<name>\" \"<description>\""))
        }
        return .success(.design(name: positionals[0], description: positionals[1], accelerator: gpu, model: model))
    }

    private static func parseClone(_ options: [String]) -> Result<VoiceLabCommand, UsageError> {
        var positionals: [String] = []
        var gpu: ColabAccelerator = .l4
        var sawGPU = false
        var model: ColabTTSModel = .qwen3TtsBf16
        var sawModel = false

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
                      let parsed = ColabTTSModel(cliString: options[i + 1]),
                      parsed.supportsVoiceClone else {
                    let valid = ColabTTSModel.allCases.filter(\.supportsVoiceClone).map(\.rawValue).joined(separator: ", ")
                    return .failure(UsageError("--model requires one of \(valid)"))
                }
                model = parsed
                sawModel = true
                i += 1
            case let arg where arg.hasPrefix("-"):
                return .failure(UsageError("unexpected argument \"\(arg)\" for \(flag) clone"))
            default:
                positionals.append(options[i])
            }
            i += 1
        }

        guard positionals.count == 3,
              !positionals[0].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !positionals[1].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              !positionals[2].trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return .failure(UsageError("\(flag) clone takes a name, audio file, and exact transcript: \(flag) clone \"<name>\" <file> \"<transcript>\""))
        }
        return .success(.clone(
            name: positionals[0],
            file: positionals[1],
            transcript: positionals[2],
            accelerator: gpu,
            model: model
        ))
    }
}

// MARK: - Audio Metrics & Report Models

public enum AIVoiceLabAudioMetrics {
    public struct Metrics: Codable, Equatable, Sendable {
        public let audioSeconds: Double
        public let peakAmplitude: Double
        public let rmsDB: Double
        public let clippedSamples: Int
        public let sampleRate: Int

        enum CodingKeys: String, CodingKey {
            case audioSeconds = "audio_seconds"
            case peakAmplitude = "peak_amplitude"
            case rmsDB = "rms_db"
            case clippedSamples = "clipped_samples"
            case sampleRate = "sample_rate"
        }

        public init(
            audioSeconds: Double,
            peakAmplitude: Double,
            rmsDB: Double,
            clippedSamples: Int,
            sampleRate: Int
        ) {
            self.audioSeconds = audioSeconds
            self.peakAmplitude = peakAmplitude
            self.rmsDB = rmsDB
            self.clippedSamples = clippedSamples
            self.sampleRate = sampleRate
        }
    }

    /// Parses a 16-bit PCM RIFF/WAVE payload and computes duration, peak amplitude, RMS dB, and clipped samples.
    public static func analyze(wavData: Data) -> Metrics? {
        guard wavData.count >= 44 else { return nil }
        guard String(decoding: wavData.prefix(4), as: UTF8.self) == "RIFF",
              String(decoding: wavData[8..<12], as: UTF8.self) == "WAVE" else {
            return nil
        }

        var sampleRate = 0
        var channels = 0
        var bitsPerSample = 0
        var pcmRange: Range<Int>?

        var offset = 12
        while offset + 8 <= wavData.count {
            let chunkID = String(decoding: wavData[offset..<(offset + 4)], as: UTF8.self)
            let chunkSize = Int(readUInt32LE(wavData, at: offset + 4))
            let dataStart = offset + 8
            let dataEnd = min(wavData.count, dataStart + chunkSize)

            if chunkID == "fmt ", dataEnd - dataStart >= 16 {
                channels = Int(readUInt16LE(wavData, at: dataStart + 2))
                sampleRate = Int(readUInt32LE(wavData, at: dataStart + 4))
                bitsPerSample = Int(readUInt16LE(wavData, at: dataStart + 14))
            } else if chunkID == "data" {
                pcmRange = dataStart..<dataEnd
            }

            let paddedSize = chunkSize + (chunkSize % 2)
            let next = dataStart + paddedSize
            if next <= offset { break }
            offset = next
        }

        guard sampleRate > 0, channels > 0, bitsPerSample == 16, let pcmRange else {
            return nil
        }

        let byteCount = pcmRange.count - (pcmRange.count % 2)
        let sampleCount = byteCount / 2
        guard sampleCount > 0 else {
            return Metrics(audioSeconds: 0, peakAmplitude: 0, rmsDB: -120.0, clippedSamples: 0, sampleRate: sampleRate)
        }

        var maxAbs = 0
        var sumSquares = 0.0
        var clipped = 0

        wavData.withUnsafeBytes { raw in
            for i in 0..<sampleCount {
                let sample = Int16(littleEndian: raw.loadUnaligned(fromByteOffset: pcmRange.lowerBound + i * 2, as: Int16.self))
                let absVal = sample == Int16.min ? 32768 : abs(Int(sample))
                if absVal > maxAbs { maxAbs = absVal }
                if sample == Int16.max || sample == Int16.min { clipped += 1 }
                let normalized = Double(sample) / 32768.0
                sumSquares += normalized * normalized
            }
        }

        let frameCount = Double(sampleCount) / Double(channels)
        let duration = frameCount / Double(sampleRate)
        let peak = min(1.0, Double(maxAbs) / 32768.0)
        let rms = sqrt(sumSquares / Double(sampleCount))
        let rmsDB = rms > 0 ? max(-120.0, 20.0 * log10(rms)) : -120.0

        return Metrics(
            audioSeconds: duration,
            peakAmplitude: peak,
            rmsDB: rmsDB,
            clippedSamples: clipped,
            sampleRate: sampleRate
        )
    }

    private static func readUInt16LE(_ data: Data, at offset: Int) -> UInt16 {
        data.withUnsafeBytes { raw in
            UInt16(littleEndian: raw.loadUnaligned(fromByteOffset: offset, as: UInt16.self))
        }
    }

    private static func readUInt32LE(_ data: Data, at offset: Int) -> UInt32 {
        data.withUnsafeBytes { raw in
            UInt32(littleEndian: raw.loadUnaligned(fromByteOffset: offset, as: UInt32.self))
        }
    }
}

public struct AIVoiceLabPromptCase: Codable, Equatable, Sendable {
    public let id: String
    public let text: String
    public let voiceID: String
    public let voiceSpeaker: String?
    public let referenceRemotePath: String?
    public let referenceLocalPath: String?
    public let referenceTranscript: String?
    public let source: String?
    public let originalOutcome: String?
    public let baselineRelativeWAV: String?

    enum CodingKeys: String, CodingKey {
        case id, text, source
        case voiceID = "voice_id"
        case voiceSpeaker = "voice_speaker"
        case referenceRemotePath = "reference_remote_path"
        case referenceLocalPath = "reference_local_path"
        case referenceTranscript = "reference_transcript"
        case originalOutcome = "original_outcome"
        case baselineRelativeWAV = "baseline_relative_wav"
    }

    public init(
        id: String,
        text: String,
        voiceID: String,
        voiceSpeaker: String? = nil,
        referenceRemotePath: String? = nil,
        referenceLocalPath: String? = nil,
        referenceTranscript: String? = nil,
        source: String? = nil,
        originalOutcome: String? = nil,
        baselineRelativeWAV: String? = nil
    ) {
        self.id = id
        self.text = text
        self.voiceID = voiceID
        self.voiceSpeaker = voiceSpeaker
        self.referenceRemotePath = referenceRemotePath
        self.referenceLocalPath = referenceLocalPath
        self.referenceTranscript = referenceTranscript
        self.source = source
        self.originalOutcome = originalOutcome
        self.baselineRelativeWAV = baselineRelativeWAV
    }
}

public struct AIVoiceLabSampleResult: Codable, Equatable, Sendable {
    public let promptID: String
    public let text: String
    public let voiceID: String
    public let model: ColabTTSModel
    public let wavFilename: String
    public var generationSeconds: Double
    public var audioSeconds: Double
    public var rtf: Double
    public var peakAmplitude: Double
    public var rmsDB: Double
    public var clippedSamples: Int
    public var error: String?

    enum CodingKeys: String, CodingKey {
        case text, model, rtf, error
        case promptID = "prompt_id"
        case voiceID = "voice_id"
        case wavFilename = "wav_filename"
        case generationSeconds = "generation_seconds"
        case audioSeconds = "audio_seconds"
        case peakAmplitude = "peak_amplitude"
        case rmsDB = "rms_db"
        case clippedSamples = "clipped_samples"
    }

    public init(
        promptID: String,
        text: String,
        voiceID: String,
        model: ColabTTSModel,
        wavFilename: String,
        generationSeconds: Double,
        audioSeconds: Double,
        rtf: Double,
        peakAmplitude: Double,
        rmsDB: Double,
        clippedSamples: Int,
        error: String? = nil
    ) {
        self.promptID = promptID
        self.text = text
        self.voiceID = voiceID
        self.model = model
        self.wavFilename = wavFilename
        self.generationSeconds = generationSeconds
        self.audioSeconds = audioSeconds
        self.rtf = rtf
        self.peakAmplitude = peakAmplitude
        self.rmsDB = rmsDB
        self.clippedSamples = clippedSamples
        self.error = error
    }
}

public struct AIVoiceLabReport: Codable, Equatable, Sendable {
    public let createdAt: Date
    public let accelerator: ColabAccelerator
    public let models: [ColabTTSModel]
    public let prompts: [AIVoiceLabPromptCase]
    public let results: [AIVoiceLabSampleResult]

    enum CodingKeys: String, CodingKey {
        case accelerator, models, prompts, results
        case createdAt = "created_at"
    }

    public init(
        createdAt: Date = Date(),
        accelerator: ColabAccelerator,
        models: [ColabTTSModel],
        prompts: [AIVoiceLabPromptCase],
        results: [AIVoiceLabSampleResult]
    ) {
        self.createdAt = createdAt
        self.accelerator = accelerator
        self.models = models
        self.prompts = prompts
        self.results = results
    }
}

// MARK: - Self-Contained HTML Side-by-Side Player

public enum AIVoiceLabHTMLReport {
    public static func render(report: AIVoiceLabReport) -> String {
        let isoDate = ISO8601DateFormatter().string(from: report.createdAt)
        var modelSummaries = ""
        for model in report.models {
            let entries = report.results.filter { $0.model == model }
            let okEntries = entries.filter { $0.error == nil && $0.audioSeconds > 0 }
            let avgRTF = okEntries.isEmpty ? 0 : okEntries.map(\.rtf).reduce(0, +) / Double(okEntries.count)
            let totalClipped = entries.map(\.clippedSamples).reduce(0, +)
            let errors = entries.filter { $0.error != nil }.count
            modelSummaries += """
            <div class="summary-card">
              <div class="model-title">\(escapeHTML(model.displayName))</div>
              <div class="model-id"><code>\(escapeHTML(model.rawValue))</code></div>
              <div class="stat-row"><span>Samples</span><strong>\(okEntries.count)/\(entries.count)</strong></div>
              <div class="stat-row"><span>Avg RTF</span><strong>\(String(format: "%.3f", avgRTF))x</strong></div>
              <div class="stat-row"><span>Clipped</span><strong>\(totalClipped)</strong></div>
              <div class="stat-row"><span>Errors</span><strong>\(errors)</strong></div>
            </div>
            """
        }

        var promptBlocks = ""
        for prompt in report.prompts {
            let promptResults = report.results.filter { $0.promptID == prompt.id }
            var baselineHTML = ""
            if let baseline = prompt.baselineRelativeWAV {
                baselineHTML = """
                <div class="sample-card baseline">
                  <div class="card-head">
                    <strong>Original Flagged Audio</strong>
                    <span class="badge warn">\(escapeHTML(prompt.originalOutcome ?? "flagged"))</span>
                  </div>
                  <audio controls preload="none" src="\(escapeHTML(baseline))"></audio>
                </div>
                """
            }

            var modelCards = ""
            for model in report.models {
                if let sample = promptResults.first(where: { $0.model == model }) {
                    if let err = sample.error {
                        modelCards += """
                        <div class="sample-card error">
                          <div class="card-head">
                            <strong>\(escapeHTML(model.displayName))</strong>
                            <span class="badge err">Error</span>
                          </div>
                          <p class="err-msg">\(escapeHTML(err))</p>
                        </div>
                        """
                    } else {
                        modelCards += """
                        <div class="sample-card">
                          <div class="card-head">
                            <strong>\(escapeHTML(model.displayName))</strong>
                            <span class="badge">\(String(format: "%.2fx RTF", sample.rtf))</span>
                          </div>
                          <audio controls preload="none" src="\(escapeHTML(sample.wavFilename))"></audio>
                          <div class="metrics">
                            <span>Gen: \(String(format: "%.2fs", sample.generationSeconds))</span>
                            <span>Dur: \(String(format: "%.2fs", sample.audioSeconds))</span>
                            <span>Peak: \(String(format: "%.3f", sample.peakAmplitude))</span>
                            <span>RMS: \(String(format: "%.1f dB", sample.rmsDB))</span>
                            <span>Clipped: \(sample.clippedSamples)</span>
                          </div>
                        </div>
                        """
                    }
                }
            }

            promptBlocks += """
            <section class="prompt-block">
              <div class="prompt-header">
                <div class="prompt-meta">
                  <span class="prompt-id">#\(escapeHTML(prompt.id))</span>
                  <span class="voice-pill">voice: \(escapeHTML(prompt.voiceID))</span>
                  \(prompt.source.map { "<span class=\"source-pill\">\(escapeHTML($0))</span>" } ?? "")
                </div>
                <blockquote>\(escapeHTML(prompt.text))</blockquote>
              </div>
              <div class="grid">
                \(baselineHTML)
                \(modelCards)
              </div>
            </section>
            """
        }

        return """
        <!DOCTYPE html>
        <html lang="en">
        <head>
        <meta charset="utf-8" />
        <meta name="viewport" content="width=device-width, initial-scale=1" />
        <title>Vitruvian Speaker Voice Lab Report</title>
        <style>
          :root { color-scheme: light dark; --bg: #0f1115; --card: #181c24; --border: #2a3140; --text: #edf2f7; --muted: #9aa5b8; --accent: #5aa9ff; --err: #ff6b6b; --warn: #f6ad55; }
          @media (prefers-color-scheme: light) {
            :root { --bg: #f6f8fb; --card: #ffffff; --border: #dce3ed; --text: #1a202c; --muted: #5a6578; --accent: #1d6fe8; --err: #c53030; --warn: #b7791f; }
          }
          body { font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif; margin: 0; padding: 24px; background: var(--bg); color: var(--text); line-height: 1.45; }
          header { max-width: 1200px; margin: 0 auto 24px auto; }
          h1 { margin: 0 0 6px 0; font-size: 24px; }
          .sub { color: var(--muted); font-size: 13px; }
          .summary-grid, .prompts { max-width: 1200px; margin: 0 auto 24px auto; }
          .summary-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 12px; }
          .summary-card, .prompt-block { background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 14px 16px; }
          .model-title { font-weight: 600; font-size: 15px; }
          .model-id { color: var(--muted); font-size: 12px; margin-bottom: 10px; }
          .stat-row { display: flex; justify-content: space-between; font-size: 13px; padding: 2px 0; }
          .prompt-block { margin-bottom: 16px; }
          .prompt-meta { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; margin-bottom: 8px; font-size: 12px; }
          .prompt-id { font-weight: 700; color: var(--accent); }
          .voice-pill, .source-pill, .badge { border: 1px solid var(--border); border-radius: 999px; padding: 2px 8px; font-size: 11px; color: var(--muted); }
          .badge.warn { color: var(--warn); border-color: var(--warn); }
          .badge.err { color: var(--err); border-color: var(--err); }
          blockquote { margin: 0 0 12px 0; padding: 10px 12px; border-left: 3px solid var(--accent); background: rgba(90,169,255,0.06); border-radius: 4px; font-size: 14px; }
          .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 12px; }
          .sample-card { border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; }
          .card-head { display: flex; justify-content: space-between; align-items: center; margin-bottom: 8px; font-size: 13px; }
          audio { width: 100%; height: 34px; margin-bottom: 8px; }
          .metrics { display: flex; flex-wrap: wrap; gap: 8px; font-size: 11px; color: var(--muted); }
          .err-msg { color: var(--err); font-size: 12px; margin: 4px 0 0 0; }
        </style>
        </head>
        <body>
          <header>
            <h1>Vitruvian Speaker — Voice Lab Comparison</h1>
            <div class="sub">Accelerator: \(escapeHTML(report.accelerator.displayLabel)) · Generated: \(escapeHTML(isoDate)) · Prompts: \(report.prompts.count)</div>
          </header>
          <section class="summary-grid">\(modelSummaries)</section>
          <main class="prompts">\(promptBlocks)</main>
        </body>
        </html>
        """
    }

    private static func escapeHTML(_ text: String) -> String {
        text
            .replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "'", with: "&#39;")
    }
}

// MARK: - Remote Python Scripts

public enum AIVoiceLabScript {
    public static func evalScript(manifestRemotePath: String, outputDirRemotePath: String) -> String {
        """
        import json
        import math
        import os
        import time

        import numpy as np
        import soundfile as sf
        import torch

        MANIFEST_PATH = "\(manifestRemotePath)"
        OUTPUT_DIR = "\(outputDirRemotePath)"
        TARGET_SR = 24000

        os.makedirs(OUTPUT_DIR, exist_ok=True)
        with open(MANIFEST_PATH, "r", encoding="utf-8") as f:
            manifest = json.load(f)

        prompts = manifest["prompts"]
        models = manifest["models"]
        accelerator = manifest.get("accelerator", "L4")

        def resample_24k(samples, sr):
            arr = np.asarray(samples, dtype=np.float32)
            if arr.ndim > 1:
                arr = np.mean(arr, axis=-1 if arr.shape[-1] <= 8 else 0)
            arr = np.reshape(arr, (-1,))
            if sr != TARGET_SR and len(arr) > 0:
                from scipy.signal import resample_poly
                g = math.gcd(int(sr), TARGET_SR)
                arr = resample_poly(arr, TARGET_SR // g, int(sr) // g).astype(np.float32)
            return np.clip(arr, -1.0, 1.0)

        def wav_metrics(samples):
            if len(samples) == 0:
                return 0.0, 0.0, -120.0, 0
            audio_sec = float(len(samples)) / float(TARGET_SR)
            pcm = (np.clip(samples, -1.0, 1.0) * 32767.0).astype("<i2")
            peak = float(np.max(np.abs(samples)))
            rms = float(np.sqrt(np.mean(np.square(samples))))
            rms_db = max(-120.0, 20.0 * math.log10(rms)) if rms > 0 else -120.0
            clipped = int(np.sum((pcm >= 32767) | (pcm <= -32768)))
            return audio_sec, peak, rms_db, clipped

        loaded = {}
        def get_qwen3(variant):
            key = ("qwen3", variant)
            if key not in loaded:
                from qwen_tts import Qwen3TTSModel
                repos = {
                    "custom": "Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice",
                    "base": "Qwen/Qwen3-TTS-12Hz-1.7B-Base",
                }
                loaded[key] = Qwen3TTSModel.from_pretrained(repos[variant], device_map="cuda:0", dtype=torch.bfloat16)
            return loaded[key]

        def get_omnivoice():
            if ("omnivoice",) not in loaded:
                from omnivoice import OmniVoice
                loaded[("omnivoice",)] = OmniVoice.from_pretrained("k2-fsa/OmniVoice", device_map="cuda:0", dtype=torch.bfloat16)
            return loaded[("omnivoice",)]

        def get_f5tts():
            if ("f5-tts",) not in loaded:
                from f5_tts.api import F5TTS
                loaded[("f5-tts",)] = F5TTS(device="cuda")
            return loaded[("f5-tts",)]

        results = []
        for prompt in prompts:
            pid = prompt["id"]
            text = prompt["text"]
            voice_id = prompt["voice_id"]
            speaker = prompt.get("voice_speaker") or "Aiden"
            ref_path = prompt.get("reference_remote_path")
            ref_text = prompt.get("reference_transcript") or ""

            for model_name in models:
                wav_name = f"{pid}__{model_name}.wav"
                wav_path = os.path.join(OUTPUT_DIR, wav_name)
                t0 = time.perf_counter()
                try:
                    if model_name == "qwen3-tts-bf16":
                        if ref_path:
                            m = get_qwen3("base")
                            wavs, sr = m.generate_voice_clone(text=text, language="English", ref_audio=ref_path, ref_text=ref_text)
                        else:
                            m = get_qwen3("custom")
                            wavs, sr = m.generate_custom_voice(text=text, language="English", speaker=speaker)
                        samples = resample_24k(wavs[0], sr)
                    elif model_name == "omnivoice":
                        m = get_omnivoice()
                        kw = {"text": text}
                        if ref_path:
                            kw["ref_audio"] = ref_path
                            kw["ref_text"] = ref_text
                        audio, sr = m.generate(**kw)
                        samples = resample_24k(audio, sr)
                    elif model_name == "f5-tts":
                        m = get_f5tts()
                        wav, sr, _ = m.infer(ref_file=ref_path or "", ref_text=ref_text, gen_text=text)
                        samples = resample_24k(wav, sr)
                    else:
                        raise ValueError(f"Unsupported model {model_name}")

                    gen_sec = time.perf_counter() - t0
                    sf.write(wav_path, samples, TARGET_SR, subtype="PCM_16", format="WAV")
                    audio_sec, peak, rms_db, clipped = wav_metrics(samples)
                    rtf = gen_sec / audio_sec if audio_sec > 0 else 0.0
                    results.append({
                        "prompt_id": pid,
                        "text": text,
                        "voice_id": voice_id,
                        "model": model_name,
                        "wav_filename": wav_name,
                        "generation_seconds": round(gen_sec, 4),
                        "audio_seconds": round(audio_sec, 4),
                        "rtf": round(rtf, 4),
                        "peak_amplitude": round(peak, 4),
                        "rms_db": round(rms_db, 2),
                        "clipped_samples": clipped,
                    })
                except Exception as exc:
                    gen_sec = time.perf_counter() - t0
                    sf.write(wav_path, np.zeros(1, dtype=np.float32), TARGET_SR, subtype="PCM_16", format="WAV")
                    results.append({
                        "prompt_id": pid,
                        "text": text,
                        "voice_id": voice_id,
                        "model": model_name,
                        "wav_filename": wav_name,
                        "generation_seconds": round(gen_sec, 4),
                        "audio_seconds": 0.0,
                        "rtf": 0.0,
                        "peak_amplitude": 0.0,
                        "rms_db": -120.0,
                        "clipped_samples": 0,
                        "error": str(exc),
                    })

        report = {
            "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
            "accelerator": accelerator,
            "models": models,
            "prompts": prompts,
            "results": results,
        }
        with open(os.path.join(OUTPUT_DIR, "report.json"), "w", encoding="utf-8") as f:
            json.dump(report, f, indent=2)
        print(f"eval_complete samples={len(results)}")
        """
    }

    public static func designScript(
        text: String,
        description: String,
        outputRemotePath: String
    ) -> String {
        let textB64 = Data(text.utf8).base64EncodedString()
        let descB64 = Data(description.utf8).base64EncodedString()
        return """
        import base64
        import math
        import numpy as np
        import soundfile as sf
        import torch
        from qwen_tts import Qwen3TTSModel

        text = base64.b64decode("\(textB64)").decode("utf-8")
        instruct = base64.b64decode("\(descB64)").decode("utf-8")
        model = Qwen3TTSModel.from_pretrained(
            "Qwen/Qwen3-TTS-12Hz-1.7B-VoiceDesign",
            device_map="cuda:0",
            dtype=torch.bfloat16,
        )
        wavs, sr = model.generate_voice_design(text=text, language="English", instruct=instruct)
        arr = np.asarray(wavs[0], dtype=np.float32)
        if arr.ndim > 1:
            arr = np.mean(arr, axis=-1 if arr.shape[-1] <= 8 else 0)
        arr = np.reshape(arr, (-1,))
        if sr != 24000 and len(arr) > 0:
            from scipy.signal import resample_poly
            g = math.gcd(int(sr), 24000)
            arr = resample_poly(arr, 24000 // g, int(sr) // g).astype(np.float32)
        sf.write("\(outputRemotePath)", np.clip(arr, -1.0, 1.0), 24000, subtype="PCM_16", format="WAV")
        print("design_complete")
        """
    }

    public static func cloneVerifyScript(
        refRemotePath: String,
        transcript: String,
        verificationText: String,
        model: ColabTTSModel,
        outputRemotePath: String
    ) -> String {
        let transcriptB64 = Data(transcript.utf8).base64EncodedString()
        let verifyB64 = Data(verificationText.utf8).base64EncodedString()
        return """
        import base64
        import math
        import numpy as np
        import soundfile as sf
        import torch

        ref_text = base64.b64decode("\(transcriptB64)").decode("utf-8")
        gen_text = base64.b64decode("\(verifyB64)").decode("utf-8")
        model_name = "\(model.rawValue)"

        if model_name == "qwen3-tts-bf16":
            from qwen_tts import Qwen3TTSModel
            m = Qwen3TTSModel.from_pretrained("Qwen/Qwen3-TTS-12Hz-1.7B-Base", device_map="cuda:0", dtype=torch.bfloat16)
            wavs, sr = m.generate_voice_clone(text=gen_text, language="English", ref_audio="\(refRemotePath)", ref_text=ref_text)
            audio = wavs[0]
        elif model_name == "omnivoice":
            from omnivoice import OmniVoice
            m = OmniVoice.from_pretrained("k2-fsa/OmniVoice", device_map="cuda:0", dtype=torch.bfloat16)
            audio, sr = m.generate(text=gen_text, ref_audio="\(refRemotePath)", ref_text=ref_text)
        else:
            from f5_tts.api import F5TTS
            m = F5TTS(device="cuda")
            audio, sr, _ = m.infer(ref_file="\(refRemotePath)", ref_text=ref_text, gen_text=gen_text)

        arr = np.asarray(audio, dtype=np.float32)
        if arr.ndim > 1:
            arr = np.mean(arr, axis=-1 if arr.shape[-1] <= 8 else 0)
        arr = np.reshape(arr, (-1,))
        if sr != 24000 and len(arr) > 0:
            from scipy.signal import resample_poly
            g = math.gcd(int(sr), 24000)
            arr = resample_poly(arr, 24000 // g, int(sr) // g).astype(np.float32)
        sf.write("\(outputRemotePath)", np.clip(arr, -1.0, 1.0), 24000, subtype="PCM_16", format="WAV")
        print("clone_verify_complete")
        """
    }
}

// MARK: - Voice Lab Runner

public enum AIVoiceLab {
    public static let cloneVerificationSentence = "Hello, this is a voice verification check."

    public static func run(
        _ command: VoiceLabCommand,
        profile: VitruvianSpeakerProfile,
        cli: ColabCLI = ColabCLI(),
        now: @escaping @Sendable () -> Date = { Date() }
    ) async -> CLIOutput {
        let store = AIVoiceStore(profile: profile)
        let clips = SpokenClipStore(profile: profile)
        let job = ColabEphemeralJob(cli: cli)

        switch command {
        case .eval(let flagged, let texts, let models, let voiceID, let accelerator, let outputDirectory):
            let outputURL = resolveEvalOutputDirectory(outputDirectory, profile: profile, now: now())
            return await eval(
                flagged: flagged,
                texts: texts,
                models: models,
                voiceID: voiceID,
                accelerator: accelerator,
                outputDirectory: outputURL,
                clips: clips,
                store: store,
                job: job,
                now: now
            )

        case .design(let name, let description, let accelerator, let model):
            return await design(
                name: name,
                description: description,
                accelerator: accelerator,
                model: model,
                store: store,
                job: job,
                now: now
            )

        case .clone(let name, let file, let transcript, let accelerator, let model):
            return await clone(
                name: name,
                file: file,
                transcript: transcript,
                accelerator: accelerator,
                model: model,
                store: store,
                job: job,
                now: now
            )
        }
    }

    /// Discovers flagged clips from `<data>/spoken-clips/flagged/*/clip.json` and builds prompt cases.
    public static func loadFlaggedCases(
        clips: SpokenClipStore,
        store: AIVoiceStore,
        voiceOverride: String? = nil,
        baselineCopyDirectory: URL? = nil
    ) -> [AIVoiceLabPromptCase] {
        let savedVoices = store.list()
        let records = clips.flagged()
        var cases: [AIVoiceLabPromptCase] = []
        for record in records {
            let effectiveVoiceID = voiceOverride ?? record.voiceID
            let choice = AIVoiceChoice.resolve(effectiveVoiceID, saved: savedVoices)
            let speaker: String?
            let refLocalPath: String?
            let refRemotePath: String?
            let refTranscript: String?

            switch choice {
            case .stock(let stock):
                speaker = stock.speaker
                refLocalPath = nil
                refRemotePath = nil
                refTranscript = nil
            case .saved(let entry):
                speaker = nil
                refLocalPath = store.referenceURL(entry.id).path
                refRemotePath = "/content/voicelab_ref_\(entry.id).wav"
                refTranscript = entry.transcript
            case .missing:
                speaker = AIVoiceStock.defaultVoice.speaker
                refLocalPath = nil
                refRemotePath = nil
                refTranscript = nil
            }

            var baselineRel: String?
            let sourceWAV = clips.flaggedRoot
                .appendingPathComponent(record.id, isDirectory: true)
                .appendingPathComponent(SpokenClipStore.receivedFileName)
            if FileManager.default.fileExists(atPath: sourceWAV.path) {
                if let baselineDir = baselineCopyDirectory {
                    try? FileManager.default.createDirectory(at: baselineDir, withIntermediateDirectories: true)
                    let targetName = "\(record.id)_baseline.wav"
                    let targetURL = baselineDir.appendingPathComponent(targetName)
                    if (try? Data(contentsOf: sourceWAV).write(to: targetURL)) != nil {
                        baselineRel = "baseline/\(targetName)"
                    }
                } else {
                    baselineRel = sourceWAV.path
                }
            }

            cases.append(AIVoiceLabPromptCase(
                id: record.id,
                text: record.text,
                voiceID: effectiveVoiceID,
                voiceSpeaker: speaker,
                referenceRemotePath: refRemotePath,
                referenceLocalPath: refLocalPath,
                referenceTranscript: refTranscript,
                source: record.source,
                originalOutcome: record.outcome?.rawValue,
                baselineRelativeWAV: baselineRel
            ))
        }
        return cases
    }

    public static func eval(
        flagged: Bool,
        texts: [String],
        models: [ColabTTSModel],
        voiceID: String?,
        accelerator: ColabAccelerator,
        outputDirectory: URL,
        clips: SpokenClipStore,
        store: AIVoiceStore,
        job: ColabEphemeralJob,
        now: @escaping @Sendable () -> Date = { Date() }
    ) async -> CLIOutput {
        guard accelerator.isGPU else {
            return .failure("Voice Lab eval requires a GPU accelerator (L4, A100, H100, T4, or G4).")
        }
        guard !models.isEmpty else {
            return .failure("Voice Lab eval requires at least one model.")
        }

        let fm = FileManager.default
        do {
            try fm.createDirectory(at: outputDirectory, withIntermediateDirectories: true)
        } catch {
            return .failure("Could not create Voice Lab output directory \(outputDirectory.path): \(error.localizedDescription)")
        }

        var cases: [AIVoiceLabPromptCase] = []
        if flagged {
            let baselineDir = outputDirectory.appendingPathComponent("baseline", isDirectory: true)
            cases += loadFlaggedCases(
                clips: clips,
                store: store,
                voiceOverride: voiceID,
                baselineCopyDirectory: baselineDir
            )
        }

        let savedVoices = store.list()
        let defaultVoice = voiceID ?? AIVoiceStock.defaultVoice.id
        for (idx, phrase) in texts.enumerated() {
            let choice = AIVoiceChoice.resolve(defaultVoice, saved: savedVoices)
            let speaker: String?
            let refLocalPath: String?
            let refRemotePath: String?
            let refTranscript: String?
            switch choice {
            case .stock(let stock):
                speaker = stock.speaker
                refLocalPath = nil
                refRemotePath = nil
                refTranscript = nil
            case .saved(let entry):
                speaker = nil
                refLocalPath = store.referenceURL(entry.id).path
                refRemotePath = "/content/voicelab_ref_\(entry.id).wav"
                refTranscript = entry.transcript
            case .missing:
                return .failure(AIVoiceError.voiceNotFound(defaultVoice).localizedDescription)
            }
            cases.append(AIVoiceLabPromptCase(
                id: String(format: "phrase-%03d", idx + 1),
                text: phrase,
                voiceID: defaultVoice,
                voiceSpeaker: speaker,
                referenceRemotePath: refRemotePath,
                referenceLocalPath: refLocalPath,
                referenceTranscript: refTranscript,
                source: "cli"
            ))
        }

        guard !cases.isEmpty else {
            return .failure("No flagged clips found in \(clips.flaggedRoot.path); flag an announcement with --sounded-wrong or pass --text \"...\".")
        }

        let manifestURL = outputDirectory.appendingPathComponent("eval_manifest.json")
        let manifestPayload: [String: Any] = [
            "accelerator": accelerator.shortLabel,
            "models": models.map(\.rawValue),
            "prompts": cases.map { item -> [String: Any] in
                var dict: [String: Any] = [
                    "id": item.id,
                    "text": item.text,
                    "voice_id": item.voiceID,
                ]
                if let speaker = item.voiceSpeaker { dict["voice_speaker"] = speaker }
                if let refRemote = item.referenceRemotePath { dict["reference_remote_path"] = refRemote }
                if let refText = item.referenceTranscript { dict["reference_transcript"] = refText }
                if let source = item.source { dict["source"] = source }
                if let outcome = item.originalOutcome { dict["original_outcome"] = outcome }
                return dict
            },
        ]

        do {
            let manifestData = try JSONSerialization.data(withJSONObject: manifestPayload, options: [.prettyPrinted, .sortedKeys])
            try manifestData.write(to: manifestURL)
        } catch {
            return .failure("Could not write eval manifest: \(error.localizedDescription)")
        }

        var uploads: [ColabFileTransfer] = [
            ColabFileTransfer(localPath: manifestURL.path, remotePath: "/content/eval_manifest.json"),
        ]
        var seenRefs = Set<String>()
        for c in cases {
            if let local = c.referenceLocalPath, let remote = c.referenceRemotePath, seenRefs.insert(remote).inserted {
                uploads.append(ColabFileTransfer(localPath: local, remotePath: remote))
            }
        }

        let remoteOutDir = "/content/voicelab_out"
        var downloads: [ColabFileTransfer] = [
            ColabFileTransfer(
                localPath: outputDirectory.appendingPathComponent("report.json").path,
                remotePath: "\(remoteOutDir)/report.json"
            ),
        ]
        for c in cases {
            for model in models {
                let wavName = "\(c.id)__\(model.rawValue).wav"
                downloads.append(ColabFileTransfer(
                    localPath: outputDirectory.appendingPathComponent(wavName).path,
                    remotePath: "\(remoteOutDir)/\(wavName)"
                ))
            }
        }

        var pipSet = Set<String>()
        var pipPackages: [String] = []
        for model in models {
            for pkg in model.pipPackages where pipSet.insert(pkg).inserted {
                pipPackages.append(pkg)
            }
        }

        let jobConfig = ColabEphemeralJobConfig(
            sessionNamePrefix: "vitruvian-voicelab-eval",
            accelerator: accelerator,
            highMem: accelerator.supportsHighMemory,
            uploads: uploads,
            pipPackages: pipPackages,
            inlinePython: AIVoiceLabScript.evalScript(
                manifestRemotePath: "/content/eval_manifest.json",
                outputDirRemotePath: remoteOutDir
            ),
            downloads: downloads
        )

        do {
            _ = try await job.run(jobConfig)
            let reportURL = outputDirectory.appendingPathComponent("report.json")
            let rawReport = try Data(contentsOf: reportURL)
            let decoded = try decoder.decode(AIVoiceLabReport.self, from: rawReport)
            let enrichedResults = enrichResultsWithLocalWAVMetrics(
                decoded.results,
                in: outputDirectory
            )
            let finalReport = AIVoiceLabReport(
                createdAt: now(),
                accelerator: accelerator,
                models: models,
                prompts: cases,
                results: enrichedResults
            )
            try encoder.encode(finalReport).write(to: reportURL)

            let html = AIVoiceLabHTMLReport.render(report: finalReport)
            let htmlURL = outputDirectory.appendingPathComponent("index.html")
            try Data(html.utf8).write(to: htmlURL)

            return CLIOutput(stdout: [
                "Voice Lab evaluation complete (\(cases.count) prompts across \(models.map(\.rawValue).joined(separator: ", ")) on \(accelerator.shortLabel)).",
                "Report JSON: \(reportURL.path)",
                "Side-by-side player: \(htmlURL.path)",
            ])
        } catch {
            return .failure(error.localizedDescription)
        }
    }

    public static func design(
        name: String,
        description: String,
        accelerator: ColabAccelerator,
        model: ColabTTSModel = .qwen3TtsBf16,
        store: AIVoiceStore,
        job: ColabEphemeralJob,
        now: @escaping @Sendable () -> Date = { Date() }
    ) async -> CLIOutput {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedDesc = description.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else { return .failure(AIVoiceError.emptyName.localizedDescription) }
        guard !trimmedDesc.isEmpty else { return .failure("Give a description for the voice.") }
        guard model.supportsVoiceDesign else {
            return .failure("Voice design is supported only with qwen3-tts-bf16.")
        }

        let scratchDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("voicelab-design-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: scratchDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratchDir) }

        let localDesignedWAV = scratchDir.appendingPathComponent("designed.wav")
        let remoteDesignedWAV = "/content/designed.wav"

        let config = ColabEphemeralJobConfig(
            sessionNamePrefix: "vitruvian-voicelab-design",
            accelerator: accelerator,
            highMem: accelerator.supportsHighMemory,
            pipPackages: model.pipPackages,
            inlinePython: AIVoiceLabScript.designScript(
                text: AIVoiceCommand.referenceSentence,
                description: trimmedDesc,
                outputRemotePath: remoteDesignedWAV
            ),
            downloads: [
                ColabFileTransfer(localPath: localDesignedWAV.path, remotePath: remoteDesignedWAV),
            ]
        )

        do {
            _ = try await job.run(config)
            let rawWAV = try Data(contentsOf: localDesignedWAV)
            let wav = try AIVoiceCommands.normalized(designedWAV: rawWAV)
            let entry = try store.save(
                name: trimmedName,
                transcript: AIVoiceCommand.referenceSentence,
                source: .designed,
                description: trimmedDesc,
                wav: wav,
                now: now()
            )
            let duration = AIVoiceClip.duration(ofWAV: wav) ?? 0
            return CLIOutput(stdout: [
                String(format: "Saved the AI voice \"%@\" as %@ (%.1f s reference clip via Colab %@).",
                       entry.name, entry.id, duration, accelerator.shortLabel),
                "Choose it in Settings, or: \(AIVoiceCommands.applyHint(voiceID: entry.id))",
            ])
        } catch {
            return .failure(error.localizedDescription)
        }
    }

    public static func clone(
        name: String,
        file: String,
        transcript: String,
        accelerator: ColabAccelerator,
        model: ColabTTSModel = .qwen3TtsBf16,
        store: AIVoiceStore,
        job: ColabEphemeralJob,
        now: @escaping @Sendable () -> Date = { Date() }
    ) async -> CLIOutput {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedTranscript = transcript.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else { return .failure(AIVoiceError.emptyName.localizedDescription) }
        guard !trimmedTranscript.isEmpty else { return .failure(AIVoiceError.emptyTranscript.localizedDescription) }
        guard model.supportsVoiceClone else {
            return .failure("Voice cloning is not supported on \(model.rawValue).")
        }

        let sourceURL = URL(fileURLWithPath: (file as NSString).expandingTildeInPath)
        let refWAV: Data
        do {
            refWAV = try AIVoiceClip.referenceWAV(from: sourceURL)
        } catch {
            return .failure(error.localizedDescription)
        }

        let scratchDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("voicelab-clone-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: scratchDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratchDir) }

        let localRefWAV = scratchDir.appendingPathComponent("ref.wav")
        let localPreviewWAV = scratchDir.appendingPathComponent("preview.wav")
        let remoteRefWAV = "/content/clone_ref.wav"
        let remotePreviewWAV = "/content/clone_preview.wav"

        do {
            try refWAV.write(to: localRefWAV)
            let config = ColabEphemeralJobConfig(
                sessionNamePrefix: "vitruvian-voicelab-clone",
                accelerator: accelerator,
                highMem: accelerator.supportsHighMemory,
                uploads: [
                    ColabFileTransfer(localPath: localRefWAV.path, remotePath: remoteRefWAV),
                ],
                pipPackages: model.pipPackages,
                inlinePython: AIVoiceLabScript.cloneVerifyScript(
                    refRemotePath: remoteRefWAV,
                    transcript: trimmedTranscript,
                    verificationText: cloneVerificationSentence,
                    model: model,
                    outputRemotePath: remotePreviewWAV
                ),
                downloads: [
                    ColabFileTransfer(localPath: localPreviewWAV.path, remotePath: remotePreviewWAV),
                ]
            )
            _ = try await job.run(config)
            let previewData = try Data(contentsOf: localPreviewWAV)
            guard let previewSeconds = AIVoiceClip.duration(ofWAV: previewData), previewSeconds > 0 else {
                throw AIVoiceError.noAudio
            }

            let entry = try store.save(
                name: trimmedName,
                transcript: trimmedTranscript,
                source: .recorded,
                wav: refWAV,
                now: now()
            )
            let refSeconds = AIVoiceClip.duration(ofWAV: refWAV) ?? 0
            return CLIOutput(stdout: [
                String(format: "Saved the AI voice \"%@\" as %@ (%.1f s reference clip; Colab %@ preview %.1f s on %@).",
                       entry.name, entry.id, refSeconds, accelerator.shortLabel, previewSeconds, model.rawValue),
                "Choose it in Settings, or: \(AIVoiceCommands.applyHint(voiceID: entry.id))",
            ])
        } catch {
            return .failure(error.localizedDescription)
        }
    }

    static func enrichResultsWithLocalWAVMetrics(
        _ results: [AIVoiceLabSampleResult],
        in outputDirectory: URL
    ) -> [AIVoiceLabSampleResult] {
        results.map { item in
            guard item.error == nil else { return item }
            let wavURL = outputDirectory.appendingPathComponent(item.wavFilename)
            guard let wavData = try? Data(contentsOf: wavURL),
                  let metrics = AIVoiceLabAudioMetrics.analyze(wavData: wavData) else {
                return item
            }
            var updated = item
            updated.audioSeconds = metrics.audioSeconds
            updated.peakAmplitude = metrics.peakAmplitude
            updated.rmsDB = metrics.rmsDB
            updated.clippedSamples = metrics.clippedSamples
            if metrics.audioSeconds > 0 {
                updated.rtf = item.generationSeconds / metrics.audioSeconds
            }
            return updated
        }
    }

    static func resolveEvalOutputDirectory(
        _ outputDirectory: String?,
        profile: VitruvianSpeakerProfile,
        now: Date
    ) -> URL {
        if let outputDirectory, !outputDirectory.isEmpty {
            return URL(fileURLWithPath: (outputDirectory as NSString).expandingTildeInPath, isDirectory: true)
        }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = TimeZone(secondsFromGMT: 0)
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        return profile.voiceLabURL.appendingPathComponent("eval-\(formatter.string(from: now))", isDirectory: true)
    }

    static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        e.dateEncodingStrategy = .iso8601
        return e
    }()

    static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()
}
