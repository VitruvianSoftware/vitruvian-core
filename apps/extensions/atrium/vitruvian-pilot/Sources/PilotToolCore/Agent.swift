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
import CoreServices
import Foundation
import FreefallCore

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
    /// The picked app Pilot is opening before the task runs.
    public var opening: String?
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
    /// Why the last Allow did not count, while the confirmation still waits.
    public var allowIgnored: String?
    public var model: String = AgentModels.defaultSpec
    /// An API key is saved in the Keychain for the model's vendor.
    public var hasKey = false
    /// The live providers' models (Ollama, oMLX, agy), by provider; empty
    /// until first read.
    public var modelLists: [String: ProviderModels] = [:]
    /// The provider picked when it is not the model's own: Other, to type
    /// a spec. Nil: the model's provider.
    public var providerPick: ModelProvider?

    /// The provider the panel shows.
    public var provider: ModelProvider { providerPick ?? ModelProvider.of(model) }
    /// A model was picked while a task ran: the brain restarts with it when
    /// the task ends.
    public var modelAfterTask = false
    /// Sign in with ChatGPT (`codex login` through the brain).
    public var chatgptLogin: ChatGPTLogin = .idle
    /// The routines Pilot keeps (Atrium's storage), and a finished task the
    /// brain offers to keep as one.
    public var routines: [NamedRoutine] = []
    public var routineOffer: RoutineOffer?
    /// Get a small local model (Ollama pulls it).
    public var localPull: LocalPull = .idle
    /// The last steps' clock reports (`PilotTimings`).
    public var clocks: [ClockReport] = []
    /// Custom display name of the active companion, or `nil` when default.
    public var companionName: String?
    /// Freefall's Live mode, as the brain reports it, the Live model picked
    /// in the settings (nil: off), whose it is and whether its key is saved.
    public var live = LiveStatus()
    public var liveSpec: String?
    public var liveCompany: String?
    public var hasLiveKey = false

    /// Display name shown beside Pilot's spoken replies (`companionName` when customized, else `"Pilot"`).
    public var displayName: String {
        guard let name = companionName?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty else {
            return "Pilot"
        }
        return name
    }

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

    /// What the panel says under a provider's models.
    public static func providerHint(_ p: ModelProvider) -> String? {
        switch p {
        case .ollama, .omlx: return "Runs on this Mac: no key, no cost."
        case .agy: return "Your Antigravity plan, no key. Runs in a sandbox. Helium Medium or higher aims best on a wide screen."
        case .claudeCode: return "Your Claude plan through Claude Code, no key. Runs in a sandbox with no tools."
        case .copilot: return "Your GitHub Copilot plan, no key. Runs in a sandbox; its tools are always refused."
        case .chatgpt: return "Your ChatGPT plan through the Codex CLI, no key. Runs in a sandbox with one tool: handing Pilot its commands. An API-key sign-in is never used."
        case .anthropic, .openai, .gemini, .openrouter, .vercel, .trustedrouter, .geminiComputerUse:
            return "Needs an API key; billed by the vendor per use."
        case .azure:
            return "Type azure:<deployment>. Needs your resource's address (Atrium's Settings, Pilot) and its key; billed by Azure."
        case .other: return nil
        }
    }

    /// What the panel says under App while it is Whole screen.
    public static func wholeScreenHint(_ mode: AgentMode) -> String {
        mode == .background
            ? "Background needs an app: pick the one Pilot works in."
            : "Pick an app: Pilot then reads its buttons and fields, so it asks you less, and the rest of your screen can't throw it off."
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

    /// Where Pilot looks for apps that are not running (top level only).
    public static let folders: [URL] = [
        "/Applications", "/System/Applications", "/System/Applications/Utilities",
        NSHomeDirectory() + "/Applications",
    ].map { URL(fileURLWithPath: $0, isDirectory: true) }

    /// The apps in `folders`, by name (the bundle's file name), the first
    /// folder winning a name found twice.
    public static func installed(in folders: [URL] = folders) -> [String: URL] {
        var out: [String: URL] = [:]
        for folder in folders {
            let items = (try? FileManager.default.contentsOfDirectory(
                at: folder, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles])) ?? []
            for url in items where url.pathExtension == "app" {
                let name = url.deletingPathExtension().lastPathComponent
                if !name.isEmpty, name.count <= 128, out[name] == nil { out[name] = url }
            }
        }
        return out
    }

    /// One App choice: an app by name, and whether it runs now.
    public struct Choice: Equatable, Sendable {
        public var name: String
        public var running: Bool
        public init(name: String, running: Bool) {
            self.name = name
            self.running = running
        }

        /// What the picker shows: an app that is not running is opened when
        /// a task starts.
        public var title: String { running ? name : "\(name) (not open)" }
    }

    /// Apps the picker lists besides Whole screen: Atrium shows at most 64
    /// options in one.
    public static let maxChoices = 63

    /// The App picker: `keeping` (the current choice) first when it is not
    /// running, then running apps by name, then installed apps that are not
    /// running (Pilot opens them when a task starts) in the order given
    /// (most recently used first), at most `limit`.
    public static func choices(running: [String], installed: [String], keeping: String?,
                               limit: Int = maxChoices) -> [Choice] {
        let up = running.reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
        var out: [Choice] = []
        if let keeping, !up.contains(keeping) { out.append(Choice(name: keeping, running: false)) }
        out += up.map { Choice(name: $0, running: true) }
        for name in installed where !out.contains(where: { $0.name == name }) {
            out.append(Choice(name: name, running: false))
        }
        return Array(out.prefix(limit))
    }

    /// The App picker for this Mac now.
    public static func choices(keeping: String?) -> [Choice] {
        choices(running: running(limit: maxChoices), installed: installedNow().recent, keeping: keeping)
    }

    /// App names, most recently used first (Spotlight's last-used date),
    /// then never-used ones by name.
    public static func byRecentUse(_ apps: [String: URL]) -> [String] {
        let used = apps.mapValues { url -> Date? in
            guard let item = MDItemCreateWithURL(nil, url as CFURL) else { return nil }
            return MDItemCopyAttribute(item, kMDItemLastUsedDate) as? Date
        }
        return apps.keys.sorted { a, b in
            switch (used[a] ?? nil, used[b] ?? nil) {
            case let (x?, y?) where x != y: return x > y
            case (_?, nil): return true
            case (nil, _?): return false
            default: return a.localizedCaseInsensitiveCompare(b) == .orderedAscending
            }
        }
    }

    nonisolated(unsafe) private static var cache: (at: Date, apps: [String: URL], recent: [String])?

    /// `installed()` and its names by recent use, read again at most once a
    /// minute (the panel redraws often).
    public static func installedNow() -> (apps: [String: URL], recent: [String]) {
        if let c = cache, Date().timeIntervalSince(c.at) < 60 { return (c.apps, c.recent) }
        let apps = installed()
        let recent = byRecentUse(apps)
        cache = (Date(), apps, recent)
        return (apps, recent)
    }

    /// Whether `name` (an app's name or bundle id) is running.
    public static func isRunning(_ name: String) -> Bool {
        NSWorkspace.shared.runningApplications.contains { $0.localizedName == name || $0.bundleIdentifier == name }
    }

    /// Whether the process has an ordinary window on screen.
    public static func hasWindow(pid: pid_t) -> Bool {
        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
        return list.contains { w in
            guard (w[kCGWindowOwnerPID as String] as? pid_t) == pid, (w[kCGWindowLayer as String] as? Int) == 0,
                  let b = w[kCGWindowBounds as String] as? [String: CGFloat] else { return false }
            return (b["Width"] ?? 0) >= 100 && (b["Height"] ?? 0) >= 100
        }
    }

    /// Opens the app at `url` (to the front only when `activate`), then waits
    /// up to `timeout` for a window, which Pilot needs to see it. `done` runs
    /// on the main queue: false when the app did not open.
    public static func open(_ url: URL, activate: Bool, timeout: TimeInterval = 15,
                            done: @escaping @Sendable (Bool) -> Void) {
        let config = NSWorkspace.OpenConfiguration()
        config.activates = activate
        NSWorkspace.shared.openApplication(at: url, configuration: config) { app, error in
            guard let app, error == nil else {
                DispatchQueue.main.async { done(false) }
                return
            }
            let pid = app.processIdentifier
            let deadline = Date().addingTimeInterval(timeout)
            @Sendable func poll() {
                // No window in time: go on; the brain says if it sees nothing.
                if hasWindow(pid: pid) || Date() > deadline {
                    done(true)
                    return
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { poll() }
            }
            DispatchQueue.main.async { poll() }
        }
    }
}

