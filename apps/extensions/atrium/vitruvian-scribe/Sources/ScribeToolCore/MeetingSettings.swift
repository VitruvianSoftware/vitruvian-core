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

/// How long a meeting is kept. Expired meetings go to the Trash with their audio and a
/// Markdown copy of the transcript; an exported Markdown file is never touched.
public enum MeetingRetention: String, Codable, Equatable, Sendable, CaseIterable {
    case forever
    case day
    case week
    case month
    case quarter
    case year

    public var interval: TimeInterval? {
        switch self {
        case .forever: return nil
        case .day: return 86_400
        case .week: return 7 * 86_400
        case .month: return 30 * 86_400
        case .quarter: return 90 * 86_400
        case .year: return 365 * 86_400
        }
    }

    public var title: String {
        switch self {
        case .forever: return "Forever"
        case .day: return "1 day"
        case .week: return "7 days"
        case .month: return "30 days"
        case .quarter: return "90 days"
        case .year: return "1 year"
        }
    }

    /// Meetings old enough to expire at `now`: finished ones only, counted from when they ended.
    public func expired(_ meetings: [MeetingRecord], now: Date) -> [MeetingRecord] {
        guard let interval else { return [] }
        return meetings.filter { meeting in
            switch meeting.status {
            case .recording, .processing:
                return false
            case .ready, .failed, .interrupted:
                let ended = meeting.endedAt ?? meeting.startedAt
                return now.timeIntervalSince(ended) >= interval
            }
        }
    }
}

/// What Scribe does when a call app starts using the microphone.
public enum MeetingDetectionMode: String, Codable, Equatable, Sendable, CaseIterable {
    case offer
    case record
    case off

    public var title: String {
        switch self {
        case .offer: return "Ask to record"
        case .record: return "Record automatically"
        case .off: return "Don't watch for calls"
        }
    }
}

/// Who writes meeting notes.
public enum SummaryProviderKind: String, Codable, Equatable, Sendable, CaseIterable {
    /// Apple Intelligence when this Mac has it, otherwise nothing: never a cloud provider by itself.
    case automatic
    case appleIntelligence
    case claudeCode
    case antigravity
    case anthropic
    case openAI
    case gemini
    case openRouter
    case omlx
    case ollama
    case off

    public var title: String {
        switch self {
        case .automatic: return "Automatic (Apple Intelligence)"
        case .appleIntelligence: return "Apple Intelligence (on this Mac)"
        case .claudeCode: return "Claude Code (your subscription)"
        case .antigravity: return "Antigravity (your subscription)"
        case .anthropic: return "Anthropic API key"
        case .openAI: return "OpenAI API key"
        case .gemini: return "Google Gemini API key"
        case .openRouter: return "OpenRouter API key"
        case .omlx: return "oMLX (local)"
        case .ollama: return "Ollama (local)"
        case .off: return "Off"
        }
    }

    /// The model used when the person has not named one. Empty: the CLI's own default or auto-discovered.
    public var defaultModel: String {
        switch self {
        case .anthropic: return "claude-opus-5-5"
        case .openAI: return "gpt-5-mini"
        case .gemini: return "gemini-2.5-flash"
        case .openRouter: return "openrouter/auto"
        case .ollama: return "llama3.2"
        case .automatic, .appleIntelligence, .claudeCode, .antigravity, .omlx, .off: return ""
        }
    }

    /// Whether a model name can be chosen.
    public var hasModelChoice: Bool {
        switch self {
        case .automatic, .appleIntelligence, .off: return false
        default: return true
        }
    }

    /// The `SecretStore` key holding this provider's API key, if it takes one.
    public var secretKey: String? {
        switch self {
        case .anthropic: return "anthropic"
        case .openAI: return "openai"
        case .gemini: return "gemini"
        case .openRouter: return "openrouter"
        case .omlx: return "omlx"
        default: return nil
        }
    }

    /// Whether an API key must be configured in `SecretStore` or environment variables.
    /// `omlx` accepts an optional key (auto-read from `~/.omlx/settings.json` or unauthenticated on loopback).
    public var requiresAPIKey: Bool {
        switch self {
        case .anthropic, .openAI, .gemini, .openRouter: return true
        default: return false
        }
    }

    /// Environment variables read when no key is saved (the command line and MCP server).
    public var environmentKeys: [String] {
        switch self {
        case .anthropic: return ["ANTHROPIC_API_KEY"]
        case .openAI: return ["OPENAI_API_KEY"]
        case .gemini: return ["GEMINI_API_KEY", "GOOGLE_API_KEY"]
        case .openRouter: return ["OPENROUTER_API_KEY"]
        case .omlx: return ["OMLX_API_KEY"]
        default: return []
        }
    }

