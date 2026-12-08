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

// The AI voice on this Mac (`local_engine: ai`): Qwen3-TTS, an open speech
// model, run by the Python package mlx-audio in a private environment
// (`AIVoiceRuntime`) and spoken through `AIVoiceSpeaker`. This file holds
// the pure parts: which Macs can run it, its voices, and the requests sent
// to the local server. Nothing here touches the disk or the network.

// MARK: - Which Macs can run it

/// MLX, which runs the model, works on Apple silicon only.
public enum AIVoicePlatform {
    /// True on Apple silicon, also when this program runs under Rosetta.
    public static let isSupported: Bool = supports(arm64: hardwareIsARM64())

    /// The rule, apart from asking the hardware: Apple silicon only,
    /// unless an opt-in Colab TTS work session is active.
    public static func supports(arm64: Bool) -> Bool { arm64 }

    /// Whether AI voice is available given hardware support or an active Colab session.
    public static func supports(arm64: Bool, colabSessionActive: Bool) -> Bool {
        arm64 || colabSessionActive
    }

    /// True on Apple silicon or when `profile` has an active, non-expired Colab TTS session.
    public static func isSupported(profile: VitruvianSpeakerProfile) -> Bool {
        supports(arm64: isSupported, colabSessionActive: ColabTTSSessionManager.hasActiveSession(profile: profile))
    }

    /// What is said where the AI voice was chosen on a Mac that cannot run it.
    public static let unsupportedNote =
        "The AI voice needs a Mac with Apple silicon, so this Mac speaks in the Apple voice instead."

    /// `hw.optional.arm64` is 1 on Apple silicon, whatever architecture
    /// this program was built for.
    static func hardwareIsARM64() -> Bool {
        var value: Int32 = 0
        var size = MemoryLayout<Int32>.size
        if sysctlbyname("hw.optional.arm64", &value, &size, nil, 0) == 0 { return value == 1 }
        #if arch(arm64)
        return true
        #else
        return false
        #endif
    }
}

// MARK: - The models

/// The three Qwen3-TTS models, by their Hugging Face ids. Each is about
/// 2.3 GB (4-bit quantized), downloaded the first time it is used.
public enum AIVoiceModel: String, CaseIterable, Sendable {
    /// Stock speakers, chosen by name.
    case stock = "mlx-community/Qwen3-TTS-12Hz-1.7B-CustomVoice-4bit"
    /// Any voice, copied from a short reference clip and its transcript.
    case clone = "mlx-community/Qwen3-TTS-12Hz-1.7B-Base-4bit"
    /// A new voice from a written description.
    case design = "mlx-community/Qwen3-TTS-12Hz-1.7B-VoiceDesign-4bit"

    public var id: String { rawValue }

    /// The exact Hugging Face commit each model is loaded at, so a change
    /// upstream never changes what this Mac runs (looked up on
    /// huggingface.co: each repository's `sha`, last changed 2026-01-25).
    public var revision: String {
        switch self {
        case .stock: return "f35faf19b0cc2160865af64ecf0f22f83d335135"
        case .clone: return "37e955a1deb861c088ae5f3a67043185f3d1a60c"
        case .design: return "5c390979e4b93af5f2932f90742ca99c7dd04687"
        }
    }

    /// The model's folder in the Hugging Face download cache.
    public var cacheFolderName: String { "models--" + rawValue.replacingOccurrences(of: "/", with: "--") }
}

/// The audio the server streams: 16-bit signed little-endian PCM, mono, at
/// Qwen3-TTS's 24 kHz (`Qwen3TTSConfig.sample_rate` in mlx-audio 0.6.8; the
/// server sends no header that says so).
public enum AIVoiceAudio {
    public static let sampleRate = 24_000
    public static let channels = 1
    public static let bytesPerSample = 2

    /// Seconds of audio in `bytes` of that PCM.
    public static func seconds(ofPCMBytes bytes: Int) -> Double {
        Double(bytes) / Double(sampleRate * channels * bytesPerSample)
    }
}

// MARK: - The voices

/// A stock speaker of the CustomVoice model. The model has nine
/// (`talker_config.spk_id`); Qwen lists Ryan and Aiden as English
/// speakers, and Serena (a Chinese speaker) was heard speaking English
/// well on the dev Mac. The others are left out.
public struct AIVoiceStock: Sendable, Equatable, Identifiable {
    /// The stored id (`ai_voice`).
    public let id: String
    /// The name the server takes as `voice`.
    public let speaker: String
    public let label: String

    public static let aiden = AIVoiceStock(id: "aiden", speaker: "Aiden", label: "Aiden · Sunny American man")
    public static let ryan = AIVoiceStock(id: "ryan", speaker: "Ryan", label: "Ryan · Lively man")
    public static let serena = AIVoiceStock(id: "serena", speaker: "Serena", label: "Serena · Warm, gentle woman")

