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

import AppKit
import Foundation

/// The modes Pilot offers, as Freefall names them on the wire.
public enum AgentMode: String, CaseIterable, Sendable {
    /// Plans every click and key, posts nothing.
    case dryRun = "dry-run"
    /// Answers, points and draws on screen; never acts. You do the steps.
    case guide
    /// Acts inside app windows; the person keeps their own pointer and focus.
    case background
    /// Moves the real pointer and keyboard; needs consent.
    case drive

    public var title: String {
        switch self {
        case .dryRun: return "Dry run"
        case .guide: return "Guide"
        case .background: return "Background"
        case .drive: return "Drive"
        }
    }

    public var help: String {
        switch self {
        case .dryRun: return "Pilot shows what it would do and sends nothing to your apps."
        case .guide: return "Pilot answers, points and draws on screen. It never clicks or types: you do the steps."
        case .background: return "Pilot clicks and types inside app windows. Your pointer and keyboard stay yours."
        case .drive: return "Pilot moves your pointer and types. Press Esc twice to take over."
        }
    }
}

/// Where Pilot is with its brain.
public enum AgentPhase: Equatable, Sendable {
    case idle
    case starting
    case ready
    case failed(String)
}

/// One task Pilot ran, newest first in `AgentState.history`.
public struct AgentTask: Equatable, Sendable {
    public var id: String
    public var title: String
    public var state: String
    public var note: String?

    public init(id: String, title: String, state: String, note: String? = nil) {
        self.id = id
        self.title = title
        self.state = state
        self.note = note
    }
}

/// What the island shows about the agent.
public struct AgentState: Equatable, Sendable {
    public var mode: AgentMode = .dryRun
    public var phase: AgentPhase = .idle
    /// The brain's label: Listening, Thinking, Working, Waiting for you.
    public var label: String = ""
    /// What Pilot said last (`say`).
    public var said: String?
    /// The last error the brain or the launch reported.
    public var error: String?
    /// A task typed before the brain was ready.
    public var pending: String?
    public var history: [AgentTask] = []
    /// The last task's steps, oldest first, at most `maxSteps`: each line
    /// the brain planned and what came of it.
    public var steps: [String] = []
    public static let maxSteps = 20
    /// The app Pilot works in: only its windows are captured (even behind
    /// others) and clicks stay in it, Freefall's target app. nil: the whole
    /// screen.
    public var targetApp: String?
    /// Push-to-talk's phase, and what it last heard.
    public var voice: AgentVoice = .idle
    public var heard: String?
    /// A line the brain waits for the user to allow (Allow / Deny).
    public var confirm: AgentConfirm?
    public var model: String = AgentModels.defaultSpec
    /// An API key is saved in the Keychain for the model's vendor.
    public var hasKey = false

    public init() {}

    /// A task's update from the brain (`task.updated`): kept, newest first,
    /// at most five.
    public mutating func update(_ task: AgentTask) {
        if let i = history.firstIndex(where: { $0.id == task.id }) {
            history[i] = task
        } else {
            history.insert(task, at: 0)
            history = Array(history.prefix(5))
        }
    }

    /// A planned line ran (`via` "dry-run" when it was only shown) or
    /// failed. `say` and `done` are not steps: the panel shows what Pilot
    /// said, and the task's own row says how it ended.
    public mutating func record(line: String, via: String, ok: Bool, error: String?) {
        let verb = line.split(separator: " ", maxSplits: 1).first.map(String.init) ?? ""
        // Said lines and Guide's answers show as "Pilot: ...", not as steps.
        if ok, verb == "say" || verb == "done" || verb == "answer" { return }
        let step: String
        if !ok {
            step = "\(line): \(error ?? "failed")"
        } else if via == "dry-run" {
            step = "Would: \(line)"
        } else {
            step = line
        }
        steps.append(String(step.prefix(200)))
        if steps.count > Self.maxSteps { steps.removeFirst(steps.count - Self.maxSteps) }
    }

    /// Something runs now: Pilot is thinking or acting for a task.
    public var busy: Bool {
        history.contains { $0.state == "active" } || pending != nil || phase == .starting
    }
}

/// Push-to-talk: idle, listening (Talk again sends), or turning speech
/// into the task.
public enum AgentVoice: String, Equatable, Sendable {
    case idle, listening, transcribing
}

