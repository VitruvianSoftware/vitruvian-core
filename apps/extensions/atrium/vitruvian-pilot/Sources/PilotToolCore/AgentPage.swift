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

import VitruvianToolKit
import VitruvianToolProtocol

/// The block ids of the agent's part of the island.
public enum AgentBlocks {
    public static let task = "task"
    public static let mode = "mode"
    public static let app = "targetApp"
    public static let talk = "talk"
    public static let stop = "stop"
    public static let model = "model"
    public static let provider = "modelProvider"
    public static let modelPick = "modelPick"
    public static let chatgptSignIn = "chatgptSignIn"
    public static let routineName = "routineName"
    public static let localPull = "localPull"
    public static let live = "live"
    public static let liveKey = "liveKey"
    public static let routineDismiss = "routineDismiss"
    public static func routineRun(_ i: Int) -> String { "routine.run.\(i)" }
    public static func routineDelete(_ i: Int) -> String { "routine.delete.\(i)" }
    /// (run?, index) for a routine button's id, or nil.
    public static func routineButton(_ block: String) -> (Bool, Int)? {
        for (prefix, run) in [("routine.run.", true), ("routine.delete.", false)] where block.hasPrefix(prefix) {
            if let i = Int(block.dropFirst(prefix.count)) { return (run, i) }
        }
        return nil
    }
    public static let key = "apiKey"
    /// `allow.<id>` / `deny.<id>`: answers that name the confirmation they
    /// answer, so a late click (a notification, an old page) never answers
    /// a newer one. A block id is letters, digits, dots, hyphens and
    /// underscores only (the app refuses the whole page otherwise).
    public static func allow(_ id: String) -> String { "allow.\(id)" }
    public static func deny(_ id: String) -> String { "deny.\(id)" }

    /// The answer a block id carries: (approved, confirmation id), or nil.
    public static func answer(_ block: String) -> (Bool, String)? {
        if block.hasPrefix("allow.") { return (true, String(block.dropFirst("allow.".count))) }
        if block.hasPrefix("deny.") { return (false, String(block.dropFirst("deny.".count))) }
        return nil
    }
}

