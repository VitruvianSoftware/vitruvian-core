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
import FreefallClient
import FreefallCore

/// Runs Pilot's agent: starts the Rust brain next to `bin/tool` as Freefall's
/// app starts its brain (a fresh owner token, the model's key from the
/// Keychain, both in the child's environment only; the brain exits when this
/// process closes its stdin), connects Freefall's client session to it, and
/// sends the tasks the person types. Every method runs on the main thread;
/// `changed` is called there after each update.
public final class AgentRunner {
    public private(set) var state = AgentState()
    /// Atrium's Settings for Pilot; a change applies from the next task.
    public private(set) var preferences = PilotPreferences()
    /// Fast Decider & Safety settings (Auto / Gemini Decision 2 / Match planner / OpenAI / Local).
    public private(set) var deciderSettings = PilotDeciderSettings()
    /// Spoken reply voice output settings (Auto / Vitruvian Speaker / Mac system voice).
    public private(set) var voiceSettings = PilotVoiceSettings()
    /// Gated Fast-Lane settings (headless web research, allow-listed Shortcuts, MCP tools).
    public private(set) var fastlaneSettings = PilotFastLaneSettings()
    /// Path to `<ToolData>/fastlane/settings.json` passed to `pilot-brain`.
    public private(set) var fastlaneConfigPath: String?
    /// Per-App Notes toggle (`FREEFALL_APP_NOTES`).
    public private(set) var appNotesSettings = PilotAppNotesSettings()
    /// Precision Pointer Lane (Dexter) settings (`FREEFALL_POINTER`, `FREEFALL_DEXTER_*`).
    public private(set) var pointerSettings = PilotPointerSettings()
    /// Path to `<ToolData>/routines/workflows.json` passed to `pilot-brain`.
    public private(set) var workflowConfigPath: String?
    /// Telemetry & OTLP export settings (`FREEFALL_METRICS_LOG`, `FREEFALL_OTLP_ENDPOINT`).
    public private(set) var telemetrySettings = PilotTelemetrySettings()
    /// Discovered Vitruvian Speaker executable path, if installed on this Mac.
    public private(set) var speakerExecutablePath: String?
    /// Out-of-process reply speaker routing non-Live replies through Vitruvian Speaker with Mac fallback.
    public var replySpeaker: PilotReplySpeaker?
    /// Active companion profile (`FREEFALL_COMPANION_NAME`, `FREEFALL_COMPANION_TONE`).
    public private(set) var companion: CompanionProfile = .default
    /// Called on the main thread whenever `state` changed.
    public var changed: () -> Void = {}
    /// Optional interceptor for explicit companion customize/reset prompts before running
    /// a screen task (called for both typed prompts and push-to-talk speech). Return `true`
    /// when handled so no screen task starts.
    public var companionIntentHandler: ((CompanionIntentResult) -> Bool)?

    private var brain: Process?
    private var brainInput: Pipe?
    private var session: ClientSession?
    private var overlay: OverlayController?
    private var confirms: ConfirmBridge?
    private var approvals: ApprovalOrigin?
    private var celebratingOverlay: OverlayController?
    private var celebrateToken: UInt64 = 0
    private var needsBrainRestart = false
    /// Spoken pointer captured when push-to-talk started, waiting for the brain to connect.
    private var pendingSpokenPointer: CGPoint?
    private var pendingIsSpoken = false
    private let brainPath: String
    private let logURL: URL

    /// Freefall's `--self-test`: the scripted Demo model in dry-run, a plain
    /// gray frame twice a second instead of the screen, no input tap, no
    /// overlay. Proves the brain and the session without any permission.
    public var selfTest = false

    /// `brainPath`: the brain binary (`bin/pilot-brain` beside `bin/tool`);
    /// `logs`: where brain.log and session.log go (tests pass their own).
    public init(brainPath: String, logs: URL? = nil) {
        self.brainPath = brainPath
        let logs = logs ?? FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Logs/Vitruvian Pilot")
        try? FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        logURL = logs.appendingPathComponent("brain.log")
        sessionLogURL = logs.appendingPathComponent("session.log")
        clocksURL = logs.appendingPathComponent("clocks.jsonl")
        metricsURL = logs.appendingPathComponent("metrics.jsonl")
        if KeychainStore.service != AgentRunner.keychainService {
            KeychainStore.service = AgentRunner.keychainService
        }
        state.hasKey = AgentModels.keyName(for: state.model).map { KeychainStore.has(account: $0) } ?? false
        speakerExecutablePath = VitruvianSpeakerBridge.discoverExecutable(ownExecutablePath: CommandLine.arguments.first)
    }

    /// True when non-Live spoken replies are enabled and routed through Vitruvian Speaker
    /// instead of upstream `ClientSession`'s built-in `AVSpeechSynthesizer`.
    public var usesExternalSpeaker: Bool {
        !selfTest && preferences.speakReplies && voiceSettings.resolve(speakerExecutablePath: speakerExecutablePath).usesVitruvianSpeaker
    }