    /// Whether the transcript leaves this Mac.
    public var sendsTranscriptOffDevice: Bool {
        switch self {
        case .automatic, .appleIntelligence, .omlx, .ollama, .off: return false
        default: return true
        }
    }
}

/// Meeting settings, kept in `meeting-settings.json` in Scribe's data folder so the
/// command line and the MCP server read the same ones without Atrium.
public struct MeetingSettings: Codable, Equatable, Sendable {
    public static let defaultDiarizationModel = "Nemotron-3-Diarization"
    public static let diarizationModels = ["Nemotron-3-Diarization", "diar_streaming_sortformer_4spk-v2.1"]

    /// Catalog id of the meeting speech model; empty means the dictation model.
    public var speechModel: String = ""
    /// Catalog id of the diarization model; empty turns speaker separation off.
    public var diarizationModel: String = MeetingSettings.defaultDiarizationModel
    /// Split the microphone track too, for people sharing one microphone in a room.
    public var diarizeMicrophone: Bool = false
    /// Name the call's voices while it records, not only once it ends.
    public var liveSpeakers: Bool = true
    public var suppressEcho: Bool = true
    public var retention: MeetingRetention = .forever
    public var keepAudio: Bool = true
    public var compressAudio: Bool = true
    public var autoExport: Bool = true
    /// Folder for exported Markdown; empty means `~/Documents/Scribe Meetings`.
    public var exportFolder: String = ""
    public var detection: MeetingDetectionMode = .offer
    /// Name a meeting from the calendar event under way, and trust a call sooner during one.
    public var useCalendar: Bool = true
    /// Read the tab addresses of a browser using the microphone, to spot web calls.
    public var detectWebCalls: Bool = true
    public var stopWhenCallEnds: Bool = true
    public var summaryProvider: SummaryProviderKind = .automatic
    public var autoSummarize: Bool = true
    /// Model per provider (`SummaryProviderKind.rawValue`), when not the default.
    public var summaryModels: [String: String] = [:]
    public var ollamaBaseURL: String = "http://localhost:11434"
    public var omlxBaseURL: String = "http://127.0.0.1:8000/v1"

    public init() {}

    private enum CodingKeys: String, CodingKey {
        case speechModel, diarizationModel, diarizeMicrophone, liveSpeakers, suppressEcho, retention, keepAudio
        case compressAudio, autoExport, exportFolder, detection, useCalendar, detectWebCalls, stopWhenCallEnds
        case summaryProvider
        case autoSummarize, summaryModels, ollamaBaseURL, omlxBaseURL
    }

    /// Tolerant: a missing or unknown value keeps its default, so an older or newer file never
    /// resets everything.
    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = MeetingSettings()
        speechModel = (try? c.decodeIfPresent(String.self, forKey: .speechModel)) ?? d.speechModel
        diarizationModel = (try? c.decodeIfPresent(String.self, forKey: .diarizationModel)) ?? d.diarizationModel
        diarizeMicrophone = (try? c.decodeIfPresent(Bool.self, forKey: .diarizeMicrophone)) ?? d.diarizeMicrophone
        liveSpeakers = (try? c.decodeIfPresent(Bool.self, forKey: .liveSpeakers)) ?? d.liveSpeakers
        suppressEcho = (try? c.decodeIfPresent(Bool.self, forKey: .suppressEcho)) ?? d.suppressEcho
        retention = (try? c.decodeIfPresent(MeetingRetention.self, forKey: .retention)) ?? d.retention
        keepAudio = (try? c.decodeIfPresent(Bool.self, forKey: .keepAudio)) ?? d.keepAudio
        compressAudio = (try? c.decodeIfPresent(Bool.self, forKey: .compressAudio)) ?? d.compressAudio
        autoExport = (try? c.decodeIfPresent(Bool.self, forKey: .autoExport)) ?? d.autoExport
        exportFolder = (try? c.decodeIfPresent(String.self, forKey: .exportFolder)) ?? d.exportFolder
        detection = (try? c.decodeIfPresent(MeetingDetectionMode.self, forKey: .detection)) ?? d.detection
        useCalendar = (try? c.decodeIfPresent(Bool.self, forKey: .useCalendar)) ?? d.useCalendar
        detectWebCalls = (try? c.decodeIfPresent(Bool.self, forKey: .detectWebCalls)) ?? d.detectWebCalls
        stopWhenCallEnds = (try? c.decodeIfPresent(Bool.self, forKey: .stopWhenCallEnds)) ?? d.stopWhenCallEnds
        summaryProvider = (try? c.decodeIfPresent(SummaryProviderKind.self, forKey: .summaryProvider))
            ?? d.summaryProvider
        autoSummarize = (try? c.decodeIfPresent(Bool.self, forKey: .autoSummarize)) ?? d.autoSummarize
        summaryModels = (try? c.decodeIfPresent([String: String].self, forKey: .summaryModels)) ?? d.summaryModels
        ollamaBaseURL = (try? c.decodeIfPresent(String.self, forKey: .ollamaBaseURL)) ?? d.ollamaBaseURL
        omlxBaseURL = (try? c.decodeIfPresent(String.self, forKey: .omlxBaseURL)) ?? d.omlxBaseURL
    }

    public func summaryModel(for kind: SummaryProviderKind) -> String {
        let chosen = summaryModels[kind.rawValue]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return chosen.isEmpty ? kind.defaultModel : chosen
    }

    public func exportFolderURL(home: URL = FileManager.default.homeDirectoryForCurrentUser) -> URL {
        let trimmed = exportFolder.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return home.appendingPathComponent("Documents/Scribe Meetings", isDirectory: true)
        }
        let expanded = trimmed.hasPrefix("~/")
            ? home.appendingPathComponent(String(trimmed.dropFirst(2))).path
            : trimmed
        return URL(fileURLWithPath: expanded, isDirectory: true)
    }
}

