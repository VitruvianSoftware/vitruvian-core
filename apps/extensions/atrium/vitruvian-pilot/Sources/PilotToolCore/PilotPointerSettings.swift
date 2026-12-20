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

/// Persistent Dexter Precision Pointer Lane settings stored atomically at `<ToolData>/pointer/settings.json`.
public struct PilotPointerSettings: Codable, Equatable, Sendable {
    public static let pointerEnv = "FREEFALL_POINTER"
    public static let dexterURLEnv = "FREEFALL_DEXTER_URL"
    public static let dexterKeyAccount = "FREEFALL_DEXTER_KEY"
    public static let allowCleartextEnv = "FREEFALL_DEXTER_ALLOW_CLEARTEXT"
    public static let guardBoxEnv = "FREEFALL_POINTER_GUARD_BOX"

    public static let strippedBrainEnvs: [String] = [
        pointerEnv,
        dexterURLEnv,
        dexterKeyAccount,
        allowCleartextEnv,
        guardBoxEnv,
    ]

    public var enabled: Bool = false
    public var dexterURL: String = ""
    public var allowCleartext: Bool = false
    public var guardBox: String = ""

    public init(
        enabled: Bool = false,
        dexterURL: String = "",
        allowCleartext: Bool = false,
        guardBox: String = ""
    ) {
        self.enabled = enabled
        self.dexterURL = dexterURL
        self.allowCleartext = allowCleartext
        self.guardBox = guardBox
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? false
        self.dexterURL = try container.decodeIfPresent(String.self, forKey: .dexterURL) ?? ""
        self.allowCleartext = try container.decodeIfPresent(Bool.self, forKey: .allowCleartext) ?? false
        self.guardBox = try container.decodeIfPresent(String.self, forKey: .guardBox) ?? ""
    }

    /// Validates a Dexter WebSocket URL: `wss://` anywhere, or `ws://` on loopback (or LAN when `allowCleartext` is true).
    /// Rejects embedded credentials and control characters.
    public static func validateURL(_ raw: String, allowCleartext: Bool) -> Result<String, PointerURLValidationError> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            return .failure(.empty)
        }
        guard !trimmed.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) else {
            return .failure(.invalidURL)
        }
        guard let components = URLComponents(string: trimmed),
              let scheme = components.scheme?.lowercased(),
              scheme == "ws" || scheme == "wss",
              let host = components.host, !host.isEmpty else {
            return .failure(.invalidURL)
        }
        if components.user != nil || components.password != nil {
            return .failure(.credentialsNotAllowed)
        }
        if scheme == "ws" && !isLoopbackHost(host) && !allowCleartext {
            return .failure(.remoteCleartextBlocked)
        }
        return .success(trimmed)
    }

    public static func isLoopbackHost(_ host: String) -> Bool {
        let h = host.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        if h == "localhost" || h == "127.0.0.1" || h == "::1" || h == "0:0:0:0:0:0:0:1" {
            return true
        }
        if h.hasPrefix("127.") {
            let parts = h.split(separator: ".")
            return parts.count == 4 && parts.allSatisfy { Int($0).map { (0...255).contains($0) } ?? false }
        }
        return false
    }

    /// Active validation status when enabled.
    public var validationError: PointerURLValidationError? {
        guard enabled else { return nil }
        switch Self.validateURL(dexterURL, allowCleartext: allowCleartext) {
        case .success: return nil
        case .failure(let err): return err
        }
    }

    /// Environment overrides injected into `pilot-brain`. Only enables Dexter when `enabled` and the URL is valid.
    public var brainEnv: [String: String] {
        guard enabled,
              case .success(let validURL) = Self.validateURL(dexterURL, allowCleartext: allowCleartext) else {
            return [:]
        }
        var env: [String: String] = [
            Self.pointerEnv: "dexter",
            Self.dexterURLEnv: validURL,
        ]
        if allowCleartext {
            env[Self.allowCleartextEnv] = "1"
        }
        let trimmedBox = guardBox.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedBox.isEmpty {
            env[Self.guardBoxEnv] = trimmedBox
        }
        return env
    }

    public var activeSummary: String {
        guard enabled else { return "Off (planner aims clicks directly)" }
        if let err = validationError {
            return "Needs setup: \(err.localizedDescription)"
        }
        return "Dexter -> \(dexterURL.trimmingCharacters(in: .whitespacesAndNewlines))"
    }
}

public enum PointerURLValidationError: LocalizedError, Equatable, Sendable {
    case empty
    case invalidURL
    case credentialsNotAllowed
    case remoteCleartextBlocked

    public var errorDescription: String? {
        switch self {
        case .empty:
            return "Enter a Dexter server URL (ws://127.0.0.1:8765/ws or wss://...)."
        case .invalidURL:
            return "Use a valid ws:// or wss:// WebSocket URL."
        case .credentialsNotAllowed:
            return "Do not put passwords or tokens in the URL; save the key below instead."
        case .remoteCleartextBlocked:
            return "Remote ws:// is blocked unless you turn on cleartext LAN access (prefer wss://)."
        }
    }
}

/// Atomic 0700/0600 persistence for `<ToolData>/pointer/settings.json`.
public struct PilotPointerSettingsStore: Sendable {
    public let directory: URL
    public var fileURL: URL { directory.appendingPathComponent("settings.json") }

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("pointer", isDirectory: true)
    }

    public func load() -> PilotPointerSettings {
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return PilotPointerSettings()
        }
        guard let data = try? Data(contentsOf: fileURL),
              let decoded = try? JSONDecoder().decode(PilotPointerSettings.self, from: data) else {
            return PilotPointerSettings()
        }
        return decoded
    }

    @discardableResult
    public func save(_ settings: PilotPointerSettings) throws -> URL {
        let fm = FileManager.default
        if !fm.fileExists(atPath: directory.path) {
            try fm.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        _ = chmod(directory.path, 0o700)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(settings)
        let tmp = directory.appendingPathComponent("settings.json.tmp.\(UUID().uuidString)")
        let fd = open(tmp.path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
        guard fd >= 0 else {
            throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno))
        }
        let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        do {
            try handle.write(contentsOf: data)
            try handle.close()
        } catch {
            try? fm.removeItem(at: tmp)
            throw error
        }
        if rename(tmp.path, fileURL.path) != 0 {
            let err = Int(errno)
            try? fm.removeItem(at: tmp)
            throw NSError(domain: NSPOSIXErrorDomain, code: err)
        }
        _ = chmod(fileURL.path, 0o600)
        return fileURL
    }
}

/// UI state for the Precision Pointer Lane Settings section.
public struct PilotPointerPanelState: Equatable, Sendable {
    public var settings: PilotPointerSettings = PilotPointerSettings()
    public var hasKey: Bool = false
    public var statusMessage: String?

    public init(
        settings: PilotPointerSettings = PilotPointerSettings(),
        hasKey: Bool = false,
        statusMessage: String? = nil
    ) {
        self.settings = settings
        self.hasKey = hasKey
        self.statusMessage = statusMessage
    }
}
