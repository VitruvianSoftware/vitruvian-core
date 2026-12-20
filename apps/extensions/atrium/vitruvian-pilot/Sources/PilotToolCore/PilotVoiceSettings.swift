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

/// Where Pilot's non-Live spoken replies (`say` and Guide answer cards) play
/// when the "Speak replies aloud" preference is enabled.
public enum PilotVoiceOutput: String, Codable, CaseIterable, Equatable, Sendable {
    /// Use Vitruvian Speaker whenever installed on this Mac (sharing its Qwen3-TTS,
    /// Gemini TTS, or custom voices); fall back to this Mac's built-in voice otherwise.
    case auto
    /// Prefer Vitruvian Speaker (with automatic fallback to Mac speech if unavailable or failing).
    case vitruvianSpeaker = "vitruvian-speaker"
    /// Always speak with this Mac's built-in `AVSpeechSynthesizer`.
    case macSystem = "mac-system"

    public var title: String {
        switch self {
        case .auto:
            return "Auto (Vitruvian Speaker when installed)"
        case .vitruvianSpeaker:
            return "Vitruvian Speaker (AI / Gemini / custom voices)"
        case .macSystem:
            return "Mac system voice (built-in)"
        }
    }

    public var summary: String {
        switch self {
        case .auto:
            return "Routes spoken replies to Vitruvian Speaker whenever installed so you get your configured local AI or Gemini voice, falling back to this Mac's voice if unavailable."
        case .vitruvianSpeaker:
            return "Speaks through Vitruvian Speaker (--no-history --say) using your configured Qwen3-TTS, Gemini, or custom voice, with automatic fallback to this Mac's voice on error."
        case .macSystem:
            return "Always speaks replies directly on this Mac using macOS speech synthesis."
        }
    }
}

/// Persistent Voice Output settings stored atomically at `<ToolData>/voice/settings.json`.
public struct PilotVoiceSettings: Codable, Equatable, Sendable {
    public var output: PilotVoiceOutput = .auto

    public init(output: PilotVoiceOutput = .auto) {
        self.output = output
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let raw = try container.decodeIfPresent(String.self, forKey: .output)
        self.output = raw.flatMap(PilotVoiceOutput.init(rawValue:)) ?? .auto
    }

    /// Resolves which backend will handle non-Live spoken replies given whether
    /// Vitruvian Speaker is installed at `speakerExecutablePath`.
    public func resolve(speakerExecutablePath: String?) -> PilotVoiceResolution {
        let path = speakerExecutablePath?.trimmingCharacters(in: .whitespacesAndNewlines)
        let availablePath = path.flatMap { $0.isEmpty ? nil : $0 }
        switch output {
        case .auto:
            if let exec = availablePath {
                return PilotVoiceResolution(
                    backend: .vitruvianSpeaker(executablePath: exec),
                    speakerAvailable: true,
                    summary: "Vitruvian Speaker (auto-detected)"
                )
            }
            return PilotVoiceResolution(
                backend: .macSystem,
                speakerAvailable: false,
                summary: "Mac system voice (Vitruvian Speaker not detected)"
            )
        case .vitruvianSpeaker:
            if let exec = availablePath {
                return PilotVoiceResolution(
                    backend: .vitruvianSpeaker(executablePath: exec),
                    speakerAvailable: true,
                    summary: "Vitruvian Speaker"
                )
            }
            return PilotVoiceResolution(
                backend: .macSystem,
                speakerAvailable: false,
                summary: "Mac system voice (install Vitruvian Speaker in Atrium to use AI voices)"
            )
        case .macSystem:
            return PilotVoiceResolution(
                backend: .macSystem,
                speakerAvailable: availablePath != nil,
                summary: "Mac system voice"
            )
        }
    }
}

/// Resolved spoken-reply output backend for the current Mac.
public struct PilotVoiceResolution: Equatable, Sendable {
    public enum Backend: Equatable, Sendable {
        case vitruvianSpeaker(executablePath: String)
        case macSystem
    }

    public var backend: Backend
    public var speakerAvailable: Bool
    public var summary: String

    public init(backend: Backend, speakerAvailable: Bool, summary: String) {
        self.backend = backend
        self.speakerAvailable = speakerAvailable
        self.summary = summary
    }

    public var usesVitruvianSpeaker: Bool {
        if case .vitruvianSpeaker = backend { return true }
        return false
    }

    public var speakerExecutablePath: String? {
        if case let .vitruvianSpeaker(path) = backend { return path }
        return nil
    }
}

/// Atomic file store for `<ToolData>/voice/settings.json`.
public final class PilotVoiceSettingsStore {
    public let directory: URL
    public let fileURL: URL

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("voice", isDirectory: true)
        self.fileURL = directory.appendingPathComponent("settings.json")
    }

    public func load() -> PilotVoiceSettings {
        guard let data = try? Data(contentsOf: fileURL),
              let decoded = try? JSONDecoder().decode(PilotVoiceSettings.self, from: data)
        else {
            return PilotVoiceSettings()
        }
        return decoded
    }

    @discardableResult
    public func save(_ settings: PilotVoiceSettings) throws -> URL {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(settings)
        try data.write(to: fileURL, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
        return fileURL
    }
}

/// Panel view-model state for Voice Output settings in Atrium's Pilot Settings panel.
public struct PilotVoicePanelState: Equatable, Sendable {
    public var settings: PilotVoiceSettings
    public var speakRepliesEnabled: Bool
    public var speakerExecutablePath: String?
    public var statusMessage: String?
    public var dryRun: Bool

    public init(
        settings: PilotVoiceSettings = PilotVoiceSettings(),
        speakRepliesEnabled: Bool = false,
        speakerExecutablePath: String? = nil,
        statusMessage: String? = nil,
        dryRun: Bool = false
    ) {
        self.settings = settings
        self.speakRepliesEnabled = speakRepliesEnabled
        self.speakerExecutablePath = speakerExecutablePath
        self.statusMessage = statusMessage
        self.dryRun = dryRun
    }

    public var resolution: PilotVoiceResolution {
        settings.resolve(speakerExecutablePath: speakerExecutablePath)
    }
}
