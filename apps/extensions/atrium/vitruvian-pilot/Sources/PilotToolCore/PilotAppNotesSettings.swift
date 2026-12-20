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

/// One app's saved per-app notes from `~/.freefall/app-notes.json` (shared with `pilot-brain notes`).
public struct PilotAppNotesEntry: Codable, Equatable, Sendable {
    public var app: String
    public var notes: [String]

    public init(app: String, notes: [String]) {
        self.app = app
        self.notes = notes
    }
}

/// Persistent toggle for Per-App Notes stored atomically at `<ToolData>/app-notes/settings.json`.
/// Individual notes themselves live in Freefall's shared `~/.freefall/app-notes.json` and are
/// edited through `pilot-brain notes` so validation, locking, and 0600 permissions stay canonical.
public struct PilotAppNotesSettings: Codable, Equatable, Sendable {
    public static let enabledEnv = "FREEFALL_APP_NOTES"

    public static let strippedBrainEnvs: [String] = [enabledEnv]

    /// Whether per-app notes reach the planner prompt (`FREEFALL_APP_NOTES=0` when off).
    public var enabled: Bool = true

    public init(enabled: Bool = true) {
        self.enabled = enabled
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.enabled = try container.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
    }

    /// Environment overrides injected into `pilot-brain`.
    public var brainEnv: [String: String] {
        enabled ? [Self.enabledEnv: "1"] : [Self.enabledEnv: "0"]
    }
}

/// JSON output printed by `pilot-brain notes --json ...`.
public struct BrainNotesResponse: Decodable, Equatable, Sendable {
    public var ok: Bool
    public var enabled: Bool?
    public var notes: [String: [String]]?
    public var error: String?
    public var hint: String?

    public var entries: [PilotAppNotesEntry] {
        guard let notes else { return [] }
        return notes.keys
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
            .compactMap { app in
                guard let lines = notes[app], !lines.isEmpty else { return nil }
                return PilotAppNotesEntry(app: app, notes: lines)
            }
    }
}

/// Result of running `pilot-brain notes`.
public struct AppNotesCommandOutput: Equatable, Sendable {
    public var exitCode: Int32
    public var stdout: String
    public var stderr: String

    public init(exitCode: Int32, stdout: String, stderr: String = "") {
        self.exitCode = exitCode
        self.stdout = stdout
        self.stderr = stderr
    }
}

/// Persists `<ToolData>/app-notes/settings.json` (0700/0600) and bridges CRUD operations to `pilot-brain notes`.
public struct PilotAppNotesStore: Sendable {
    public typealias CommandRunner = @Sendable (_ args: [String], _ env: [String: String]) -> AppNotesCommandOutput

