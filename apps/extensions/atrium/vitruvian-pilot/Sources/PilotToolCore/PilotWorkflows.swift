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

/// One step of a parameterized multi-app Pilot workflow, matching `brain/src/workflows.rs`.
public enum PilotWorkflowStep: Codable, Equatable, Sendable {
    case openApp(app: String)
    case plan(prompt: String, app: String? = nil)
    case fastLane(tool: String, target: String, input: String? = nil)

    private enum CodingKeys: String, CodingKey {
        case kind, app, prompt, tool, target, input
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try c.decode(String.self, forKey: .kind)
        switch kind {
        case "open_app":
            self = .openApp(app: try c.decode(String.self, forKey: .app))
        case "plan":
            self = .plan(
                prompt: try c.decode(String.self, forKey: .prompt),
                app: try c.decodeIfPresent(String.self, forKey: .app)
            )
        case "fast_lane":
            self = .fastLane(
                tool: try c.decode(String.self, forKey: .tool),
                target: try c.decode(String.self, forKey: .target),
                input: try c.decodeIfPresent(String.self, forKey: .input)
            )
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: c, debugDescription: "Unknown workflow step kind \(kind)")
        }
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .openApp(let app):
            try c.encode("open_app", forKey: .kind)
            try c.encode(app, forKey: .app)
        case .plan(let prompt, let app):
            try c.encode("plan", forKey: .kind)
            try c.encode(prompt, forKey: .prompt)
            try c.encodeIfPresent(app, forKey: .app)
        case .fastLane(let tool, let target, let input):
            try c.encode("fast_lane", forKey: .kind)
            try c.encode(tool, forKey: .tool)
            try c.encode(target, forKey: .target)
            try c.encodeIfPresent(input, forKey: .input)
        }
    }

    public var summary: String {
        switch self {
        case .openApp(let app): return "Open \(app)"
        case .plan(let prompt, let app):
            if let app, !app.isEmpty { return "[\(app)] \(prompt)" }
            return prompt
        case .fastLane(let tool, let target, _): return "\(tool): \(target)"
        }
    }
}

/// One saved parameterized multi-app workflow.
public struct PilotWorkflow: Codable, Equatable, Sendable {
    public var name: String
    public var description: String
    public var parameters: [String]
    public var steps: [PilotWorkflowStep]

    public init(name: String, description: String = "", parameters: [String] = [], steps: [PilotWorkflowStep]) {
        self.name = name
        self.description = description
        self.parameters = parameters.isEmpty ? Self.extractPlaceholders(from: steps) : parameters
        self.steps = steps
    }

    public static func extractPlaceholders(from steps: [PilotWorkflowStep]) -> [String] {
        var out: [String] = []
        let texts: [String] = steps.flatMap { step -> [String] in
            switch step {
            case .openApp(let app): return [app]
            case .plan(let prompt, let app): return [prompt, app ?? ""]
            case .fastLane(_, let target, let input): return [target, input ?? ""]
            }
        }
        for text in texts {
            var rest = text[...]
            while let start = rest.range(of: "{{") {
                let after = rest[start.upperBound...]
                guard let end = after.range(of: "}}") else { break }
                let candidate = String(after[..<end.lowerBound]).trimmingCharacters(in: .whitespaces)
                if !candidate.isEmpty,
                   candidate.count <= 32,
                   candidate.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_") }),
                   !out.contains(candidate) {
                    out.append(candidate)
                }
                rest = after[end.upperBound...]
            }
        }
        return out
    }