/// How big the screenshots the model sees are (patch 002). Freefall caps a
/// frame's long edge at 1280 pixels, so a 32:9 screen (7680 x 2160) reached
/// the model at 1280 x 360, shrunk 6 times, and a play button was 8 pixels
/// wide. Pilot keeps the short edge at 720 pixels, the long edge growing up
/// to 2560: a 16:9 screen is unchanged (1280 x 720), a 32:9 one is 2560 x 720.
public enum PilotCapture {
    public static let minShortEdge = 720
    public static let maxLongEdge = 2560

    /// Sets patch 002's environment for Freefall's capture, before a session
    /// reads it.
    public static func apply() {
        setenv("FREEFALL_FRAME_MIN_SHORT_EDGE", String(minShortEdge), 1)
        setenv("FREEFALL_FRAME_MAX_LONG_EDGE", String(maxLongEdge), 1)
    }
}

/// Drive clicks that land (patch 003). A task starts from Atrium's panel, so
/// another app is usually in front when Pilot clicks; macOS then spends the
/// click making the clicked app active and the page under it never sees it
/// (a YouTube video stayed paused; measured 2026-12-18). With this on, the
/// app under the click comes forward first.
public enum PilotClicks {
    public static func apply() {
        setenv("FREEFALL_ACTIVATE_BEFORE_CLICK", "1", 1)
    }
}

