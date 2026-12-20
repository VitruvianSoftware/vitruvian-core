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

import Darwin
import Foundation

/// One user-configured allow-listed stdio MCP server shared with `pilot-brain`
/// through `<ToolData>/fastlane/settings.json`.
public struct PilotFastLaneMcpServer: Codable, Equatable, Sendable {
    public var id: String
    public var command: String
    public var args: [String]
    public var readOnly: Bool
    public var readOnlyTools: [String]
    public var enabled: Bool

    public init(
        id: String,
        command: String,
        args: [String] = [],
        readOnly: Bool = false,
        readOnlyTools: [String] = [],
        enabled: Bool = true
    ) {
        self.id = id
        self.command = command
        self.args = args
        self.readOnly = readOnly
        self.readOnlyTools = readOnlyTools
        self.enabled = enabled
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try container.decode(String.self, forKey: .id)
        self.command = try container.decode(String.self, forKey: .command)
        self.args = try container.decodeIfPresent([String].self, forKey: .args) ?? []
        self.readOnly = try container.decodeIfPresent(Bool.self, forKey: .readOnly) ?? false
        self.readOnlyTools = try container.decodeIfPresent([String].self, forKey: .readOnlyTools) ?? []
        self.enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
    }
}

/// Persistent Fast-Lane Tools & Web Research settings stored atomically at
/// `<ToolData>/fastlane/settings.json` (read directly by `pilot-brain` via
/// `FREEFALL_FASTLANE_CONFIG`).
public struct PilotFastLaneSettings: Codable, Equatable, Sendable {
    public static let enabledEnv = "FREEFALL_FASTLANE"
    public static let configPathEnv = "FREEFALL_FASTLANE_CONFIG"
    public static let firecrawlKeyAccount = "FIRECRAWL_API_KEY"
    public static let maxAllowedShortcuts = 32
    public static let maxShortcutNameBytes = 128

    /// Ambient env vars stripped before injecting Pilot's own fast-lane settings.
    public static let strippedBrainEnvs: [String] = [
        enabledEnv,
        configPathEnv,
        firecrawlKeyAccount,
        "FREEFALL_FIRECRAWL_BASE_URL",
        "FREEFALL_FASTLANE_WEB",
        "FREEFALL_FASTLANE_SHORTCUTS",
        "FREEFALL_FASTLANE_ALLOWED_SHORTCUTS",
        "FREEFALL_FASTLANE_MCP",
    ]

    /// Safe fail-closed state used when an existing `settings.json` is corrupt or untrusted.
    public static let failClosed = PilotFastLaneSettings(
        enabled: false,
        webResearch: false,
        shortcutsEnabled: false,
        allowedShortcuts: [],
        mcpEnabled: false,
        mcpServers: []
    )

    /// Master switch for Pilot's fast-lane ahead of the multi-turn GUI loop.
    public var enabled: Bool = true
    /// Headless SSRF-safe HTTPS URL summarization and web search (ON by default).
    public var webResearch: Bool = true
    /// Allow-listed macOS Shortcuts (`shortcuts run <name>`, OFF by default).
    public var shortcutsEnabled: Bool = false
    /// Exact macOS Shortcut names Pilot may run (subject to confirmation).
    public var allowedShortcuts: [String] = []
    /// Allow-listed outbound stdio MCP servers (OFF by default).
    public var mcpEnabled: Bool = false
    /// User-configured stdio MCP server definitions.
    public var mcpServers: [PilotFastLaneMcpServer] = []

    public init(
        enabled: Bool = true,
        webResearch: Bool = true,
        shortcutsEnabled: Bool = false,
        allowedShortcuts: [String] = [],
        mcpEnabled: Bool = false,
        mcpServers: [PilotFastLaneMcpServer] = []
    ) {
        self.enabled = enabled
        self.webResearch = webResearch
        self.shortcutsEnabled = shortcutsEnabled
        self.allowedShortcuts = allowedShortcuts
        self.mcpEnabled = mcpEnabled
        self.mcpServers = mcpServers
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? false
        self.webResearch = try container.decodeIfPresent(Bool.self, forKey: .webResearch) ?? false
        self.shortcutsEnabled = try container.decodeIfPresent(Bool.self, forKey: .shortcutsEnabled) ?? false
        let rawShortcuts = try container.decodeIfPresent([String].self, forKey: .allowedShortcuts) ?? []
        self.allowedShortcuts = Self.sanitizeShortcutList(rawShortcuts)
        self.mcpEnabled = try container.decodeIfPresent(Bool.self, forKey: .mcpEnabled) ?? false
        self.mcpServers = try container.decodeIfPresent([PilotFastLaneMcpServer].self, forKey: .mcpServers) ?? []
    }

    /// Parses a comma-separated list of Shortcut names, dropping blank, control-char, or `-`-prefixed entries.
    public static func parseShortcutsCSV(_ raw: String) -> [String] {
        sanitizeShortcutList(raw.split(separator: ",").map(String.init))
    }

    /// Formats `allowedShortcuts` as a comma-separated string for Settings input.
    public var allowedShortcutsCSV: String {
        allowedShortcuts.joined(separator: ", ")
    }

    public static func sanitizeShortcutList(_ list: [String]) -> [String] {
        var seen: Set<String> = []
        var out: [String] = []
        for raw in list {
            let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty,
                  trimmed.utf8.count <= maxShortcutNameBytes,
                  !trimmed.hasPrefix("-"),
                  !trimmed.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
            else { continue }
            let key = trimmed.lowercased()
            if seen.insert(key).inserted {
                out.append(trimmed)
                if out.count >= maxAllowedShortcuts { break }
            }
        }
        return out
    }