    public static let all: [AIVoiceStock] = [aiden, ryan, serena]
    public static let defaultVoice = aiden

    public static func named(_ id: String) -> AIVoiceStock? { all.first { $0.id == id } }
}

/// What an `ai_voice` id stands for.
public enum AIVoiceChoice: Equatable, Sendable {
    case stock(AIVoiceStock)
    case saved(AIVoiceEntry)
    /// A saved voice that is not (or no longer) in the library.
    case missing(String)

    public static func resolve(_ id: String, saved: [AIVoiceEntry]) -> AIVoiceChoice {
        if let stock = AIVoiceStock.named(id) { return .stock(stock) }
        if let entry = saved.first(where: { $0.id == id }) { return .saved(entry) }
        return .missing(id)
    }

    /// The model this voice needs; nil for a missing voice.
    public var model: AIVoiceModel? {
        switch self {
        case .stock: return .stock
        case .saved: return .clone
        case .missing: return nil
        }
    }

    public var displayName: String {
        switch self {
        case .stock(let stock): return stock.speaker
        case .saved(let entry): return entry.name
        case .missing(let id): return id
        }
    }
}

/// What the settings catalog needs to know about AI voices: whether this
/// Mac can run them, and the saved voices to offer after the stock ones.
public struct AIVoiceOptions: Sendable, Equatable {
    public var supported: Bool
    public var saved: [AIVoiceEntry]

    public init(supported: Bool = AIVoicePlatform.isSupported, saved: [AIVoiceEntry] = []) {
        self.supported = supported
        self.saved = saved
    }

    /// This Mac, with no saved voices read.
    public static var standard: AIVoiceOptions { AIVoiceOptions() }

    /// Stock voices, then saved ones; the current id first when it is
    /// neither, so the picker still shows what is set.
    public func choices(current: String) -> [(value: String, label: String)] {
        var options = AIVoiceStock.all.map { (value: $0.id, label: $0.label) }
        for entry in saved where !options.contains(where: { $0.value == entry.id }) {
            options.append((value: entry.id, label: entry.pickerLabel))
        }
        if !options.contains(where: { $0.value == current }) {
            options.insert((value: current, label: "\(current) (not found; the Mac voice speaks)"), at: 0)
        }
        return options
    }
}

// MARK: - Requests to the local server

/// The JSON bodies for mlx-audio's `POST /v1/audio/speech`.
public enum AIVoiceRequest {
    /// How often the server sends audio while it speaks, in seconds of
    /// audio. 0.32 s gave the first audio in 0.26 s on the dev Mac.
    public static let streamingInterval = 0.32
    /// Qwen3-TTS's language name. The server's default (`"a"`, Kokoro's
    /// American English) means nothing to Qwen3-TTS.
    public static let language = "english"

    /// A stock speaker, streamed as PCM; at most `maxTokens` frames when given.
    public static func stock(_ text: String, speaker: String, maxTokens: Int? = nil) -> [String: Any] {
        streaming(text, model: .stock, maxTokens: maxTokens, extra: ["voice": speaker])
    }

    /// A saved voice, copied from its reference clip, streamed as PCM. The
    /// Base model must not be sent a `voice`.
    public static func clone(_ text: String, referenceAudio: URL, referenceText: String,
                             maxTokens: Int? = nil) -> [String: Any] {
        streaming(text, model: .clone, maxTokens: maxTokens,
                  extra: ["ref_audio": referenceAudio.path, "ref_text": referenceText])
    }

    /// A designed voice reading `text`, as one WAV: the reference clip that
    /// makes the design a reusable voice.
    public static func design(_ text: String, description: String) -> [String: Any] {
        [
            "model": AIVoiceModel.design.id,
            "input": text,
            "instruct": description,
            "lang_code": language,
            "response_format": "wav",
            "stream": false,
        ]
    }

    /// The body for `text` in `choice`, asking for no more audio than the
    /// text's allowance (`AIVoiceSpeed.allowance`); nil for a missing voice.
    public static func speech(_ text: String, choice: AIVoiceChoice, store: AIVoiceStore) -> [String: Any]? {
        let tokens = AIVoiceSpeed.allowance(for: text, choice: choice, store: store).tokens
        switch choice {
        case .stock(let stock):
            return Self.stock(text, speaker: stock.speaker, maxTokens: tokens)
        case .saved(let entry):
            return clone(text, referenceAudio: store.referenceURL(entry.id), referenceText: entry.transcript,
                         maxTokens: tokens)
        case .missing:
            return nil
        }
    }