/// Reads and writes `meeting-settings.json`.
public final class MeetingSettingsStore: @unchecked Sendable {
    public let fileURL: URL
    private let lock = NSLock()

    public init(dataFolder: URL) {
        self.fileURL = dataFolder.appendingPathComponent("meeting-settings.json")
    }

    public func load() -> MeetingSettings {
        lock.withLock {
            guard let data = try? Data(contentsOf: fileURL),
                  let settings = try? JSONDecoder().decode(MeetingSettings.self, from: data) else {
                return MeetingSettings()
            }
            return settings
        }
    }

    public func save(_ settings: MeetingSettings) throws {
        try lock.withLock {
            try FileManager.default.createDirectory(at: fileURL.deletingLastPathComponent(),
                                                    withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(settings).write(to: fileURL, options: .atomic)
        }
    }
}

/// API keys for notes providers, in `secrets.json` (owner read/write only) in Scribe's data
/// folder. Never logged; shown only masked. The Keychain is not used because released tool
/// binaries are not code-signed, so macOS would ask again after every update.
public final class SecretStore: @unchecked Sendable {
    public let fileURL: URL
    private let environment: [String: String]
    private let lock = NSLock()

    public init(dataFolder: URL, environment: [String: String] = ProcessInfo.processInfo.environment) {
        self.fileURL = dataFolder.appendingPathComponent("secrets.json")
        self.environment = environment
    }

    private func readAll() -> [String: String] {
        guard let data = try? Data(contentsOf: fileURL),
              let values = try? JSONDecoder().decode([String: String].self, from: data) else {
            return [:]
        }
        return values
    }

    /// The saved key, or one from the provider's environment variables.
    public func key(for kind: SummaryProviderKind) -> String? {
        guard let name = kind.secretKey else { return nil }
        if let saved = lock.withLock({ readAll()[name] }), !saved.isEmpty { return saved }
        for variable in kind.environmentKeys {
            if let value = environment[variable]?.trimmingCharacters(in: .whitespacesAndNewlines), !value.isEmpty {
                return value
            }
        }
        return nil
    }

    public func hasSavedKey(for kind: SummaryProviderKind) -> Bool {
        guard let name = kind.secretKey else { return false }
        return lock.withLock { !(readAll()[name] ?? "").isEmpty }
    }

    /// Saves `value` (trimmed), or removes the key when it is nil or empty.
    public func setKey(_ value: String?, for kind: SummaryProviderKind) throws {
        guard let name = kind.secretKey else { return }
        try lock.withLock {
            var all = readAll()
            let trimmed = value?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if trimmed.isEmpty {
                all.removeValue(forKey: name)
            } else {
                all[name] = trimmed
            }
            let fm = FileManager.default
            try fm.createDirectory(at: fileURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            let data = try JSONEncoder().encode(all)
            if !fm.fileExists(atPath: fileURL.path) {
                _ = fm.createFile(atPath: fileURL.path, contents: nil, attributes: [.posixPermissions: 0o600])
            }
            try fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
            try data.write(to: fileURL, options: [])
            try fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
        }
    }

    /// "sk-a…9f2c" style: enough to recognise a key, not enough to use it.
    public static func masked(_ key: String) -> String {
        guard key.count > 8 else { return String(repeating: "•", count: max(4, key.count)) }
        return "\(key.prefix(4))…\(key.suffix(4))"
    }
}