    /// What each session did, one line per event (labels, tasks, steps,
    /// what Pilot said, errors and the client's own log): in
    /// `~/Library/Logs/Vitruvian Pilot/session.log`, started afresh with
    /// each brain. Never holds a key.
    public let sessionLogURL: URL
    private var sessionLog: FileHandle?
    /// Freefall's six clocks for each step (observation, transport,
    /// inference, line, dispatch, app response, feedback), one JSON line
    /// each, in `clocks.jsonl` beside session.log; the panel shows medians.
    public let clocksURL: URL
    /// Per-task token, cost, and reliability metrics written by `pilot-brain`.
    public let metricsURL: URL

    func note(_ line: String) {
        let stamp = ISO8601DateFormatter.string(from: Date(), timeZone: .current,
                                                formatOptions: [.withFullTime, .withFractionalSeconds])
        sessionLog?.write(Data("\(stamp) \(line)\n".utf8))
    }

    /// Pilot's own Keychain service for model keys.
    public static let keychainService = "dev.vitruvian.pilot"

    /// Runs `text` as a task, starting the brain first when needed.
    public func run(_ text: String) {
        let task = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !task.isEmpty else { return }
        // Intercept explicit companion customize/reset intents before touching the screen or brain.
        if !selfTest {
            let intent = CompanionIntent.classify(task)
            if intent != .none, companionIntentHandler?(intent) == true {
                note("companion intent intercepted: \(task)")
                return
            }
        }
        // If a companion or decider update arrived while the previous task or Live session
        // was active, apply it now once idle before the new task starts.
        if needsBrainRestart, !state.busy && !state.live.on && !state.live.starting {
            needsBrainRestart = false
            shutdown()
        }
        // Background acts inside one app while the person keeps the front
        // one. With no app picked, keys go to whatever is in front: a live
        // run typed into the person's own window. Refuse it.
        if state.mode == .background, state.targetApp == nil {
            state.error = Self.backgroundNeedsApp
            note("refused: \(Self.backgroundNeedsApp)")
            changed()
            return
        }
        // An app picked that is not running: open it first (Pilot can only
        // see and act in an app with a window), then run the task.
        if let app = state.targetApp, !AgentApps.isRunning(app) {
            guard let url = AgentApps.installedNow().apps[app] else {
                state.error = "\(app) is not open, and Pilot could not find it to open it. Open it, or pick another app."
                note("refused: \(app) is not running and was not found")
                changed()
                return
            }
            state.error = nil
            state.said = nil
            state.steps = []
            state.pending = task
            state.opening = app
            note("opening \(app)")
            changed()
            AgentApps.open(url, activate: state.mode == .drive || state.mode == .guide) { [weak self] ok in
                guard let self else { return }
                self.state.opening = nil
                // Stop while it opened: the task is dropped.
                guard self.state.pending == task else {
                    self.changed()
                    return
                }
                self.state.pending = nil
                if ok, AgentApps.isRunning(app) {
                    self.run(task)
                } else {
                    self.state.error = "Pilot could not open \(app)."
                    self.note("could not open \(app)")
                    self.changed()
                }
            }
            return
        }
        // Drive types into whatever is in front, and the client refuses keys
        // while the picked app is not (target_not_front). A task starts from
        // the island, so bring the picked app forward first; Background
        // never takes focus.
        if state.mode == .drive, let app = state.targetApp, !Self.bringForward(app) {
            note("could not bring \(app) forward")
        }
        state.error = nil
        state.said = nil
        state.steps = []
        switch state.phase {
        case .ready:
            if pendingIsSpoken {
                let p = pendingSpokenPointer
                pendingIsSpoken = false
                pendingSpokenPointer = nil
                session?.sendSpokenText(task, pointer: p)
            } else {
                session?.sendText(task)
            }
        case .starting:
            state.pending = task
        case .idle, .failed:
            state.pending = task
            start()
        }
        changed()
    }