/// What Pilot remembers between launches, in Atrium's storage for the tool
/// (manifest preferences with no title: never shown, gone with the tool's
/// data): the mode, the app and the model.
public struct AgentSettings: Equatable, Sendable {
    public static let modeKey = "mode"
    public static let appKey = "targetApp"
    public static let modelKey = "model"

    public var mode: AgentMode = .dryRun
    public var targetApp: String?
    public var model: String = AgentModels.defaultSpec

    public init(mode: AgentMode = .dryRun, targetApp: String? = nil, model: String = AgentModels.defaultSpec) {
        self.mode = mode
        self.targetApp = targetApp
        self.model = model
    }

    /// Reads them back; a value missing, empty or not one Pilot knows keeps
    /// its default.
    public static func load(_ read: (String) -> String?) -> AgentSettings {
        var s = AgentSettings()
        if let m = read(modeKey).flatMap(AgentMode.init(rawValue:)) { s.mode = m }
        if let a = read(appKey), !a.isEmpty { s.targetApp = a }
        if let m = read(modelKey), AgentModels.valid(m) { s.model = m }
        return s
    }
}

/// The apps Pilot can be pointed at: the person's running apps, by name.
public enum AgentApps {
    /// Running apps with a Dock icon, by name, sorted, at most `limit`;
    /// `keeping` stays in even when it is not running (the current choice).
    public static func running(keeping: String? = nil, limit: Int = 60) -> [String] {
        var names = Set(NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular }
            .compactMap { $0.localizedName }
            .filter { !$0.isEmpty && $0.count <= 128 })
        if let keeping { names.insert(keeping) }
        return Array(names.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }.prefix(limit))
    }
}

/// The models Pilot plans with: a Freefall provider spec, and the
/// environment variable its key goes in.
public enum AgentModels {
    /// A model on this Mac through Ollama: no key and no cost.
    public static let defaultSpec = "ollama:gemma4:26b"

    /// The environment variable the brain reads the vendor's key from; none
    /// for models on this Mac.
    public static func keyName(for spec: String) -> String? {
        let vendor = spec.split(separator: ":", maxSplits: 1).first.map {
            $0.trimmingCharacters(in: .whitespaces).lowercased()
        } ?? ""
        switch vendor {
        case "openai": return "OPENAI_API_KEY"
        case "anthropic", "claude": return "ANTHROPIC_API_KEY"
        case "gemini", "google": return "GEMINI_API_KEY"
        case "openrouter": return "OPENROUTER_API_KEY"
        case "deepseek": return "DEEPSEEK_API_KEY"
        default: return nil
        }
    }

    /// The brain's decider (the safety gate's risk score and the done
    /// check) for a model, as `--decider`. The brain's own default is
    /// OpenAI's Decisions API, which needs an OpenAI key: right for an
    /// OpenAI model. Any other model answers the questions itself, a model
    /// on this Mac included (no cost): the keyword check cannot look at the
    /// screen, so it never confirmed a task done and the model did the work
    /// again (seen live in Atrium, 2026-12-18).
    public static func decider(for spec: String) -> String? {
        keyName(for: spec) == "OPENAI_API_KEY" ? nil : "structured:\(spec)"
    }

    /// A spec Pilot can start the brain with: `vendor:model`, printable,
    /// no spaces, at most 200 characters.
    public static func valid(_ spec: String) -> Bool {
        let parts = spec.split(separator: ":", maxSplits: 1)
        return parts.count == 2 && !parts[0].isEmpty && !parts[1].isEmpty && spec.count <= 200
            && !spec.contains(where: { $0.isWhitespace || $0.isNewline })
    }
}

/// Reads where the brain listens from what it prints when it starts:
/// `pilot-brain: listening on ws://127.0.0.1:PORT/v1/session (...)`.
public enum BrainAddress {
    public static func parse(_ line: String) -> URL? {
        guard let start = line.range(of: "listening on ws://") else { return nil }
        let rest = line[start.lowerBound...].dropFirst("listening on ".count)
        let url = rest.prefix { !$0.isWhitespace }
        guard let parsed = URL(string: String(url)), parsed.scheme == "ws",
              parsed.host == "127.0.0.1", parsed.port != nil else { return nil }
        return parsed
    }
}