    /// Parses a simple multi-line step script written in Settings:
    /// - `open: Mail`
    /// - `web_search: {{topic}} news` / `web_fetch: https://...` / `shortcut: Morning Brief` / `mcp: notes | list`
    /// - `Mail: Find the latest receipt from {{vendor}}` (or plain `Find ...`)
    public static func parseStepLines(_ raw: String) -> [PilotWorkflowStep] {
        var out: [PilotWorkflowStep] = []
        for line in raw.split(whereSeparator: \.isNewline) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard !trimmed.isEmpty else { continue }
            if let colon = trimmed.firstIndex(of: ":") {
                let head = trimmed[..<colon].trimmingCharacters(in: .whitespaces)
                let body = trimmed[trimmed.index(after: colon)...].trimmingCharacters(in: .whitespaces)
                guard !body.isEmpty else { continue }
                switch head.lowercased() {
                case "open", "app", "switch":
                    out.append(.openApp(app: body))
                case "web_search", "search":
                    out.append(.fastLane(tool: "web_search", target: body))
                case "web_fetch", "fetch":
                    out.append(.fastLane(tool: "web_fetch", target: body))
                case "shortcut":
                    out.append(.fastLane(tool: "shortcut", target: body))
                case "mcp":
                    let parts = body.split(separator: "|", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
                    if parts.count == 2, !parts[0].isEmpty, !parts[1].isEmpty {
                        out.append(.fastLane(tool: "mcp", target: parts[0], input: parts[1]))
                    } else if let sp = body.firstIndex(where: \.isWhitespace) {
                        let srv = String(body[..<sp])
                        let req = body[sp...].trimmingCharacters(in: .whitespaces)
                        if !srv.isEmpty, !req.isEmpty {
                            out.append(.fastLane(tool: "mcp", target: srv, input: req))
                        }
                    }
                default:
                    if !head.isEmpty {
                        out.append(.openApp(app: head))
                        out.append(.plan(prompt: body, app: head))
                    } else {
                        out.append(.plan(prompt: body))
                    }
                }
            } else {
                out.append(.plan(prompt: trimmed))
            }
            if out.count >= 12 { break }
        }
        return out
    }

    /// Builds the `run <name> ...` command line for `pilot-brain`.
    public func invocation(arguments rawArg: String) -> String {
        let arg = rawArg.trimmingCharacters(in: .whitespacesAndNewlines)
        if parameters.isEmpty || arg.isEmpty {
            return "run \(name)"
        }
        if arg.contains("=") {
            return "run \(name) \(arg)"
        }
        if parameters.count == 1 {
            return "run \(name) with \(arg)"
        }
        return "run \(name) \(arg)"
    }
}

public struct PilotWorkflowFile: Codable, Equatable, Sendable {
    public var workflows: [PilotWorkflow]
    public init(workflows: [PilotWorkflow] = []) { self.workflows = workflows }
}

/// Persists `<ToolData>/routines/workflows.json` atomically with 0700/0600 permissions.
public struct PilotWorkflowStore: Sendable {
    public static let envKey = "FREEFALL_PILOT_WORKFLOWS"
    public static let maxWorkflows = 32

    public let directory: URL
    public var fileURL: URL { directory.appendingPathComponent("workflows.json") }

    public init(toolDataDirectory: URL) {
        self.directory = toolDataDirectory.appendingPathComponent("routines", isDirectory: true)
    }

    public func load() -> [PilotWorkflow] {
        guard FileManager.default.fileExists(atPath: fileURL.path),
              let data = try? Data(contentsOf: fileURL),
              let file = try? JSONDecoder().decode(PilotWorkflowFile.self, from: data) else {
            return []
        }
        return Array(file.workflows.prefix(Self.maxWorkflows))
    }

    @discardableResult
    public func save(_ workflows: [PilotWorkflow]) throws -> URL {
        let fm = FileManager.default
        if !fm.fileExists(atPath: directory.path) {
            try fm.createDirectory(at: directory, withIntermediateDirectories: true)
        }
        _ = chmod(directory.path, 0o700)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(PilotWorkflowFile(workflows: Array(workflows.prefix(Self.maxWorkflows))))
        let tmp = directory.appendingPathComponent("workflows.json.tmp.\(UUID().uuidString)")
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

/// UI state for Multi-App Workflows in Settings and the Island panel.
public struct PilotWorkflowPanelState: Equatable, Sendable {
    public var workflows: [PilotWorkflow] = []
    /// Per-workflow argument inputs typed in the Island panel (keyed by workflow name).
    public var argValues: [String: String] = [:]
    /// Draft fields in Settings for creating a new workflow.
    public var draftName: String = ""
    public var draftSteps: String = ""
    public var statusMessage: String?

    public init(workflows: [PilotWorkflow] = []) {
        self.workflows = workflows
    }
}