    public let directory: URL
    public var fileURL: URL { directory.appendingPathComponent("settings.json") }

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("app-notes", isDirectory: true)
    }

    public func loadSettings() -> PilotAppNotesSettings {
        guard FileManager.default.fileExists(atPath: fileURL.path) else {
            return PilotAppNotesSettings()
        }
        guard let data = try? Data(contentsOf: fileURL),
              let decoded = try? JSONDecoder().decode(PilotAppNotesSettings.self, from: data) else {
            return PilotAppNotesSettings()
        }
        return decoded
    }

    @discardableResult
    public func saveSettings(_ settings: PilotAppNotesSettings) throws -> URL {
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

    /// Runs `pilot-brain notes --json <subargs>` using the given binary path.
    public static func defaultRunner(brainPath: String) -> CommandRunner {
        { args, env in
            let p = Process()
            p.executableURL = URL(fileURLWithPath: brainPath)
            p.arguments = ["notes", "--json"] + args
            var merged = ProcessInfo.processInfo.environment
            merged.merge(env) { _, new in new }
            p.environment = merged
            let out = Pipe()
            let err = Pipe()
            p.standardOutput = out
            p.standardError = err
            do {
                try p.run()
                let stdout = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                let stderr = String(decoding: err.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                p.waitUntilExit()
                return AppNotesCommandOutput(exitCode: p.terminationStatus, stdout: stdout, stderr: stderr)
            } catch {
                return AppNotesCommandOutput(exitCode: -1, stdout: "", stderr: error.localizedDescription)
            }
        }
    }

    public static func parseResponse(_ output: AppNotesCommandOutput) -> Result<BrainNotesResponse, AppNotesUIError> {
        let trimmed = output.stdout.trimmingCharacters(in: .whitespacesAndNewlines)
        if let data = trimmed.data(using: .utf8),
           let decoded = try? JSONDecoder().decode(BrainNotesResponse.self, from: data) {
            if decoded.ok {
                return .success(decoded)
            }
            return .failure(AppNotesUIError(decoded.error ?? "Pilot could not update per-app notes."))
        }
        let fallback = output.stderr.trimmingCharacters(in: .whitespacesAndNewlines)
        return .failure(AppNotesUIError(fallback.isEmpty ? "Pilot could not read per-app notes." : fallback))
    }

    public static func list(runner: CommandRunner, env: [String: String] = [:]) -> Result<[PilotAppNotesEntry], AppNotesUIError> {
        parseResponse(runner(["list"], env)).map(\.entries)
    }

    public static func add(app: String, text: String, runner: CommandRunner, env: [String: String] = [:]) -> Result<BrainNotesResponse, AppNotesUIError> {
        let a = app.trimmingCharacters(in: .whitespacesAndNewlines)
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !a.isEmpty else { return .failure(AppNotesUIError("Pick or enter an app name first.")) }
        guard !t.isEmpty else { return .failure(AppNotesUIError("Enter a note before saving.")) }
        return parseResponse(runner(["add", a, t], env))
    }

    public static func remove(app: String, index: Int, runner: CommandRunner, env: [String: String] = [:]) -> Result<BrainNotesResponse, AppNotesUIError> {
        parseResponse(runner(["remove", app, String(index)], env))
    }

    public static func clear(app: String? = nil, runner: CommandRunner, env: [String: String] = [:]) -> Result<BrainNotesResponse, AppNotesUIError> {
        let args = app.map { ["clear", $0] } ?? ["clear"]
        return parseResponse(runner(args, env))
    }
}

public struct AppNotesUIError: LocalizedError, Equatable, Sendable {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var errorDescription: String? { message }
}

/// UI state for the Per-App Notes section of Atrium's Pilot Settings panel.
public struct PilotAppNotesPanelState: Equatable, Sendable {
    public var settings: PilotAppNotesSettings = PilotAppNotesSettings()
    public var entries: [PilotAppNotesEntry] = []
    public var draftApp: String = ""
    public var statusMessage: String?

    public init(
        settings: PilotAppNotesSettings = PilotAppNotesSettings(),
        entries: [PilotAppNotesEntry] = [],
        draftApp: String = "",
        statusMessage: String? = nil
    ) {
        self.settings = settings
        self.entries = entries
        self.draftApp = draftApp
        self.statusMessage = statusMessage
    }

    /// Flattened `(app, 1-based line index, note text)` rows for deterministic button IDs.
    public var flatRows: [(app: String, lineIndex: Int, text: String)] {
        var rows: [(String, Int, String)] = []
        for entry in entries {
            for (idx, line) in entry.notes.enumerated() {
                rows.append((entry.app, idx + 1, line))
            }
        }
        return rows
    }

    public var summary: String {
        if !settings.enabled { return "Off" }
        let totalNotes = entries.reduce(0) { $0 + $1.notes.count }
        if totalNotes == 0 { return "On (no notes saved yet)" }
        return "On (\(totalNotes) note\(totalNotes == 1 ? "" : "s") across \(entries.count) app\(entries.count == 1 ? "" : "s"))"
    }
}