    /// The brain's environment: Pilot's own, the model vendor's key from the
    /// Keychain, the resolved decider's key (e.g. `GEMINI_API_KEY` for Gemini
    /// Decision 2 on non-Gemini planners), a model server on this Mac (oMLX:
    /// its address and key), the active companion's name/tone, the owner token,
    /// and exit-with-app.
    public static func brainEnvironment(model: String, base: [String: String], token: String,
                                        key: (String) -> String?,
                                        omlxHome: URL = AgentModels.defaultOMLXHome,
                                        preferences: PilotPreferences = PilotPreferences(),
                                        companion: CompanionProfile = .default,
                                        deciderSettings: PilotDeciderSettings = PilotDeciderSettings(),
                                        fastlaneSettings: PilotFastLaneSettings = PilotFastLaneSettings(),
                                        fastlaneConfigPath: String? = nil,
                                        appNotesSettings: PilotAppNotesSettings = PilotAppNotesSettings(),
                                        pointerSettings: PilotPointerSettings = PilotPointerSettings(),
                                        workflowConfigPath: String? = nil,
                                        telemetrySettings: PilotTelemetrySettings = PilotTelemetrySettings(),
                                        metricsLogPath: String? = nil) -> [String: String] {
        var env = base
        env.removeValue(forKey: BrainLaunch.ownerTokenEnv)
        if let name = AgentModels.keyName(for: model), let value = key(name) {
            env[name] = value
        }
        env.merge(AgentModels.brainEnv(for: model, omlxHome: omlxHome)) { _, new in new }
        env.removeValue(forKey: "FREEFALL_ASK_EVERY_ACTION")
        env.removeValue(forKey: "FREEFALL_NUMBERS")
        env.removeValue(forKey: "FREEFALL_STT_LANGUAGE")
        env.removeValue(forKey: "FREEFALL_COMPANION_NAME")
        env.removeValue(forKey: "FREEFALL_COMPANION_TONE")
        env.removeValue(forKey: "FREEFALL_LIVE")
        env.removeValue(forKey: PilotDeciderSettings.promptInjectionGuardEnv)
        for keyName in PilotFastLaneSettings.strippedBrainEnvs {
            env.removeValue(forKey: keyName)
        }
        for keyName in PilotAppNotesSettings.strippedBrainEnvs {
            env.removeValue(forKey: keyName)
        }
        for keyName in PilotPointerSettings.strippedBrainEnvs {
            env.removeValue(forKey: keyName)
        }
        env.removeValue(forKey: PilotWorkflowStore.envKey)
        for keyName in PilotTelemetrySettings.strippedBrainEnvs {
            env.removeValue(forKey: keyName)
        }
        // Live's own key, when its company is not the model's.
        if let name = preferences.liveKeyName, env[name] == nil, let value = key(name) {
            env[name] = value
        }
        // Decider's own key (e.g. GEMINI_API_KEY for Gemini Decision 2 when planning with Ollama/oMLX/Claude).
        let deciderResolution = deciderSettings.resolve(for: model, hasKey: { key($0) != nil })
        if let deciderKey = PilotDeciderSettings.requiredKeyName(forDeciderSpec: deciderResolution.spec),
           env[deciderKey] == nil,
           let value = key(deciderKey) {
            env[deciderKey] = value
        }
        // Optional Firecrawl API key for richer headless web scraping when fast-lane web research is enabled.
        if fastlaneSettings.enabled && fastlaneSettings.webResearch,
           let fcKey = key(PilotFastLaneSettings.firecrawlKeyAccount) {
            env[PilotFastLaneSettings.firecrawlKeyAccount] = fcKey
        }
        // Optional Dexter API key from Keychain when Precision Pointer Lane is enabled.
        if pointerSettings.enabled,
           let dexterKey = key(PilotPointerSettings.dexterKeyAccount) {
            env[PilotPointerSettings.dexterKeyAccount] = dexterKey
        }
        env.merge(preferences.brainEnv) { _, new in new }
        env.merge(companion.brainEnv) { _, new in new }
        env.merge(deciderSettings.brainEnv) { _, new in new }
        env.merge(fastlaneSettings.brainEnv(configFilePath: fastlaneConfigPath)) { _, new in new }
        env.merge(appNotesSettings.brainEnv) { _, new in new }
        env.merge(pointerSettings.brainEnv) { _, new in new }
        if let wfPath = workflowConfigPath, !wfPath.isEmpty {
            env[PilotWorkflowStore.envKey] = wfPath
        }
        env.merge(telemetrySettings.brainEnv(metricsLogPath: metricsLogPath)) { _, new in new }
        env[BrainLaunch.ownerTokenEnv] = token
        env["FREEFALL_EXIT_WITH_APP"] = "1"
        return env
    }

    public static let backgroundNeedsApp =
        "Background works in one app: pick it under App first. With the whole screen, Pilot would type into whatever is in front."

    /// Push-to-talk's phase changed (with an error to show, if any).
    public func setVoice(_ phase: AgentVoice, error: String? = nil) {
        state.voice = phase
        if let error { state.error = error }
        note("voice \(phase.rawValue)\(error.map { ": \($0)" } ?? "")")
        changed()
    }

    /// Push-to-talk heard `text` (with the cursor snapshot captured when Talk
    /// started, if available): runs as a spoken task so instant commands like
    /// "click" and "scroll" land where the user pointed.
    public func heardSpeech(_ text: String, pointer: CGPoint? = nil) {
        state.heard = text
        note("heard: \(text)")
        pendingIsSpoken = true
        pendingSpokenPointer = pointer
        run(text)
    }

    /// Brings the running app named `name` (or with that bundle id) to the
    /// front. False when no such app runs.
    @discardableResult
    public static func bringForward(_ name: String) -> Bool {
        guard let app = NSWorkspace.shared.runningApplications.first(where: {
            $0.localizedName == name || $0.bundleIdentifier == name
        }) else { return false }
        return app.activate(options: [.activateAllWindows])
    }

    /// The user's answer to confirmation `id`, if it is the one waiting.
    public func answerConfirm(_ approved: Bool, id: String) {
        guard let c = state.confirm, c.id == id else {
            note("confirm answer for \(id) ignored: it is not the one waiting")
            return
        }
        let counted = confirms?.answer(c.id, approved: approved) == true
        note("confirm \(approved ? "allowed" : "denied") in the panel\(counted ? "" : ", not counted"): \(c.summary)")
    }