/// The models Pilot plans with: a Freefall provider spec, and the
/// environment variable its key goes in.
public enum AgentModels {
    /// A model on this Mac through Ollama: no key and no cost.
    public static let defaultSpec = "ollama:gemma4:26b"
    /// The default spec's model, as Ollama names it.
    public static let defaultModelName = "gemma4:26b"

    /// The environment variable the brain reads the vendor's key from; none
    /// for models on this Mac.
    public static func keyName(for spec: String) -> String? {
        let vendor = spec.split(separator: ":", maxSplits: 1).first.map {
            $0.trimmingCharacters(in: .whitespaces).lowercased()
        } ?? ""
        switch vendor {
        case "openai": return "OPENAI_API_KEY"
        case "anthropic", "claude": return "ANTHROPIC_API_KEY"
        case "gemini", "google", "gemini-computer-use": return "GEMINI_API_KEY"
        case "openrouter": return "OPENROUTER_API_KEY"
        case "deepseek": return "DEEPSEEK_API_KEY"
        case "vercel": return "AI_GATEWAY_API_KEY"
        case "trustedrouter": return "TRUSTEDROUTER_API_KEY"
        case "azure": return "AZURE_OPENAI_API_KEY"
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
        keyName(for: spec) == "OPENAI_API_KEY" ? nil : "structured:\(brainSpec(for: spec))"
    }

    /// oMLX (an MLX model server on this Mac): `omlx:<model>` in the Model
    /// field. Its address and key are read from oMLX's own settings.
    public static let omlxVendor = "omlx"

    /// The spec the brain starts with: oMLX is an OpenAI-compatible server
    /// to it; every other spec goes as typed.
    public static func brainSpec(for spec: String) -> String {
        guard let model = omlxModel(spec) else { return spec }
        return "openai-compatible:\(model)"
    }

    /// What the brain needs besides the spec: for oMLX, its address
    /// (`server.host`/`server.port` in `~/.omlx/settings.json`, else
    /// 127.0.0.1:8000) and its API key (`~/.omlx/api-key`), when it has one.
    public static func brainEnv(for spec: String, omlxHome: URL = defaultOMLXHome) -> [String: String] {
        guard omlxModel(spec) != nil else { return [:] }
        var host = "127.0.0.1", port = 8000
        if let data = try? Data(contentsOf: omlxHome.appendingPathComponent("settings.json")),
           let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let server = json["server"] as? [String: Any] {
            if let h = server["host"] as? String, !h.isEmpty, h != "0.0.0.0" { host = h }
            if let p = server["port"] as? Int, (1...65535).contains(p) { port = p }
        }
        var env = ["FREEFALL_OPENAI_COMPATIBLE_BASE_URL": "http://\(host):\(port)/v1"]
        if let key = try? String(contentsOf: omlxHome.appendingPathComponent("api-key"), encoding: .utf8)
            .trimmingCharacters(in: .whitespacesAndNewlines), !key.isEmpty {
            env["OPENAI_COMPATIBLE_API_KEY"] = key
        }
        return env
    }

    public static let defaultOMLXHome = URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent(".omlx")

    /// The model of an `omlx:<model>` spec.
    static func omlxModel(_ spec: String) -> String? {
        let parts = spec.split(separator: ":", maxSplits: 1)
        guard parts.count == 2, parts[0].trimmingCharacters(in: .whitespaces).lowercased() == omlxVendor else { return nil }
        let model = parts[1].trimmingCharacters(in: .whitespaces)
        return model.isEmpty ? nil : model
    }

    /// A spec Pilot can start the brain with: `vendor:model`, printable,
    /// no spaces, at most 200 characters.
    public static func valid(_ spec: String) -> Bool {
        let parts = spec.split(separator: ":", maxSplits: 1)
        return parts.count == 2 && !parts[0].isEmpty && !parts[1].isEmpty && spec.count <= 200
            && !spec.contains(where: { $0.isWhitespace || $0.isNewline })
    }
}

/// Freefall's six clocks per step (`freefall replay`): kept for the panel
/// and written to a JSONL file.
public enum PilotTimings {
    public static let kept = 50
    /// (title, field) in Freefall's order.
    public static let clocks: [(String, KeyPath<ClockReport, Double?>)] = [
        ("Seeing the screen", \.obs), ("Network", \.net), ("Model", \.inf), ("Line", \.line),
        ("Dispatch", \.disp), ("App response", \.app), ("Feedback", \.fb),
    ]