    /// The body for `text` in `choice` sent to a remote Colab TTS server.
    /// For saved/cloned voices, local `reference.wav` paths do not exist on Colab,
    /// so `ref_audio_base64` is embedded alongside `ref_text`.
    public static func remoteSpeech(
        _ text: String,
        choice: AIVoiceChoice,
        store: AIVoiceStore,
        model: ColabTTSModel
    ) throws -> [String: Any]? {
        let tokens = AIVoiceSpeed.allowance(for: text, choice: choice, store: store).tokens
        var body: [String: Any] = [
            "model": model.rawValue,
            "input": text,
            "lang_code": language,
            "response_format": "pcm",
            "stream": true,
            "streaming_interval": streamingInterval,
            "max_tokens": tokens,
        ]
        switch choice {
        case .stock(let stock):
            body["voice"] = stock.speaker
            return body
        case .saved(let entry):
            let refURL = store.referenceURL(entry.id)
            let wavData = try Data(contentsOf: refURL)
            body["ref_audio_base64"] = wavData.base64EncodedString()
            body["ref_text"] = entry.transcript
            return body
        case .missing:
            return nil
        }
    }

    /// A designed voice reading `text` on a remote Colab TTS server, returning one WAV.
    public static func remoteDesign(
        _ text: String,
        description: String,
        model: ColabTTSModel = .qwen3TtsBf16
    ) -> [String: Any] {
        [
            "model": model.rawValue,
            "input": text,
            "instruct": description,
            "lang_code": language,
            "response_format": "wav",
            "stream": false,
        ]
    }

    private static func streaming(_ text: String, model: AIVoiceModel, maxTokens: Int?,
                                  extra: [String: Any]) -> [String: Any] {
        var body: [String: Any] = [
            "model": model.id,
            "input": text,
            "lang_code": language,
            "response_format": "pcm",
            "stream": true,
            "streaming_interval": streamingInterval,
        ]
        if let maxTokens { body["max_tokens"] = maxTokens }
        for (key, value) in extra { body[key] = value }
        return body
    }

    /// `body` as a POST to `base`'s speech endpoint.
    public static func urlRequest(base: URL, body: [String: Any], timeout: TimeInterval) throws -> URLRequest {
        var request = URLRequest(url: base.appendingPathComponent("v1/audio/speech"), timeoutInterval: timeout)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: body, options: [.sortedKeys])
        return request
    }
}

// MARK: - Errors

public enum AIVoiceError: LocalizedError, Equatable {
    case unsupported
    /// Not ready yet: installing, downloading or starting.
    case notReady(String)
    case voiceNotFound(String)
    case server(String)
    case noAudio
    /// No audio within `AIVoiceSpeaker.firstAudioTimeout`.
    case firstAudioTimedOut(Double)
    /// It failed after some of it had been heard.
    case interrupted(String)
    case timedOut
    case clipTooShort(Double)
    case clipTooLong(Double)
    /// The sample a voice design made came out too long to be a reference clip.
    case designedClipTooLong(Double)
    /// The sample a voice design made came out too short to be a reference clip.
    case designedClipTooShort(Double)
    case clipUnreadable(String)
    case emptyTranscript
    case emptyName
    case install(String)
    case checksumMismatch

    public var errorDescription: String? {
        switch self {
        case .unsupported: return AIVoicePlatform.unsupportedNote
        case .notReady(let why): return why
        case .voiceNotFound(let id): return "The AI voice \"\(id)\" is not in the voice library."
        case .server(let why): return "The AI voice server failed: \(why)"
        case .noAudio: return "The AI voice sent no audio."
        case .firstAudioTimedOut(let seconds):
            return String(format: "The AI voice sent no audio within %.0f seconds.", seconds)
        case .interrupted(let why): return "The AI voice stopped partway: \(why)"
        case .timedOut: return "The AI voice did not finish in time."
        case .clipTooShort(let seconds):
            return String(format: "The clip is %.1f seconds long; it needs at least %.0f seconds of speech.",
                          seconds, AIVoiceClip.minimumSeconds)
        case .clipTooLong(let seconds):
            return String(format: "The clip is %.1f seconds long; it can be at most %.0f seconds. Give a clip of up to %.0f seconds and the exact words spoken in it: the voice is copied from the clip and its transcript together, so they must match.",
                          seconds, AIVoiceClip.maximumSeconds, AIVoiceClip.maximumSeconds)
        case .designedClipTooLong(let seconds):
            return String(format: "The designed voice's sample came out %.1f seconds long, and a reference clip can be at most %.0f. A description that asks for very slow speech can do this: try again with a different description.",
                          seconds, AIVoiceClip.maximumSeconds)
        case .designedClipTooShort(let seconds):
            return String(format: "The designed voice's sample came out only %.1f seconds long, and a reference clip needs at least %.0f seconds of speech. Try again with a different description.",
                          seconds, AIVoiceClip.minimumSeconds)
        case .clipUnreadable(let why): return "The audio file could not be read: \(why)"
        case .emptyTranscript: return "The transcript is empty; give the exact words spoken in the clip."
        case .emptyName: return "Give the voice a name."
        case .install(let why): return "Setting up the AI voice failed: \(why)"
        case .checksumMismatch: return "The downloaded uv did not match its expected checksum, so it was not run."
        }
    }
}