    /// Environment variables passed to `pilot-brain` for these settings.
    public func brainEnv(configFilePath: String?) -> [String: String] {
        var env: [String: String] = [
            Self.enabledEnv: enabled ? "1" : "0",
        ]
        if let path = configFilePath?.trimmingCharacters(in: .whitespacesAndNewlines), !path.isEmpty {
            env[Self.configPathEnv] = path
        }
        return env
    }

    /// Concise summary of active fast-lane capabilities shown in Settings.
    public var activeSummary: String {
        guard enabled else { return "Off (all tasks use GUI screen planning)" }
        var parts: [String] = []
        if webResearch { parts.append("Web research") }
        if shortcutsEnabled {
            let count = allowedShortcuts.count
            parts.append(count == 0 ? "Shortcuts (none allow-listed)" : "Shortcuts (\(count))")
        }
        if mcpEnabled {
            let enabledCount = mcpServers.filter(\.enabled).count
            parts.append("MCP (\(enabledCount) server\(enabledCount == 1 ? "" : "s"))")
        }
        return parts.isEmpty ? "On (no lanes enabled)" : parts.joined(separator: " + ")
    }
}

/// Errors raised when reading or writing `<ToolData>/fastlane/settings.json`.
public enum PilotFastLaneStoreError: LocalizedError {
    case symlinkRefused(String)
    case createFailed(Int32)

    public var errorDescription: String? {
        switch self {
        case let .symlinkRefused(path):
            return "Refused symlink at \(path)"
        case let .createFailed(code):
            return "Could not create owner-only settings file (errno \(code))"
        }
    }
}

/// Atomic owner-only (`0700` dir, `0600` file) store for `<ToolData>/fastlane/settings.json`.
public final class PilotFastLaneSettingsStore {
    public let directory: URL
    public let fileURL: URL

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("fastlane", isDirectory: true)
        self.fileURL = directory.appendingPathComponent("settings.json")
    }

    private func isSymlink(_ url: URL) -> Bool {
        guard let attrs = try? FileManager.default.attributesOfItem(atPath: url.path),
              let type = attrs[.type] as? FileAttributeType
        else { return false }
        return type == .typeSymbolicLink
    }

    /// Strictly reads and decodes `settings.json`, throwing if the file is a symlink,
    /// missing, unreadable, or invalid JSON.
    public func loadStrict() throws -> PilotFastLaneSettings {
        if isSymlink(fileURL) {
            throw PilotFastLaneStoreError.symlinkRefused(fileURL.path)
        }
        let data = try Data(contentsOf: fileURL)
        return try JSONDecoder().decode(PilotFastLaneSettings.self, from: data)
    }

    /// Loads saved fast-lane settings. Returns defaults only when the file does not
    /// exist yet; if an existing file is a symlink, unreadable, or corrupt JSON,
    /// fails closed so a broken config never leaves lanes unexpectedly enabled.
    public func load() -> PilotFastLaneSettings {
        if isSymlink(fileURL) {
            return .failClosed
        }
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return PilotFastLaneSettings()
        }
        return (try? loadStrict()) ?? .failClosed
    }

    /// Writes `settings` atomically to a `0600` temp file inside a `0700` folder
    /// (created with `O_CREAT | O_EXCL | O_NOFOLLOW` so there is no permissive window)
    /// and replaces `settings.json`.
    @discardableResult
    public func save(_ settings: PilotFastLaneSettings) throws -> URL {
        let fm = FileManager.default
        if isSymlink(directory) {
            throw PilotFastLaneStoreError.symlinkRefused(directory.path)
        }
        if isSymlink(fileURL) {
            throw PilotFastLaneStoreError.symlinkRefused(fileURL.path)
        }
        try fm.createDirectory(
            at: directory,
            withIntermediateDirectories: true,
            attributes: [.posixPermissions: 0o700]
        )
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path)

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(settings)
        let tempURL = directory.appendingPathComponent(".settings.json.\(UUID().uuidString).tmp")
        let fd = Darwin.open(
            tempURL.path,
            O_CREAT | O_EXCL | O_WRONLY | O_NOFOLLOW,
            mode_t(0o600)
        )
        guard fd >= 0 else {
            throw PilotFastLaneStoreError.createFailed(errno)
        }
        do {
            let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
            try handle.write(contentsOf: data)
            try handle.synchronize()
            try handle.close()
            try fm.setAttributes([.posixPermissions: 0o600], ofItemAtPath: tempURL.path)
            _ = try fm.replaceItemAt(fileURL, withItemAt: tempURL)
        } catch {
            try? fm.removeItem(at: tempURL)
            throw error
        }
        return fileURL
    }
}

/// Panel view-model state for Fast-Lane Tools & Web Research in Atrium's Pilot Settings panel.
public struct PilotFastLanePanelState: Equatable, Sendable {
    public var settings: PilotFastLaneSettings
    public var hasFirecrawlKey: Bool
    public var configPath: String
    public var statusMessage: String?

    public init(
        settings: PilotFastLaneSettings = PilotFastLaneSettings(),
        hasFirecrawlKey: Bool = false,
        configPath: String = "",
        statusMessage: String? = nil
    ) {
        self.settings = settings
        self.hasFirecrawlKey = hasFirecrawlKey
        self.configPath = configPath
        self.statusMessage = statusMessage
    }
}