    public static func keep(_ r: ClockReport, in list: [ClockReport]) -> [ClockReport] {
        Array((list + [r]).suffix(kept))
    }

    /// Each clock's median over `list`, in milliseconds, for the clocks
    /// any step reported.
    public static func medians(_ list: [ClockReport]) -> [(String, Int)] {
        clocks.compactMap { title, key in
            let v = list.compactMap { $0[keyPath: key] }.filter(\.isFinite).sorted()
            guard !v.isEmpty else { return nil }
            let mid = v.count / 2
            let m = v.count % 2 == 1 ? v[mid] : (v[mid - 1] + v[mid]) / 2
            return (title, Int((m * 1000).rounded()))
        }
    }

    public static func append(_ r: ClockReport, to url: URL) {
        guard var line = try? JSONEncoder().encode(r) else { return }
        line.append(0x0A)
        if let h = try? FileHandle(forWritingTo: url) {
            _ = try? h.seekToEnd()
            try? h.write(contentsOf: line)
            try? h.close()
        } else {
            FileManager.default.createFile(atPath: url.path, contents: line, attributes: [.posixPermissions: 0o600])
        }
    }
}

/// Live mode: on, being started, why it stopped, what it last heard.
public struct LiveStatus: Equatable, Sendable {
    public var on = false
    public var starting = false
    public var error: String?
    public var heard: String?
    public init(on: Bool = false, starting: Bool = false, error: String? = nil, heard: String? = nil) {
        self.on = on
        self.starting = starting
        self.error = error
        self.heard = heard
    }
}

/// Where getting the one-click local model is.
public enum LocalPull: Equatable, Sendable {
    case idle
    case pulling(status: String, fraction: Double?)
    case failed(String)

    public var running: Bool {
        if case .pulling = self { return true }
        return false
    }
}

/// A finished task the brain says can be kept as a routine: its steps
/// replay in the same app without the model.
public struct RoutineOffer: Equatable, Sendable {
    public var title: String
    public var plan: RoutinePlan
    public init(title: String, plan: RoutinePlan) {
        self.title = title
        self.plan = plan
    }
}

/// Pilot's routines: kept in Atrium's storage as JSON, at most 32 (the
/// brain takes 32), each name unique.
public enum PilotRoutines {
    public static let storageKey = "routines"
    public static let max = 32

    public static func decode(_ json: String?) -> [NamedRoutine] {
        guard let data = json?.data(using: .utf8),
              let list = try? JSONDecoder().decode([NamedRoutine].self, from: data) else { return [] }
        return Array(list.prefix(max))
    }

    public static func encode(_ list: [NamedRoutine]) -> String {
        (try? String(decoding: JSONEncoder().encode(Array(list.prefix(max))), as: UTF8.self)) ?? "[]"
    }

    /// The name a person typed, as a routine is called by ("run <name>"):
    /// one line, at most 64 characters; nil when nothing is left.
    public static func name(_ typed: String) -> String? {
        let one = typed.split(whereSeparator: \.isNewline).joined(separator: " ")
            .trimmingCharacters(in: .whitespaces)
        return one.isEmpty ? nil : String(one.prefix(64))
    }

    /// `list` with `routine` added, replacing one of the same name.
    public static func saving(_ routine: NamedRoutine, in list: [NamedRoutine]) -> [NamedRoutine] {
        var out = list.filter { $0.name.lowercased() != routine.name.lowercased() }
        out.append(routine)
        return Array(out.suffix(max))
    }
}

/// Where Sign in with ChatGPT is.
public enum ChatGPTLogin: Equatable, Sendable {
    case idle
    /// `codex login` runs; `link` is its sign-in page once it printed one.
    case waiting(link: URL?)
    case failed(String)

    public var running: Bool {
        if case .waiting = self { return true }
        return false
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