    /// Stops the running task (as Esc twice or the app's Stop do).
    public func stopTask() {
        replySpeaker?.stop()
        session?.userStop()
        state.pending = nil
        changed()
    }

    /// A new mode: the session ends; the next task starts one in this mode.
    public func setMode(_ mode: AgentMode) {
        guard mode != state.mode else { return }
        shutdown()
        state.mode = mode
        changed()
    }

    /// The app to work in (nil: the whole screen): a new session on the next task.
    public func setTargetApp(_ app: String?) {
        let app = app.flatMap { $0.isEmpty ? nil : $0 }
        guard app != state.targetApp else { return }
        shutdown()
        state.targetApp = app
        changed()
    }

    /// A new model spec: the brain restarts with it on the next task.
    @discardableResult
    public func setModel(_ spec: String) -> Bool {
        let spec = spec.trimmingCharacters(in: .whitespaces)
        guard AgentModels.valid(spec) else {
            state.error = "A model is vendor:model, such as \(AgentModels.defaultSpec) or anthropic:claude-sonnet-5-5."
            changed()
            return false
        }
        if state.busy {
            // A task is still running (the model, or the check that it
            // worked): it finishes on the brain it started with, and the
            // brain restarts with this model once it ends.
            state.modelAfterTask = true
        } else {
            shutdown()
        }
        state.model = spec
        state.hasKey = AgentModels.keyName(for: spec).map { KeychainStore.has(account: $0) } ?? false
        changed()
        return true
    }

    /// A task changed (`task.updated`): kept, a routine it may be kept as
    /// offered, and a model picked while it ran used once it ends.
    public func taskUpdated(_ task: AgentTask, routine: RoutinePlan? = nil) {
        state.update(task)
        if let routine, task.state == "done" {
            state.routineOffer = RoutineOffer(title: task.title, plan: routine)
        }
        if state.modelAfterTask && !state.busy {
            shutdown()
        }
        changed()
    }

    /// Saves the model vendor's API key in the Keychain (never shown again).
    public func saveKey(_ key: String) {
        guard let name = AgentModels.keyName(for: state.model) else {
            state.error = "\(state.model) runs on this Mac and needs no key."
            changed()
            return
        }
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty, KeychainStore.save(key, account: name) else {
            state.error = "The key was not saved in the Keychain."
            changed()
            return
        }
        shutdown()  // the next task starts the brain with the new key
        state.hasKey = true
        changed()
    }

    /// Re-reads `state.hasKey` / `state.hasLiveKey` when a shared Keychain account
    /// (e.g. `GEMINI_API_KEY` or `OPENAI_API_KEY`) is saved from Settings or Companion
    /// Studio, restarting an idle brain if the active model, Live mode, or decider uses it.
    public func refreshKey(forAccount account: String) {
        let matchesModel = AgentModels.keyName(for: state.model) == account
        let matchesLive = preferences.liveKeyName == account
        let matchesDecider = deciderSettings.caresAboutKey(account: account)
        let matchesFastLane = account == PilotFastLaneSettings.firecrawlKeyAccount && fastlaneSettings.enabled && fastlaneSettings.webResearch
        guard matchesModel || matchesLive || matchesDecider || matchesFastLane else { return }
        if matchesModel {
            state.hasKey = KeychainStore.has(account: account)
        }
        if matchesLive {
            state.hasLiveKey = hasLiveKey
        }
        if state.busy || state.live.on || state.live.starting {
            if matchesDecider || matchesFastLane {
                needsBrainRestart = true
            }
        } else if brain != nil || session != nil {
            needsBrainRestart = false
            shutdown()
        }
        changed()
    }

    /// Saves Live's API key in the Keychain (never shown again).
    public func saveLiveKey(_ key: String) {
        guard let name = preferences.liveKeyName else { return }
        let key = key.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty, KeychainStore.save(key, account: name) else {
            state.error = "The key was not saved in the Keychain."
            changed()
            return
        }
        state.hasLiveKey = true
        if AgentModels.keyName(for: state.model) == name {
            state.hasKey = true
        }
        shutdown()
        changed()
    }

    /// Whether Live's key is saved (or Live needs none).
    public var hasLiveKey: Bool {
        preferences.liveKeyName.map { KeychainStore.has(account: $0) } ?? false
    }

    private var mic: MicStreamer?
    private var audioSeq: UInt32 = 0
    private var liveWanted = false

    /// Live mode on: the session starts if it is not running, then Live,
    /// with the microphone streaming to the brain.
    public func startLive() {
        guard preferences.liveSpec != nil else { return }
        replySpeaker?.stop()
        liveWanted = true
        state.live = LiveStatus(on: false, starting: true, error: nil, heard: nil)
        switch state.phase {
        case .ready: beginLive()
        case .starting: break
        case .idle, .failed: start()
        }
        changed()
    }