public extension AgentState {
    /// The agent's part of the island: what to do, in which mode, what it
    /// is doing, the last tasks, and the model it plans with.
    /// `composer`: the app draws a field's own submit button (`ui.composer`);
    /// without it, Return submits.
    @UITreeBuilder
    func blocks(ready: Bool,
                composer: Bool,
                companion: CompanionStudioState = CompanionStudioState(),
                workflows: PilotWorkflowPanelState = PilotWorkflowPanelState(),
                telemetry: PilotTelemetrySummary = PilotTelemetrySummary()) -> [UIBlock] {
        heading("Ask Pilot")
        choice(AgentBlocks.mode, title: "Mode", value: mode.rawValue,
               options: AgentMode.allCases.map { UIChoiceOption(value: $0.rawValue, title: .plain($0.title)) },
               enabled: !busy)
        text(.plain(mode.help), style: .secondary)
        choice(AgentBlocks.app, title: "App", value: targetApp ?? "",
               options: [UIChoiceOption(value: "", title: "Whole screen")]
                   + AgentApps.choices(keeping: targetApp).map { UIChoiceOption(value: $0.name, title: .plain($0.title)) },
               enabled: !busy)
        if targetApp == nil {
            text(.plain(AgentState.wholeScreenHint(mode)), style: .secondary)
        }
        if let opening {
            text(.plain("Opening \(opening)…"), style: .secondary)
        }
        field(AgentBlocks.task, placeholder: "What should Pilot do?", submitTitle: composer ? "Run" : nil,
              submitIcon: composer ? "play.fill" : nil, clearOnSubmit: composer ? true : nil)
        switch voice {
        case .idle:
            button(AgentBlocks.talk, "Talk", enabled: !busy)
        case .listening:
            button(AgentBlocks.talk, "Send what I said", style: .prominent)
            text("Listening. Say what Pilot should do, then press it again (or Pilot: Talk).", style: .secondary)
        case .transcribing:
            text("Turning what you said into the task…", style: .secondary)
        }
        if let spec = liveSpec, let company = liveCompany {
            if !hasLiveKey {
                field(AgentBlocks.liveKey, title: .plain("Live: your \(company) API key"), kind: .secret,
                      submitTitle: composer ? "Save" : nil, clearOnSubmit: composer ? true : nil)
            } else if live.on || live.starting {
                button(AgentBlocks.live, live.on ? "End live" : "Starting live…", style: .prominent, enabled: live.on)
            } else {
                button(AgentBlocks.live, "Go live", enabled: !busy)
            }
            let liveNote = spec.hasPrefix("gemini-duplex:")
                ? "Full-duplex Live (\(spec)) streams your microphone and screen to \(company) while it is on. Talk naturally or interrupt anytime; say stop, or press Esc twice, to end what it is doing."
                : "Live (\(spec)) streams your microphone and screen to \(company) while it is on. Say stop, or press Esc twice, to end what it is doing."
            text(.plain(liveNote), style: .secondary)
            if let why = live.error { text(.plain("Live: \(why)"), style: .secondary) }
            if let heard = live.heard, live.on { text(.plain("Live heard: \(heard)"), style: .secondary) }
        }
        if let heard, voice == .idle {
            text(.plain("Heard: \(heard)"), style: .secondary)
        }
        if companion.hasDraftBanner {
            divider()
            companion.draftBlocks()
            divider()
        }
        if !ready {
            text("Pilot needs Screen Recording and Accessibility for Vitruvian Atrium before it can see or act.",
                 style: .secondary)
        }
        row(nil, .plain(statusTitle), subtitle: statusDetail.map { .plain($0) }, icon: statusIcon)
        if let confirm {
            text(.plain("Pilot wants to: \(confirm.summary)"))
            if let allowIgnored { text(.plain(allowIgnored), style: .secondary) }
            button(AgentBlocks.allow(confirm.id), "Allow")
            button(AgentBlocks.deny(confirm.id), "Deny")
        }
        if busy {
            button(AgentBlocks.stop, "Stop")
        }
        if let said {
            text(.plain("\(displayName): \(said)"))
        }
        if let error {
            text(.plain(error), style: .secondary)
        }
        if let offer = routineOffer {
            text(.plain("Keep “\(offer.title)” as a routine? It runs again in this app without the model."))
            field(AgentBlocks.routineName, placeholder: .plain(offer.title), submitTitle: composer ? "Keep" : nil)
            button(AgentBlocks.routineDismiss, "Not now")
        }
        if !routines.isEmpty {
            heading("Routines", section: true)
            for (i, r) in routines.enumerated() {
                row(nil, .plain(r.name), subtitle: .plain("\(r.plan.target), \(r.plan.steps.count) steps"), icon: "repeat")
                button(AgentBlocks.routineRun(i), .plain("Run \(r.name)"), enabled: !busy)
                button(WorkflowBlocks.promoteRoutine(i), "Make multi-app workflow")
                button(AgentBlocks.routineDelete(i), "Delete")
            }
        }
        workflows.islandBlocks(busy: busy, composer: composer)
        if !steps.isEmpty {
            list("steps", steps.enumerated().map { i, s in
                UIListRow(id: "step\(i)", title: .plain(s), icon: s.hasPrefix("Would: ") ? "eye" : "checkmark")
            })
        }
        let timings = PilotTimings.medians(clocks)
        if !timings.isEmpty {
            list("timings", timings.map { name, ms in
                UIListRow(id: "clock.\(name.lowercased().replacingOccurrences(of: " ", with: "-"))", title: .plain(name),
                          subtitle: .plain("\(ms) ms, median of the last \(clocks.count) steps"), icon: "timer")
            })
        }
        if telemetry.totalTasks > 0 {
            row(nil, "Usage & reliability", subtitle: .plain(telemetry.headline), icon: "chart.bar")
            if let rLine = telemetry.routineHeadline {
                row(nil, "Routine reliability", subtitle: .plain(rLine), icon: "repeat")
            }
        }
        if !history.isEmpty {
            list("history", history.map { t in
                UIListRow(id: t.id, title: .plain(t.title), subtitle: (t.note ?? t.state).isEmpty ? nil : .plain(t.note ?? t.state),
                          icon: AgentState.icon(for: t.state))
            })
        }
        divider()
        companion.studioBlocks(composer: composer, standalone: false)
        divider()
        choice(AgentBlocks.provider, title: "Provider", value: provider.rawValue,
               options: ModelProvider.allCases.map { p in
                   let problem = p.isLive ? modelLists[p.rawValue]?.problem : nil
                   return UIChoiceOption(value: p.rawValue, title: .plain(problem.map { "\(p.title): \($0)" } ?? p.title))
               })
        if modelAfterTask {
            text(.plain("Pilot switches to \(model) when this task ends."), style: .secondary)
        }
        if provider == .other {
            field(AgentBlocks.model, title: "Model", value: model, placeholder: .plain(AgentModels.defaultSpec),
                  submitTitle: composer ? "Use" : nil)
            text("vendor:model, for any model Pilot's brain knows (deepseek:, vllm:, openai-compatible: …).",
                 style: .secondary)
        } else if provider == .azure {
            field(AgentBlocks.model, title: "Deployment", value: ModelProvider.of(model) == .azure ? model : "",
                  placeholder: "azure:my-deployment", submitTitle: composer ? "Use" : nil)
            if let hint = AgentState.providerHint(provider) { text(.plain(hint), style: .secondary) }
        } else {
            let current = ModelProvider.of(model) == provider ? ModelProvider.model(model) : nil
            let options = PilotModels.options(provider, lists: modelLists, current: current)
            if options.isEmpty {
                let why = modelLists[provider.rawValue]?.problem ?? "reading its models…"
                text(.plain("\(provider.title): \(why)."), style: .secondary)
            } else {
                choice(AgentBlocks.modelPick, title: "Model", value: current ?? "",
                       options: options.map { UIChoiceOption(value: $0, title: .plain($0)) })
            }
            if let hint = AgentState.providerHint(provider) {
                text(.plain(hint), style: .secondary)
            }
            if provider == .ollama {
                let list = modelLists[provider.rawValue]
                switch localPull {
                case let .pulling(status, fraction):
                    progress(fraction, label: .plain("Getting \(PilotModels.localStarter): \(status)"))
                case let .failed(why):
                    text(.plain(why), style: .secondary)
                    button(AgentBlocks.localPull, .plain("Try again: get \(PilotModels.localStarter)"), enabled: !busy)
                case .idle:
                    if list?.problem == "not running" {
                        link("Get Ollama (runs models on this Mac)", url: "https://ollama.com/download")
                    } else if let list, !list.models.contains(PilotModels.localStarter) {
                        button(AgentBlocks.localPull,
                               .plain("Get a small local model (\(PilotModels.localStarter), \(PilotModels.localStarterSize))"),
                               enabled: !busy)
                    }
                }
            }
            if provider == .chatgpt {
                switch chatgptLogin {
                case let .waiting(page):
                    text("Finish signing in with ChatGPT on the page that opened in your browser.", style: .secondary)
                    if let page { link("Open the sign-in page", url: page.absoluteString) }
                case let .failed(why):
                    text(.plain(why), style: .secondary)
                    button(AgentBlocks.chatgptSignIn, "Sign in with ChatGPT", enabled: !busy)
                case .idle:
                    if PilotModels.needsChatGPTSignIn(modelLists) {
                        button(AgentBlocks.chatgptSignIn, "Sign in with ChatGPT", enabled: !busy)
                    }
                }
            }
        }
        if AgentModels.keyName(for: model) != nil {
            field(AgentBlocks.key, title: .plain(hasKey ? "API key (saved)" : "API key"), kind: .secret,
                  submitTitle: composer ? "Save" : nil, clearOnSubmit: composer ? true : nil)
            text("Kept in your Keychain; Pilot gives it only to its own brain.", style: .secondary)
        }
    }

    var statusTitle: String {
        switch phase {
        case .idle: return pending == nil ? "Ready" : "Starting"
        case .starting: return "Starting the brain"
        case .ready: return label.isEmpty ? "Ready" : label
        case .failed: return "Stopped"
        }
    }

    var statusDetail: String? {
        switch phase {
        case .ready, .idle: return "\(mode.title), \(model)"
        case .starting: return model
        case .failed(let why): return why
        }
    }

    var statusIcon: String {
        switch phase {
        case .failed: return "xmark.octagon"
        case .starting: return "hourglass"
        case .ready where label == "Waiting for you": return "hand.raised"
        case .ready where busy: return "bolt.horizontal"
        default: return "checkmark.circle"
        }
    }

    static func icon(for state: String) -> String {
        switch state {
        case "done": return "checkmark.circle"
        case "active": return "bolt.horizontal"
        case "stopped": return "xmark.octagon"
        default: return "circle"
        }
    }
}