    private func beginLive() {
        guard liveWanted, let session else { return }
        liveWanted = false
        session.startLive(provider: preferences.liveSpec)
        let m = MicStreamer()
        m.onChunk = { [weak self] chunk in
            DispatchQueue.main.async {
                guard let self, let s = self.session, self.mic != nil else { return }
                self.audioSeq &+= 1
                s.sendAudio(chunk, seq: self.audioSeq)
            }
        }
        do {
            try m.start()
            mic = m
        } catch {
            session.stopLive()
            state.live = LiveStatus(on: false, starting: false,
                                    error: "Pilot could not open the microphone: \(error.localizedDescription)", heard: nil)
        }
        changed()
    }

    /// Live mode off: the microphone closes and the brain ends Live.
    public func stopLive() {
        liveWanted = false
        mic?.stop()
        mic = nil
        session?.stopLive()
        state.live = LiveStatus()
        changed()
    }
    /// New settings: the brain and session start again with them at the
    /// next task (what the brain is started with may change).
    public func setPreferences(_ p: PilotPreferences) {
        guard p != preferences else { return }
        preferences = p
        state.liveSpec = p.liveSpec
        state.liveCompany = p.liveCompany
        state.hasLiveKey = hasLiveKey
        shutdown()
        changed()
    }

    /// Updates Fast Decider & Safety settings (Auto / Gemini Decision 2 / Match planner / OpenAI / Local).
    /// Restarts an idle running brain immediately; if a task or Live session is active, applies next time.
    public func setDeciderSettings(_ settings: PilotDeciderSettings) {
        guard settings != deciderSettings else { return }
        deciderSettings = settings
        restartBrainWhenIdle()
        changed()
    }

    /// Updates Fast-Lane Tools & Web Research settings and restarts an idle brain so new
    /// toggles, allow-listed Shortcuts, or MCP servers take effect immediately.
    public func setFastLaneSettings(_ settings: PilotFastLaneSettings, configPath: String? = nil) {
        let nextPath = configPath ?? fastlaneConfigPath
        guard settings != fastlaneSettings || nextPath != fastlaneConfigPath else { return }
        fastlaneSettings = settings
        fastlaneConfigPath = nextPath
        restartBrainWhenIdle()
        changed()
    }

    /// Updates Per-App Notes toggle and restarts an idle brain so prompt injection reflects it.
    public func setAppNotesSettings(_ settings: PilotAppNotesSettings) {
        guard settings != appNotesSettings else { return }
        appNotesSettings = settings
        restartBrainWhenIdle()
        changed()
    }

    /// Updates Dexter Precision Pointer Lane settings and restarts an idle brain.
    public func setPointerSettings(_ settings: PilotPointerSettings) {
        guard settings != pointerSettings else { return }
        pointerSettings = settings
        restartBrainWhenIdle()
        changed()
    }

    /// Updates the Multi-App Workflows file path and restarts an idle brain so `pilot-brain` reloads it.
    public func setWorkflowConfigPath(_ path: String?, forceReload: Bool = false) {
        guard forceReload || path != workflowConfigPath else { return }
        workflowConfigPath = path
        restartBrainWhenIdle()
        changed()
    }

    /// Updates Telemetry & OTLP export settings and restarts an idle brain.
    public func setTelemetrySettings(_ settings: PilotTelemetrySettings) {
        guard settings != telemetrySettings else { return }
        telemetrySettings = settings
        restartBrainWhenIdle()
        changed()
    }

    private func restartBrainWhenIdle() {
        if state.busy || state.live.on || state.live.starting {
            needsBrainRestart = true
        } else if brain != nil || session != nil {
            needsBrainRestart = false
            shutdown()
        }
    }

    /// Updates Voice Output settings (Auto / Vitruvian Speaker / Mac system voice).
    /// Restarts an idle running session when toggling between external Vitruvian Speaker
    /// and upstream macOS speech so they never speak over one another.
    public func setVoiceSettings(_ settings: PilotVoiceSettings, speakerExecutablePath: String? = nil) {
        let nextPath = speakerExecutablePath ?? self.speakerExecutablePath
        let wasExternal = usesExternalSpeaker
        voiceSettings = settings
        self.speakerExecutablePath = nextPath
        let resolved = voiceSettings.resolve(speakerExecutablePath: nextPath)
        replySpeaker?.setExecutablePath(resolved.speakerExecutablePath)
        let isExternal = usesExternalSpeaker
        if wasExternal != isExternal {
            if state.busy || state.live.on || state.live.starting {
                needsBrainRestart = true
            } else if brain != nil || session != nil {
                needsBrainRestart = false
                shutdown()
            }
        }
        changed()
    }

    /// Speaks a short sample phrase through the currently resolved voice backend.
    public func speakSample(_ text: String = "Vitruvian Pilot voice is ready.") {
        guard !selfTest else { return }
        let resolved = voiceSettings.resolve(speakerExecutablePath: speakerExecutablePath)
        let speaker = ensureReplySpeaker(executablePath: resolved.speakerExecutablePath)
        speaker.setExecutablePath(resolved.speakerExecutablePath)
        speaker.speak(text)
    }

    private func ensureReplySpeaker(executablePath: String?) -> PilotReplySpeaker {
        if let existing = replySpeaker {
            existing.setExecutablePath(executablePath)
            return existing
        }
        let created = PilotReplySpeaker(executablePath: executablePath)
        created.onNote = { [weak self] line in
            DispatchQueue.main.async { self?.note(line) }
        }
        replySpeaker = created
        return created
    }

    private func speakReplyIfExternal(_ text: String) {
        guard !state.live.on, usesExternalSpeaker else { return }
        let resolved = voiceSettings.resolve(speakerExecutablePath: speakerExecutablePath)
        let speaker = ensureReplySpeaker(executablePath: resolved.speakerExecutablePath)
        speaker.speak(text)
    }

    /// Updates the active companion identity (`FREEFALL_COMPANION_NAME` / `FREEFALL_COMPANION_TONE`).
    /// Restarts an idle running brain immediately; if a task is active, applies on the next task.
    /// When `celebrateIfVisible` is true and the overlay is visible and idle, keeps the overlay up
    /// briefly (~1.5 s) so the `.done` celebration burst renders even when restarting an idle brain.
    public func setCompanion(_ profile: CompanionProfile, celebrateIfVisible: Bool = false) {
        let clean = profile.sanitized()
        let brainEnvChanged = clean.brainEnv != companion.brainEnv
        companion = clean
        state.companionName = clean.effectiveBrandName

        let liveOverlay = (celebrateIfVisible && !selfTest) ? overlay : nil
        let shouldCelebrate = liveOverlay.map { $0.model.visible && $0.model.state == .idle } ?? false
        if shouldCelebrate {
            liveOverlay?.model.set(state: .done, text: "Ready")
        }

        if brainEnvChanged {
            if state.busy || state.live.on || state.live.starting {
                needsBrainRestart = true
            } else if brain != nil || session != nil {
                needsBrainRestart = false
                if shouldCelebrate, let celebrated = liveOverlay {
                    // Detach the overlay before shutdown so the 1.5 s happy reaction renders
                    // while the idle session and brain tear down immediately.
                    overlay = nil
                    shutdown()
                    holdCelebratingOverlay(celebrated)
                } else {
                    shutdown()
                }
            }
        }
        changed()
    }

    private func holdCelebratingOverlay(_ overlay: OverlayController) {
        cancelCelebratingOverlay()
        celebratingOverlay = overlay
        let token = celebrateToken
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { [weak self] in
            guard let self, self.celebrateToken == token else { return }
            self.celebratingOverlay?.hide()
            self.celebratingOverlay = nil
        }
    }

    private func cancelCelebratingOverlay() {
        celebrateToken &+= 1
        celebratingOverlay?.hide()
        celebratingOverlay = nil
    }

    /// Called with the routines whenever they change (to keep them).
    public var routinesChanged: ([NamedRoutine]) -> Void = { _ in }

    /// The routines kept from before (at start).
    public func setRoutines(_ list: [NamedRoutine]) {
        state.routines = Array(list.prefix(PilotRoutines.max))
        session?.setRoutines(state.routines)
        changed()
    }

    /// Keeps the offered routine as `typed` (its title when empty).
    public func saveRoutine(named typed: String) {
        guard let offer = state.routineOffer,
              let name = PilotRoutines.name(typed.isEmpty ? offer.title : typed) else { return }
        state.routineOffer = nil
        setRoutines(PilotRoutines.saving(NamedRoutine(name: name, plan: offer.plan), in: state.routines))
        routinesChanged(state.routines)
    }

    public func dismissRoutineOffer() {
        state.routineOffer = nil
        changed()
    }

    public func deleteRoutine(at index: Int) {
        guard state.routines.indices.contains(index) else { return }
        var list = state.routines
        list.remove(at: index)
        setRoutines(list)
        routinesChanged(state.routines)
    }

    /// Runs a kept routine, as "run <name>" (the brain replays it).
    public func runRoutine(at index: Int) {
        guard state.routines.indices.contains(index) else { return }
        run("run \(state.routines[index].name)")
    }

    /// Ends the session and the brain.
    public func shutdown() {
        state.modelAfterTask = false
        cancelCelebratingOverlay()
        replySpeaker?.stop()
        mic?.stop()
        mic = nil
        state.live = LiveStatus()
        session?.close()
        session = nil
        confirms = nil
        approvals = nil
        overlay?.hide()
        overlay = nil
        brainInput = nil  // closing our end of its stdin ends the brain
        brain?.terminate()
        brain = nil
        state.phase = .idle
        state.label = ""
    }

    private func start() {
        cancelCelebratingOverlay()
        state.phase = .starting
        needsBrainRestart = false
        let token = BrainLaunch.newOwnerToken()
        let env = Self.brainEnvironment(model: state.model, base: ProcessInfo.processInfo.environment, token: token,
                                        key: { KeychainStore.read(account: $0) }, preferences: preferences,
                                        companion: companion, deciderSettings: deciderSettings,
                                        fastlaneSettings: fastlaneSettings, fastlaneConfigPath: fastlaneConfigPath,
                                        appNotesSettings: appNotesSettings, pointerSettings: pointerSettings,
                                        workflowConfigPath: workflowConfigPath, telemetrySettings: telemetrySettings,
                                        metricsLogPath: selfTest ? nil : metricsURL.path)
        let resolvedDecider = deciderSettings.resolve(for: state.model, hasKey: { KeychainStore.has(account: $0) }).spec
        let p = Process()
        p.executableURL = URL(fileURLWithPath: brainPath)
        // No provider: the brain plans with the scripted Demo model.
        p.arguments = ["--port", "0"] + (selfTest ? [] : ["--provider", AgentModels.brainSpec(for: state.model)])
            + (selfTest ? [] : resolvedDecider.map { ["--decider", $0] } ?? [])
        p.environment = env
        let input = Pipe()
        let output = Pipe()
        p.standardInput = input
        p.standardOutput = output
        p.standardError = output
        do {
            try p.run()
        } catch {
            fail("Pilot could not start its brain: \(error.localizedDescription)")
            return
        }
        brain = p
        brainInput = input
        let log = logURL
        let mode = state.mode
        let target = state.targetApp
        // The first line says where it listens; the rest goes to the log.
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            FileManager.default.createFile(atPath: log.path, contents: nil, attributes: [.posixPermissions: 0o600])
            let sink = try? FileHandle(forWritingTo: log)
            let handle = output.fileHandleForReading
            var buffer = Data()
            var address: URL?
            let deadline = Date().addingTimeInterval(15)
            while address == nil, Date() < deadline {
                let chunk = handle.availableData
                if chunk.isEmpty { break }  // the brain ended
                sink?.write(chunk)
                buffer.append(chunk)
                for line in String(decoding: buffer, as: UTF8.self).split(separator: "\n") {
                    if let url = BrainAddress.parse(String(line)) { address = url }
                }
            }
            DispatchQueue.main.async {
                guard let self, self.brain === p else { return }
                guard let address else {
                    self.fail("Pilot's brain did not start. See ~/Library/Logs/Vitruvian Pilot/brain.log.")
                    return
                }
                self.connect(address, token: token, mode: mode, targetApp: target)
            }
            // Keep draining what it prints, so it never blocks on a full pipe.
            while true {
                let chunk = handle.availableData
                if chunk.isEmpty { break }
                sink?.write(chunk)
            }
            try? sink?.close()
        }
    }

    /// The session Freefall's client runs for a task in `mode`.
    public static func sessionConfig(_ url: URL, token: String, mode: AgentMode, selfTest: Bool,
                                     targetApp: String? = nil,
                                     preferences: PilotPreferences = PilotPreferences(),
                                     usesExternalSpeaker: Bool = false) -> SessionConfig {
        var config = SessionConfig()
        if !selfTest {
            preferences.apply(to: &config)
            if usesExternalSpeaker {
                // Vitruvian Speaker speaks non-Live replies out-of-process; disable
                // upstream's AVSpeechSynthesizer so the two voices never overlap.
                config.speech = SpeechSettings(enabled: false)
            }
        }
        config.brainURL = url
        // With an app picked, only its windows are captured (also behind
        // other windows, so Background sees what it typed) and clicks stay
        // in it: Freefall's target app and Private capture.
        if let targetApp, !selfTest {
            config.targetApp = targetApp
            config.captureMode = CaptureMode.resolve(nil, targetApp: targetApp) ?? .screen
        }
        config.mode = selfTest ? .dryRun : (InputMode(rawValue: mode.rawValue) ?? .dryRun)
        config.driveConsent = mode == .drive && !selfTest
        config.ownerToken = token
        // Dry run sends nothing to your apps, so your own typing and pointer
        // are never a takeover: you start a task from the panel and keep
        // working. Freefall stops a dry run on input because its tasks start
        // hands-off (a shortcut and your voice); Background never stops on
        // it, and Drive always does. Stop still ends a dry run.
        if config.mode == .dryRun { config.interruptOnUserInput = false }
        if selfTest {
            config.captureEnabled = false
            config.blankFrames = true
            config.inputTap = false
        }
        return config
    }

    private func connect(_ url: URL, token: String, mode: AgentMode, targetApp: String?) {
        let config = Self.sessionConfig(url, token: token, mode: mode, selfTest: selfTest, targetApp: targetApp,
                                        preferences: preferences, usesExternalSpeaker: usesExternalSpeaker)
        preferences.applyProcessEnv()
        try? sessionLog?.close()
        FileManager.default.createFile(atPath: sessionLogURL.path, contents: nil,
                                       attributes: [.posixPermissions: 0o600])
        sessionLog = try? FileHandle(forWritingTo: sessionLogURL)
        note("session \(config.mode.rawValue) app \(config.targetApp ?? "(whole screen)") model \(state.model)\(selfTest ? " (self-test)" : "")")
        // Freefall's companion: it previews each step on screen (a dry run
        // shows where it would click and what it would type), draws notes and
        // answers, and asks for confirmations with its pill, as Freefall does.
        // It names itself through patch 001 (Brand.name: "Vitruvian Pilot",
        // set by bin/tool). Confirmations also reach the panel's Allow and Deny.
        let overlay: OverlayController? = selfTest ? nil : OverlayController()
        overlay?.show()
        confirms = overlay.map { o in
            ConfirmBridge(model: o.model) { [weak self] c in
                guard let self else { return }
                self.state.confirm = c
                self.state.allowIgnored = nil
                self.approvals?.listen(c != nil && self.preferences.onlyPeopleAllow)
                self.note(c.map { "confirm asked: \($0.summary)" } ?? "confirm answered or gone")
                self.changed()
            }
        }
        approvals = overlay.map { _ in ApprovalOrigin() }
        overlay?.model.approvalCheck = { [weak self] source in
            guard let self, self.preferences.onlyPeopleAllow, let why = self.approvals?.refusal(viaAccessibility: source == .accessibility) else { return nil }
            // Nothing else would show why the button did nothing.
            self.state.allowIgnored = "Allow was ignored: \(why)."
            self.changed()
            return why
        }
        let s = ClientSession(config: config, overlay: overlay)
        s.offersAllow = ApprovalOrigin.offersAllow
        s.events.connected = { [weak self] _ in
            guard let self else { return }
            self.state.phase = .ready
            self.session?.setRoutines(self.state.routines)
            self.beginLive()
            if !self.preferences.memory.isEmpty { self.session?.setMemory(self.preferences.memory) }
            if let task = self.state.pending {
                self.state.pending = nil
                if self.pendingIsSpoken {
                    let p = self.pendingSpokenPointer
                    self.pendingIsSpoken = false
                    self.pendingSpokenPointer = nil
                    self.session?.sendSpokenText(task, pointer: p)
                } else {
                    self.session?.sendText(task)
                }
            }
            self.changed()
        }
        s.events.disconnected = { [weak self] why in
            guard let self, self.session === s else { return }
            self.fail(why.isEmpty ? "Pilot lost its brain." : why)
        }
        s.events.log = { [weak self] line in self?.note("client: \(line)") }
        s.events.label = { [weak self] l in
            self?.note("label \(l.label)\(l.detail.map { " (\($0))" } ?? "")")
            self?.state.label = l.label
            self?.changed()
        }
        s.events.task = { [weak self] t in
            self?.note("task \(t.task_id) \(t.state): \(t.title)\(t.notes?.last.map { " | \($0)" } ?? "")")
            self?.taskUpdated(AgentTask(id: t.task_id, title: t.title, state: t.state, note: t.notes?.last),
                              routine: t.routine)
        }
        s.events.clock = { [weak self] report in
            guard let self else { return }
            self.state.clocks = PilotTimings.keep(report, in: self.state.clocks)
            PilotTimings.append(report, to: self.clocksURL)
            self.changed()
        }
        s.events.commandDone = { [weak self] cmd, out in
            self?.note("step \(cmd.cmd_id) via \(out.via) ok=\(out.ok): \(cmd.line)\(out.error.map { " | \($0)" } ?? "")")
            self?.state.record(line: cmd.line, via: out.via, ok: out.ok, error: out.error)
            self?.changed()
        }
        s.events.say = { [weak self] text in
            self?.note("say: \(text)")
            self?.state.said = text
            self?.speakReplyIfExternal(text)
            self?.changed()
        }
        // Guide's written answer is drawn as a card on screen; the panel
        // shows it too, as it shows what Pilot says.
        s.events.guide = { [weak self] mark in
            guard mark.kind == "answer", let text = mark.label, !text.isEmpty else { return }
            self?.note("answer: \(text.count) characters")
            self?.state.said = text
            self?.speakReplyIfExternal(text)
            self?.changed()
        }
        s.events.liveState = { [weak self] l in
            guard let self else { return }
            self.note("live \(l.on ? "on" : "off")\(l.provider.map { " \($0)" } ?? "")\(l.error.map { ": \($0)" } ?? "")")
            if !l.on {
                self.mic?.stop()
                self.mic = nil
            }
            self.state.live = LiveStatus(on: l.on, starting: false, error: l.error, heard: self.state.live.heard)
            self.changed()
        }
        s.events.liveTranscript = { [weak self] t in
            guard let self, t.final != false else { return }
            if t.role == "user" { self.state.live.heard = t.text } else { self.state.said = t.text }
            self.changed()
        }
        s.events.error = { [weak self] e in
            self?.note("error \(e.code): \(e.message)")
            self?.state.error = e.message
            self?.changed()
        }
        session = s
        self.overlay = overlay
        s.start()
    }

    private func fail(_ why: String) {
        let pending = state.pending
        shutdown()
        state.phase = .failed(why)
        state.error = why
        state.pending = nil
        if let pending { state.update(AgentTask(id: "unsent-\(pending.hashValue)", title: pending, state: "stopped", note: why)) }
        changed()
    }
}
