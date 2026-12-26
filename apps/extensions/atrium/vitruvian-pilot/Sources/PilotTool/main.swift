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

// Vitruvian Pilot executable (`bin/tool`): the Atrium Protocol 2 extension.
//
// The toolkit reads and answers Atrium on a thread of its own, so the main
// thread is free to run AppKit: upstream's overlay is an NSPanel and needs
// the main run loop. With VITRUVIAN_PILOT_DRY_RUN=1 nothing touches the
// screen and the toolkit runs on the main thread, without AppKit.

import AppKit
import CoreGraphics
import Foundation
import FreefallClient
import FreefallCore
import PilotToolCore
import VitruvianToolKit
import VitruvianToolProtocol

// Freefall's client names itself in what a person sees or hears through
// Brand.name (patch 001): Pilot's own name, set before anything reads it.
setenv("FREEFALL_BRAND_NAME", "Vitruvian Pilot", 1)
// Point-and-speak push-to-talk (patch 009): carry cursor snapshot with spoken text.
setenv("FREEFALL_SPOKEN_POINTER", "1", 1)
// What the person allowed is checked against the screen again (patch 010).
setenv("FREEFALL_RECHECK_AFTER_CONFIRM", "1", 1)
// Patch 011: Freefall 0.4 writes its answers only; Pilot can still speak them (Settings, Live).
setenv("FREEFALL_VOICE_OUTPUT", "1", 1)
// Screenshots keep enough detail on a wide screen (patch 002).
PilotCapture.apply()
// Drive clicks land even when another app is in front (patch 003).
PilotClicks.apply()
// Set Pilot's Keychain service once while single-threaded, before any worker threads start.
KeychainStore.service = AgentRunner.keychainService

// `bin/tool --transcribe-worker`: push-to-talk's transcription runs in a
// process of its own, as in Vitruvian Scribe, so a native fault never ends
// the tool.
if CommandLine.arguments.dropFirst().first == "--transcribe-worker" {
    exit(runTranscribeWorker())
}

let dryRun = isDryRun()
let tool = Tool(version: ToolVersion.current)
let pilot = PilotTool(runner: dryRun ? DryRunChecks() : LiveChecks())

/// The agent's state as the toolkit's thread last saw it.
var agentState = AgentState()
/// True once `tool.onStart` has loaded persisted settings/companion on the toolkit thread.
var didStart = false

/// Companion Studio state (toolkit thread only).
var companionState = CompanionStudioState()

/// Fast Decider & Safety panel state (toolkit thread only).
var deciderState = PilotDeciderPanelState()

/// Voice Output panel state (toolkit thread only).
var voiceState = PilotVoicePanelState(dryRun: dryRun)

/// Fast-Lane Tools & Web Research panel state (toolkit thread only).
var fastlaneState = PilotFastLanePanelState()

/// Per-App Notes panel state (toolkit thread only).
var appNotesState = PilotAppNotesPanelState()

/// Precision Pointer Lane (Dexter) panel state (toolkit thread only).
var pointerState = PilotPointerPanelState()

/// Multi-App Parameterized Workflows panel state (toolkit thread only).
var workflowState = PilotWorkflowPanelState()

/// Usage, Cost & Telemetry panel state (toolkit thread only).
var telemetryState = PilotTelemetryPanelState()

/// Companion profile & settings persistence under `<ToolData>/companion/`.
var companionStore = CompanionStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var companionSettingsStore = CompanionSettingsStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var deciderSettingsStore = PilotDeciderSettingsStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var voiceSettingsStore = PilotVoiceSettingsStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var fastlaneSettingsStore = PilotFastLaneSettingsStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var appNotesStore = PilotAppNotesStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var pointerSettingsStore = PilotPointerSettingsStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var workflowStore = PilotWorkflowStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
var telemetrySettingsStore = PilotTelemetrySettingsStore(
    toolDataDirectory: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
)
let defaultMetricsURL: URL = FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
    .appendingPathComponent("Logs/Vitruvian Pilot/metrics.jsonl")

/// Monotonic token cancelling stale in-flight draft previews on Cancel / Try again / Reset.
var companionDraftGenID: UInt64 = 0
var lastCompanionPrompt = ""
var lastCompanionEngine: CompanionImageEngine = .living
var lastCompanionVariation = 0

/// The agent (main thread only). None in dry-run: nothing starts a brain.
var agent: AgentRunner?

/// `bin/pilot-brain`, beside this program.
let brainPath = URL(fileURLWithPath: CommandLine.arguments[0]).resolvingSymlinksInPath()
    .deletingLastPathComponent().appendingPathComponent("pilot-brain").path

/// Push-to-talk (main thread only). None in dry-run.
var voice: PilotVoice?

/// Talk: listen, or send what was heard. Main thread.
func talk() {
    DispatchQueue.main.async { voice?.toggle() }
}

/// Runs `body` with the agent on the main thread.
func withAgent(_ body: @escaping (AgentRunner) -> Void) {
    DispatchQueue.main.async {
        if let agent { body(agent) }
    }
}

/// Checks whether the Keychain under `dev.vitruvian.pilot` holds the active image engine's key.
func hasCompanionEngineKey(_ engine: CompanionImageEngine) -> Bool {
    guard !dryRun, let keyName = engine.keyName else { return false }
    return KeychainStore.has(account: keyName)
}

/// Syncs `deciderState`'s active planner model and shared Keychain key flags.
func refreshDeciderPanelState() {
    deciderState.activeModel = agentState.model
    deciderState.hasGeminiKey = !dryRun && KeychainStore.has(account: "GEMINI_API_KEY")
    deciderState.hasOpenAIKey = !dryRun && KeychainStore.has(account: "OPENAI_API_KEY")
}

/// Syncs `voiceState`'s detected Vitruvian Speaker executable path and `speakReplies` toggle.
func refreshVoicePanelState(_ app: App) {
    voiceState.dryRun = dryRun
    voiceState.speakRepliesEnabled = loadPreferences(app).speakReplies
    voiceState.speakerExecutablePath = dryRun
        ? nil
        : VitruvianSpeakerBridge.discoverExecutable(ownExecutablePath: CommandLine.arguments.first)
}

/// Handles events targeting Voice Output controls (`voice.*`).
func handleVoiceEvent(_ app: App, _ event: PanelEvent) -> CompanionEventOutcome {
    guard VoiceBlocks.owns(event.block), let block = event.block else {
        return .notHandled
    }
    voiceState.statusMessage = nil
    switch block {
    case VoiceBlocks.output:
        guard let raw = event.text, let output = PilotVoiceOutput(rawValue: raw) else { return .keep }
        voiceState.settings.output = output
        _ = try? voiceSettingsStore.save(voiceState.settings)
        refreshVoicePanelState(app)
        let updated = voiceState.settings
        let speakerPath = voiceState.speakerExecutablePath
        withAgent { $0.setVoiceSettings(updated, speakerExecutablePath: speakerPath) }
        voiceState.statusMessage = "Voice output set to \(output.title)."
        return .render
    case VoiceBlocks.test:
        guard !dryRun else {
            voiceState.statusMessage = "Voice test is disabled in dry-run mode."
            return .render
        }
        refreshVoicePanelState(app)
        let updated = voiceState.settings
        let speakerPath = voiceState.speakerExecutablePath
        withAgent {
            $0.setVoiceSettings(updated, speakerExecutablePath: speakerPath)
            $0.speakSample("Vitruvian Pilot voice is ready.")
        }
        voiceState.statusMessage = "Playing sample via \(voiceState.resolution.summary)."
        return .render
    default:
        return .keep
    }
}

/// Syncs `fastlaneState` from `<ToolData>/fastlane/settings.json` and Keychain.
func refreshFastLanePanelState() {
    fastlaneState.settings = fastlaneSettingsStore.load()
    fastlaneState.configPath = fastlaneSettingsStore.fileURL.path
    fastlaneState.hasFirecrawlKey = !dryRun && KeychainStore.has(account: PilotFastLaneSettings.firecrawlKeyAccount)
}

/// Saves a mutated copy of fast-lane settings while preserving any hand-edited
/// `mcpServers` entries on disk. On failure, reports the error and leaves runtime
/// state untouched so UI, agent, and disk never drift.
func updateFastLaneSettings(
    successMessage: String,
    mutate: (inout PilotFastLaneSettings) -> Void
) -> CompanionEventOutcome {
    var next = fastlaneState.settings
    if let disk = try? fastlaneSettingsStore.loadStrict() {
        next.mcpServers = disk.mcpServers
    }
    mutate(&next)
    do {
        let savedURL = try fastlaneSettingsStore.save(next)
        fastlaneState.settings = next
        fastlaneState.configPath = savedURL.path
        withAgent { $0.setFastLaneSettings(next, configPath: savedURL.path) }
        fastlaneState.statusMessage = successMessage
    } catch {
        fastlaneState.statusMessage = "Could not save Fast-Lane settings: \(error.localizedDescription)"
    }
    return .render
}

/// Handles events targeting Fast-Lane Tools & Web Research controls (`fastlane.*`).
func handleFastLaneEvent(_ event: PanelEvent) -> CompanionEventOutcome {
    guard FastLaneBlocks.owns(event.block), let block = event.block else {
        return .notHandled
    }
    fastlaneState.statusMessage = nil
    switch block {
    case FastLaneBlocks.enabled:
        guard let isOn = event.isOn else { return .keep }
        return updateFastLaneSettings(
            successMessage: isOn ? "Fast-Lane tools enabled." : "Fast-Lane tools turned off."
        ) { $0.enabled = isOn }
    case FastLaneBlocks.webResearch:
        guard let isOn = event.isOn else { return .keep }
        return updateFastLaneSettings(
            successMessage: isOn ? "Headless web research is on." : "Headless web research is off."
        ) { $0.webResearch = isOn }
    case FastLaneBlocks.shortcutsEnabled:
        guard let isOn = event.isOn else { return .keep }
        return updateFastLaneSettings(
            successMessage: isOn
                ? "Allow-listed macOS Shortcuts enabled (confirmations apply in Background/Drive)."
                : "macOS Shortcuts fast-lane turned off."
        ) { $0.shortcutsEnabled = isOn }
    case FastLaneBlocks.allowedShortcuts:
        guard event.kind == .submit || event.kind == .change, let raw = event.text else { return .keep }
        let parsed = PilotFastLaneSettings.parseShortcutsCSV(raw)
        return updateFastLaneSettings(
            successMessage: "Saved \(parsed.count) allow-listed Shortcut(s)."
        ) { $0.allowedShortcuts = parsed }
    case FastLaneBlocks.mcpEnabled:
        guard let isOn = event.isOn else { return .keep }
        return updateFastLaneSettings(
            successMessage: isOn ? "Allow-listed local MCP servers enabled." : "Local MCP servers turned off."
        ) { $0.mcpEnabled = isOn }
    case FastLaneBlocks.firecrawlKey:
        guard event.kind == .submit, let rawKey = event.text else { return .keep }
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .keep }
        if !dryRun {
            guard KeychainStore.save(trimmed, account: PilotFastLaneSettings.firecrawlKeyAccount) else {
                fastlaneState.statusMessage = "The Firecrawl API key was not saved in the Keychain."
                return .render
            }
        }
        fastlaneState.hasFirecrawlKey = true
        fastlaneState.statusMessage = "Firecrawl API key saved in your Keychain."
        withAgent { $0.refreshKey(forAccount: PilotFastLaneSettings.firecrawlKeyAccount) }
        return .render
    default:
        return .keep
    }
}

/// Refreshes per-app notes from `pilot-brain notes --json list` (skipped in dry-run).
func refreshAppNotesPanelState() {
    appNotesState.settings = appNotesStore.loadSettings()
    guard !dryRun else { return }
    let runner = PilotAppNotesStore.defaultRunner(brainPath: brainPath)
    if case .success(let entries) = PilotAppNotesStore.list(runner: runner) {
        appNotesState.entries = entries
    }
}

/// Handles events targeting Per-App Notes controls (`appnotes.*`).
func handleAppNotesEvent(_ event: PanelEvent) -> CompanionEventOutcome {
    guard AppNotesBlocks.owns(event.block), let block = event.block else {
        return .notHandled
    }
    appNotesState.statusMessage = nil
    switch block {
    case AppNotesBlocks.enabled:
        guard let isOn = event.isOn else { return .keep }
        appNotesState.settings.enabled = isOn
        _ = try? appNotesStore.saveSettings(appNotesState.settings)
        let updated = appNotesState.settings
        withAgent { $0.setAppNotesSettings(updated) }
        appNotesState.statusMessage = isOn ? "Per-app notes enabled." : "Per-app notes turned off."
        return .render
    case AppNotesBlocks.app:
        guard event.kind == .submit || event.kind == .change, let raw = event.text else { return .keep }
        appNotesState.draftApp = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return .render
    case AppNotesBlocks.note:
        guard event.kind == .submit, let raw = event.text else { return .keep }
        let noteText = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let appName = appNotesState.draftApp.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !appName.isEmpty else {
            appNotesState.statusMessage = "Enter an app name first (for example, Mail or Slack)."
            return .render
        }
        guard !noteText.isEmpty else { return .keep }
        if dryRun {
            if let idx = appNotesState.entries.firstIndex(where: { $0.app.caseInsensitiveCompare(appName) == .orderedSame }) {
                appNotesState.entries[idx].notes.append(noteText)
            } else {
                appNotesState.entries.append(PilotAppNotesEntry(app: appName, notes: [noteText]))
            }
            appNotesState.statusMessage = "Saved note for \(appName)."
            return .render
        }
        let runner = PilotAppNotesStore.defaultRunner(brainPath: brainPath)
        switch PilotAppNotesStore.add(app: appName, text: noteText, runner: runner) {
        case .success(let resp):
            appNotesState.entries = resp.entries
            appNotesState.statusMessage = resp.hint ?? "Saved note for \(appName)."
        case .failure(let err):
            appNotesState.statusMessage = err.message
        }
        return .render
    case AppNotesBlocks.clearAll:
        if dryRun {
            appNotesState.entries = []
            appNotesState.statusMessage = "Cleared all per-app notes."
            return .render
        }
        let runner = PilotAppNotesStore.defaultRunner(brainPath: brainPath)
        switch PilotAppNotesStore.clear(runner: runner) {
        case .success(let resp):
            appNotesState.entries = resp.entries
            appNotesState.statusMessage = "Cleared all per-app notes."
        case .failure(let err):
            appNotesState.statusMessage = err.message
        }
        return .render
    default:
        if let idx = AppNotesBlocks.removeIndex(block) {
            let rows = appNotesState.flatRows
            guard rows.indices.contains(idx) else { return .keep }
            let target = rows[idx]
            if dryRun {
                if let eIdx = appNotesState.entries.firstIndex(where: { $0.app == target.app }) {
                    let removeAt = target.lineIndex - 1
                    if appNotesState.entries[eIdx].notes.indices.contains(removeAt) {
                        appNotesState.entries[eIdx].notes.remove(at: removeAt)
                        if appNotesState.entries[eIdx].notes.isEmpty {
                            appNotesState.entries.remove(at: eIdx)
                        }
                    }
                }
                appNotesState.statusMessage = "Removed note from \(target.app)."
                return .render
            }
            let runner = PilotAppNotesStore.defaultRunner(brainPath: brainPath)
            switch PilotAppNotesStore.remove(app: target.app, index: target.lineIndex, runner: runner) {
            case .success(let resp):
                appNotesState.entries = resp.entries
                appNotesState.statusMessage = "Removed note from \(target.app)."
            case .failure(let err):
                appNotesState.statusMessage = err.message
            }
            return .render
        }
        return .keep
    }
}

/// Refreshes Dexter Pointer Lane panel state from disk and Keychain.
func refreshPointerPanelState() {
    pointerState.settings = pointerSettingsStore.load()
    pointerState.hasKey = !dryRun && KeychainStore.has(account: PilotPointerSettings.dexterKeyAccount)
}

/// Handles events targeting Precision Pointer Lane controls (`pointer.*`).
func handlePointerEvent(_ event: PanelEvent) -> CompanionEventOutcome {
    guard PointerBlocks.owns(event.block), let block = event.block else {
        return .notHandled
    }
    pointerState.statusMessage = nil
    switch block {
    case PointerBlocks.enabled:
        guard let isOn = event.isOn else { return .keep }
        pointerState.settings.enabled = isOn
        _ = try? pointerSettingsStore.save(pointerState.settings)
        let updated = pointerState.settings
        withAgent { $0.setPointerSettings(updated) }
        pointerState.statusMessage = isOn ? "Dexter pointer lane enabled." : "Dexter pointer lane turned off."
        return .render
    case PointerBlocks.dexterURL:
        guard event.kind == .submit || event.kind == .change, let raw = event.text else { return .keep }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        pointerState.settings.dexterURL = trimmed
        _ = try? pointerSettingsStore.save(pointerState.settings)
        let updated = pointerState.settings
        withAgent { $0.setPointerSettings(updated) }
        if let err = updated.validationError {
            pointerState.statusMessage = err.localizedDescription
        } else {
            pointerState.statusMessage = "Saved Dexter server URL."
        }
        return .render
    case PointerBlocks.allowCleartext:
        guard let isOn = event.isOn else { return .keep }
        pointerState.settings.allowCleartext = isOn
        _ = try? pointerSettingsStore.save(pointerState.settings)
        let updated = pointerState.settings
        withAgent { $0.setPointerSettings(updated) }
        pointerState.statusMessage = isOn ? "Cleartext LAN ws:// allowed." : "Restricted remote Dexter connections to wss://."
        return .render
    case PointerBlocks.dexterKey:
        guard event.kind == .submit, let rawKey = event.text else { return .keep }
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .keep }
        if !dryRun {
            guard KeychainStore.save(trimmed, account: PilotPointerSettings.dexterKeyAccount) else {
                pointerState.statusMessage = "The Dexter API key was not saved in the Keychain."
                return .render
            }
        }
        pointerState.hasKey = true
        pointerState.statusMessage = "Dexter API key saved in your Keychain."
        let updated = pointerState.settings
        withAgent { $0.setPointerSettings(updated) }
        return .render
    default:
        return .keep
    }
}

/// Refreshes Multi-App Workflows from `<ToolData>/routines/workflows.json`.
func refreshWorkflowPanelState() {
    workflowState.workflows = workflowStore.load()
}

/// Handles events targeting Multi-App Workflows (`workflow.*`) from Island or Settings.
func handleWorkflowEvent(_ event: PanelEvent) -> CompanionEventOutcome {
    guard WorkflowBlocks.owns(event.block), let block = event.block else {
        return .notHandled
    }
    workflowState.statusMessage = nil
    switch block {
    case WorkflowBlocks.draftName:
        guard event.kind == .submit || event.kind == .change, let raw = event.text else { return .keep }
        workflowState.draftName = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return .render
    case WorkflowBlocks.draftSteps:
        guard event.kind == .submit || event.kind == .change, let raw = event.text else { return .keep }
        workflowState.draftSteps = raw
        if event.kind == .submit {
            return saveDraftWorkflow()
        }
        return .render
    case WorkflowBlocks.save:
        return saveDraftWorkflow()
    default:
        if let i = WorkflowBlocks.index(for: block, prefix: "workflow.arg.") {
            guard workflowState.workflows.indices.contains(i), let raw = event.text else { return .keep }
            let wf = workflowState.workflows[i]
            workflowState.argValues[wf.name] = raw
            if event.kind == .submit {
                let cmd = wf.invocation(arguments: raw)
                if !dryRun { withAgent { $0.run(cmd) } }
            }
            return .render
        }
        if let i = WorkflowBlocks.index(for: block, prefix: "workflow.run.") {
            guard workflowState.workflows.indices.contains(i) else { return .keep }
            let wf = workflowState.workflows[i]
            let cmd = wf.invocation(arguments: workflowState.argValues[wf.name] ?? "")
            if !dryRun { withAgent { $0.run(cmd) } }
            return .render
        }
        if let i = WorkflowBlocks.index(for: block, prefix: "workflow.delete.") {
            guard workflowState.workflows.indices.contains(i) else { return .keep }
            let removed = workflowState.workflows.remove(at: i)
            if let saved = try? workflowStore.save(workflowState.workflows) {
                withAgent { $0.setWorkflowConfigPath(saved.path, forceReload: true) }
            }
            workflowState.statusMessage = "Deleted workflow \"\(removed.name)\"."
            return .render
        }
        if let i = WorkflowBlocks.index(for: block, prefix: "workflow.promote.") {
            guard agentState.routines.indices.contains(i) else { return .keep }
            let r = agentState.routines[i]
            let wf = PilotWorkflow(
                name: r.name,
                description: "Promoted from \(r.plan.target) routine",
                steps: [
                    .openApp(app: r.plan.target),
                    .plan(prompt: r.plan.request, app: r.plan.target),
                ]
            )
            workflowState.workflows.removeAll { $0.name.caseInsensitiveCompare(wf.name) == .orderedSame }
            workflowState.workflows.append(wf)
            if let saved = try? workflowStore.save(workflowState.workflows) {
                withAgent { $0.setWorkflowConfigPath(saved.path, forceReload: true) }
            }
            workflowState.statusMessage = "Promoted \"\(r.name)\" to a multi-app workflow."
            return .render
        }
        return .keep
    }
}

func saveDraftWorkflow() -> CompanionEventOutcome {
    let name = workflowState.draftName.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !name.isEmpty else {
        workflowState.statusMessage = "Enter a workflow name first."
        return .render
    }
    let normalized = workflowState.draftSteps.replacingOccurrences(of: " | ", with: "\n")
    let steps = PilotWorkflow.parseStepLines(normalized)
    guard !steps.isEmpty else {
        workflowState.statusMessage = "Enter at least one step (for example: Mail: Find receipt from {{vendor}})."
        return .render
    }
    let wf = PilotWorkflow(name: name, steps: steps)
    workflowState.workflows.removeAll { $0.name.caseInsensitiveCompare(name) == .orderedSame }
    workflowState.workflows.append(wf)
    do {
        let saved = try workflowStore.save(workflowState.workflows)
        workflowState.draftName = ""
        workflowState.draftSteps = ""
        workflowState.statusMessage = "Saved workflow \"\(wf.name)\" (\(wf.steps.count) steps)."
        withAgent { $0.setWorkflowConfigPath(saved.path, forceReload: true) }
    } catch {
        workflowState.statusMessage = "Could not save workflow: \(error.localizedDescription)"
    }
    return .render
}

/// Refreshes Telemetry settings and recent `metrics.jsonl` summary.
func refreshTelemetryPanelState() {
    telemetryState.settings = telemetrySettingsStore.load()
    telemetryState.summary = dryRun ? PilotTelemetrySummary() : PilotTelemetrySummary.load(from: defaultMetricsURL)
}

/// Handles events targeting Usage, Cost & Telemetry controls (`telemetry.*`).
func handleTelemetryEvent(_ event: PanelEvent) -> CompanionEventOutcome {
    guard TelemetryBlocks.owns(event.block), let block = event.block else {
        return .notHandled
    }
    telemetryState.statusMessage = nil
    switch block {
    case TelemetryBlocks.localMetrics:
        guard let isOn = event.isOn else { return .keep }
        telemetryState.settings.localMetricsEnabled = isOn
        _ = try? telemetrySettingsStore.save(telemetryState.settings)
        let updated = telemetryState.settings
        withAgent { $0.setTelemetrySettings(updated) }
        telemetryState.statusMessage = isOn ? "Local usage & cost history enabled." : "Local usage history turned off."
        return .render
    case TelemetryBlocks.otlpExport:
        guard let isOn = event.isOn else { return .keep }
        telemetryState.settings.otlpExportEnabled = isOn
        _ = try? telemetrySettingsStore.save(telemetryState.settings)
        let updated = telemetryState.settings
        withAgent { $0.setTelemetrySettings(updated) }
        telemetryState.statusMessage = isOn ? "OTLP telemetry export enabled." : "OTLP telemetry export turned off."
        return .render
    case TelemetryBlocks.otlpEndpoint:
        guard event.kind == .submit || event.kind == .change, let raw = event.text else { return .keep }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard PilotTelemetrySettings.isValidEndpoint(trimmed) else {
            telemetryState.statusMessage = "Use an https:// URL or loopback http:// URL with no credentials."
            return .render
        }
        telemetryState.settings.otlpEndpoint = trimmed
        _ = try? telemetrySettingsStore.save(telemetryState.settings)
        let updated = telemetryState.settings
        withAgent { $0.setTelemetrySettings(updated) }
        telemetryState.statusMessage = "Saved OTLP collector endpoint."
        return .render
    default:
        return .keep
    }
}

func currentIslandPage(composer: Bool) -> UITree {
    pilot.islandPage(
        agent: agentState,
        companion: companionState,
        workflows: workflowState,
        telemetry: telemetryState.summary,
        composer: composer
    )
}

func currentSettingsPage(composer: Bool) -> UITree {
    pilot.settingsPage(
        companion: companionState,
        decider: deciderState,
        voice: voiceState,
        fastlane: fastlaneState,
        appNotes: appNotesState,
        pointer: pointerState,
        workflows: workflowState,
        telemetry: telemetryState,
        composer: composer
    )
}

/// Handles events targeting Fast Decider & Safety controls (`decider.*`).
func handleDeciderEvent(_ event: PanelEvent) -> CompanionEventOutcome {
    guard DeciderBlocks.owns(event.block), let block = event.block else {
        return .notHandled
    }
    deciderState.statusMessage = nil
    switch block {
    case DeciderBlocks.mode:
        guard let raw = event.text, let mode = PilotDeciderMode(rawValue: raw) else { return .keep }
        deciderState.settings.mode = mode
        _ = try? deciderSettingsStore.save(deciderState.settings)
        let updated = deciderState.settings
        withAgent { $0.setDeciderSettings(updated) }
        deciderState.statusMessage = "Updated decider mode to \(mode.title)."
        return .render
    case DeciderBlocks.injectionGuard:
        guard let isOn = event.isOn else { return .keep }
        deciderState.settings.promptInjectionGuard = isOn
        _ = try? deciderSettingsStore.save(deciderState.settings)
        let updated = deciderState.settings
        withAgent { $0.setDeciderSettings(updated) }
        deciderState.statusMessage = isOn
            ? "On-screen prompt-injection screening is on."
            : "On-screen prompt-injection screening is off."
        return .render
    case DeciderBlocks.geminiKey, DeciderBlocks.openaiKey:
        guard event.kind == .submit, let rawKey = event.text else { return .keep }
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .keep }
        let account = block == DeciderBlocks.geminiKey ? "GEMINI_API_KEY" : "OPENAI_API_KEY"
        if !dryRun {
            guard KeychainStore.save(trimmed, account: account) else {
                deciderState.statusMessage = "The API key was not saved in the Keychain."
                return .render
            }
        }
        if account == "GEMINI_API_KEY" {
            deciderState.hasGeminiKey = true
        } else {
            deciderState.hasOpenAIKey = true
        }
        if companionState.settings.engine.keyName == account {
            companionState.hasEngineKey = true
        }
        if AgentModels.keyName(for: agentState.model) == account {
            agentState.hasKey = true
        }
        deciderState.statusMessage = "\(account == "GEMINI_API_KEY" ? "Gemini" : "OpenAI") API key saved in your Keychain."
        withAgent { $0.refreshKey(forAccount: account) }
        return .render
    default:
        return .keep
    }
}

/// Closes any open Apple Image Playground window on the main thread.
func dismissImagePlaygroundIfOpen() {
    guard !dryRun else { return }
    DispatchQueue.main.async {
        MainActor.assumeIsolated {
            CompanionAppKit.cancelImagePlayground(dryRun: dryRun)
        }
    }
}

/// Shows what Pilot knows now: the island page, Settings panel (if open), and the closed island's mark.
func show(_ app: App, _ island: Panel) {
    let composer = app.supports(.composer)
    deciderState.activeModel = agentState.model
    if !dryRun && !agentState.busy {
        telemetryState.summary = PilotTelemetrySummary.load(from: defaultMetricsURL)
    }
    _ = island.render(currentIslandPage(composer: composer))
    _ = settingsPanel.render(currentSettingsPage(composer: composer))
    let status = pilot.islandStatus()
    // While a task runs, the closed island says what Pilot is doing.
    let activity: UIText? = agentState.busy ? .plain(agentState.label.isEmpty ? "Working" : agentState.label) : nil
    do {
        try app.status(status.state, text: .plain(status.text), activity: activity)
    } catch {
        app.log("no status: \(error)")
    }
}

/// Renders an off-screen compact preview URI for `profile` on the main queue (FIFO-ordered with
/// `bindCompanionToOverlay`; skipped in dry-run).
func refreshActiveCompanionPreview(profile: CompanionProfile, avatarImage: CGImage?) {
    guard !dryRun else { return }
    let waker = tool.waker
    DispatchQueue.main.async {
        let uri = MainActor.assumeIsolated {
            CompanionPreviewRenderer.renderPreviewDataURI(profile: profile, avatarImage: avatarImage)
        }
        waker.later { app in
            guard companionState.activeProfile == profile else { return }
            companionState.activePreviewDataURI = uri
            show(app, island)
        }
    }
}

/// Discovers live image models for `engine` off the toolkit thread via `pilot-brain image models`.
func refreshCompanionImageModels(for engine: CompanionImageEngine, baseURL: String) {
    guard !dryRun, engine.supportsModelListing else { return }
    let waker = tool.waker
    DispatchQueue.global(qos: .utility).async {
        let list = CompanionBrainCLI.listImageModels(
            brainPath: brainPath,
            engine: engine,
            baseURL: engine.requiresBaseURL ? baseURL : nil,
            key: { KeychainStore.read(account: $0) }
        )
        waker.later { app in
            companionState.updateModelList(list, for: engine)
            show(app, island)
        }
    }
}

/// Binds `profile`, optional `avatarImage`, and `size` into Freefall's live overlay and `Brand.name`,
/// FIFO-ordered on the main queue alongside `refreshActiveCompanionPreview`.
func bindCompanionToOverlay(_ profile: CompanionProfile, avatarImage: CGImage?, size: CompanionSize) {
    if dryRun {
        CompanionOverlayBinder.apply(profile, avatarImage: avatarImage, size: size)
    } else {
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                CompanionOverlayBinder.apply(profile, avatarImage: avatarImage, size: size)
            }
        }
    }
}

/// Starts async companion draft generation using `engine` without ever touching the screen or active companion.
func startCompanionDraft(_ app: App, prompt rawPrompt: String, engine: CompanionImageEngine, variation: Int) {
    let prompt = CompanionProfile.sanitizeSingleLine(rawPrompt, maxLength: CompanionProfile.maxPromptLength)
    guard !prompt.isEmpty else {
        companionState.statusMessage = "Describe your companion first (for example: a purple cosmic owl named Luna)."
        show(app, island)
        return
    }
    companionDraftGenID &+= 1
    let genID = companionDraftGenID
    lastCompanionPrompt = prompt
    lastCompanionEngine = engine
    lastCompanionVariation = variation
    if engine != .applePlayground {
        dismissImagePlaygroundIfOpen()
    }

    let settings = companionState.settings
    if engine.requiresBaseURL {
        let baseURL = settings.baseURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !baseURL.isEmpty, CompanionImageSettings.isValidBaseURL(baseURL) else {
            companionState.failGenerating(
                prompt: prompt,
                engine: engine,
                error: "Enter a valid https:// or local loopback http:// Base URL first."
            )
            show(app, island)
            return
        }
    }

    companionState.beginGenerating(prompt: prompt, engine: engine)
    show(app, island)

    let activeModel = agentState.model
    let prefs = loadPreferences(app)
    let selectedModel = settings.effectiveModel
    let customBaseURL = settings.baseURL
    let store = companionStore
    let waker = tool.waker

    let llmHandler: CompanionDesigner.LLMHandler?
    if dryRun {
        llmHandler = nil
    } else {
        llmHandler = { instructions, userPrompt in
            try await withCheckedThrowingContinuation { (cont: CheckedContinuation<String, Error>) in
                DispatchQueue.global(qos: .userInitiated).async {
                    do {
                        let reply = try CompanionBrainCLI.ask(
                            brainPath: brainPath,
                            model: activeModel,
                            instructions: instructions,
                            prompt: userPrompt,
                            key: { KeychainStore.read(account: $0) },
                            preferences: prefs
                        )
                        cont.resume(returning: reply)
                    } catch {
                        cont.resume(throwing: error)
                    }
                }
            }
        }
    }

    if engine == .applePlayground {
        Task.detached(priority: .userInitiated) {
            let designer = CompanionDesigner(enableAppleIntelligence: !dryRun, llmHandler: llmHandler)
            let design = await designer.synthesize(
                prompt: prompt,
                variation: variation,
                engineUsed: CompanionImageEngine.applePlayground.rawValue
            )
            await MainActor.run {
                CompanionAppKit.presentImagePlayground(dryRun: dryRun, prompt: prompt) { result in
                    switch result {
                    case .success(let imageURL):
                        DispatchQueue.global(qos: .userInitiated).async {
                            do {
                                let cutout = try CompanionImageCutout.process(url: imageURL, useVision: !dryRun)
                                _ = try? store.saveDraftAvatar(cutout.avatarPNG)
                                let profile = CompanionProfile(
                                    mode: .image,
                                    prompt: prompt,
                                    name: design.profile.name,
                                    tone: design.profile.tone,
                                    palette: cutout.extractedPalette,
                                    living: design.profile.living,
                                    trailStyle: design.profile.trailStyle,
                                    imageFilename: CompanionProfile.defaultAvatarFilename,
                                    engineUsed: CompanionImageEngine.applePlayground.rawValue
                                ).sanitized()
                                let draft = CompanionDraft(
                                    profile: profile,
                                    avatarPNG: cutout.avatarPNG,
                                    previewDataURI: cutout.previewDataURI,
                                    designSource: design.source,
                                    variation: variation,
                                    engineLabel: CompanionImageEngine.applePlayground.shortTitle
                                )
                                waker.later { app in
                                    guard companionDraftGenID == genID else { return }
                                    companionState.finishGenerating(draft)
                                    show(app, island)
                                }
                            } catch {
                                waker.later { app in
                                    guard companionDraftGenID == genID else { return }
                                    companionState.failGenerating(prompt: prompt, engine: engine, error: error.localizedDescription)
                                    show(app, island)
                                }
                            }
                        }
                    case .failure(let error):
                        waker.later { app in
                            guard companionDraftGenID == genID else { return }
                            if let appKitErr = error as? CompanionAppKitError, appKitErr == .cancelled {
                                companionState.cancelDraft()
                            } else {
                                companionState.failGenerating(prompt: prompt, engine: engine, error: error.localizedDescription)
                            }
                            show(app, island)
                        }
                    }
                }
            }
        }
        return
    }

    Task.detached(priority: .userInitiated) {
        let designer = CompanionDesigner(enableAppleIntelligence: !dryRun, llmHandler: llmHandler)
        let design = await designer.synthesize(prompt: prompt, variation: variation, engineUsed: engine.rawValue)

        if engine == .living {
            let previewURI: String?
            if dryRun {
                previewURI = nil
            } else {
                previewURI = await MainActor.run {
                    CompanionPreviewRenderer.renderPreviewDataURI(profile: design.profile)
                }
            }
            let draft = CompanionDraft(
                profile: design.profile,
                avatarPNG: nil,
                previewDataURI: previewURI,
                designSource: design.source,
                variation: variation,
                engineLabel: CompanionImageEngine.living.shortTitle
            )
            waker.later { app in
                guard companionDraftGenID == genID else { return }
                companionState.finishGenerating(draft)
                show(app, island)
            }
            return
        }

        if dryRun {
            waker.later { app in
                guard companionDraftGenID == genID else { return }
                companionState.failGenerating(
                    prompt: prompt,
                    engine: engine,
                    error: "Raster image generation is disabled in dry-run mode."
                )
                show(app, island)
            }
            return
        }

        let stickerPrompt = CompanionDesigner.stickerImagePrompt(for: prompt, profile: design.profile)
        let tempURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("pilot-companion-gen-\(UUID().uuidString).png")
        defer { try? FileManager.default.removeItem(at: tempURL) }

        do {
            let genOutput = try CompanionBrainCLI.generateImage(
                brainPath: brainPath,
                engine: engine,
                model: selectedModel.isEmpty ? nil : selectedModel,
                baseURL: engine.requiresBaseURL ? customBaseURL : nil,
                prompt: stickerPrompt,
                outURL: tempURL,
                key: { KeychainStore.read(account: $0) }
            )
            let cutout = try CompanionImageCutout.process(url: tempURL, useVision: true)
            _ = try? store.saveDraftAvatar(cutout.avatarPNG)
            let engineUsed = genOutput.model.isEmpty ? engine.rawValue : "\(engine.rawValue):\(genOutput.model)"
            let profile = CompanionProfile(
                mode: .image,
                prompt: prompt,
                name: design.profile.name,
                tone: design.profile.tone,
                palette: cutout.extractedPalette,
                living: design.profile.living,
                trailStyle: design.profile.trailStyle,
                imageFilename: CompanionProfile.defaultAvatarFilename,
                engineUsed: engineUsed
            ).sanitized()
            let draft = CompanionDraft(
                profile: profile,
                avatarPNG: cutout.avatarPNG,
                previewDataURI: cutout.previewDataURI,
                designSource: design.source,
                variation: variation,
                engineLabel: CompanionStudioState.displayEngineLabel(for: engineUsed)
            )
            waker.later { app in
                guard companionDraftGenID == genID else { return }
                companionState.finishGenerating(draft)
                show(app, island)
            }
        } catch {
            waker.later { app in
                guard companionDraftGenID == genID else { return }
                companionState.failGenerating(prompt: prompt, engine: engine, error: error.localizedDescription)
                show(app, island)
            }
        }
    }
}

/// Opens `NSOpenPanel` for local image upload, processes cutout, and opens the Apply/Cancel draft preview.
func startCompanionUpload(_ app: App) {
    guard !dryRun else {
        companionState.statusMessage = "Image upload is unavailable in dry-run mode."
        show(app, island)
        return
    }
    companionDraftGenID &+= 1
    let genID = companionDraftGenID
    let current = companionState.activeProfile
    let typedPrompt = companionState.promptText
    let currentEngine = companionState.settings.engine
    let store = companionStore
    let waker = tool.waker

    DispatchQueue.main.async {
        CompanionAppKit.pickImageFile(dryRun: dryRun) { url in
            guard let url else { return }
            waker.later { app in
                guard companionDraftGenID == genID else { return }
                companionState.beginGenerating(
                    prompt: typedPrompt,
                    engine: currentEngine,
                    status: "Processing uploaded companion image…"
                )
                show(app, island)
            }
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let cutout = try CompanionImageCutout.process(url: url, useVision: true)
                    _ = try? store.saveDraftAvatar(cutout.avatarPNG)
                    let extractedName = CompanionDesigner.extractName(from: typedPrompt)
                    let resolvedName = extractedName ?? current.name
                    let profile = CompanionProfile(
                        mode: .image,
                        prompt: typedPrompt.isEmpty ? current.prompt : typedPrompt,
                        name: resolvedName,
                        tone: current.tone,
                        palette: cutout.extractedPalette,
                        living: current.living,
                        trailStyle: current.isDefault ? .sparkles : current.trailStyle,
                        imageFilename: CompanionProfile.defaultAvatarFilename,
                        engineUsed: "upload"
                    ).sanitized()
                    let draft = CompanionDraft(
                        profile: profile,
                        avatarPNG: cutout.avatarPNG,
                        previewDataURI: cutout.previewDataURI,
                        designSource: nil,
                        variation: 0,
                        engineLabel: "Uploaded image"
                    )
                    waker.later { app in
                        guard companionDraftGenID == genID else { return }
                        companionState.finishGenerating(draft)
                        show(app, island)
                    }
                } catch {
                    waker.later { app in
                        guard companionDraftGenID == genID else { return }
                        companionState.failGenerating(
                            prompt: typedPrompt,
                            engine: currentEngine,
                            error: error.localizedDescription
                        )
                        show(app, island)
                    }
                }
            }
        }
    }
}

/// Applies the pending companion draft atomically, binds it to `Brand` + overlay, and updates `AgentRunner`.
func applyCompanionDraft(_ app: App) {
    guard case .ready(let ready) = companionState.draft else { return }
    do {
        let saved = try companionStore.save(ready.profile, avatarPNG: ready.avatarPNG)
        let avatarImage = companionStore.loadAvatarImage(for: saved)
        bindCompanionToOverlay(saved, avatarImage: avatarImage, size: companionState.settings.size)
        agentState.companionName = saved.effectiveBrandName
        withAgent { $0.setCompanion(saved, celebrateIfVisible: true) }
        companionState.applyDraft(activePreviewDataURI: ready.previewDataURI)
        if companionState.activePreviewDataURI == nil {
            refreshActiveCompanionPreview(profile: saved, avatarImage: avatarImage)
        }
        show(app, island)
        try? app.showMessage("Companion updated to \(saved.name).", icon: "sparkles")
    } catch {
        companionState.statusMessage = "Could not save companion: \(error.localizedDescription)"
        show(app, island)
    }
}

/// Restores Pilot's default orange droplet, clearing stored companion files and restarting an idle brain.
func resetCompanion(_ app: App) {
    companionDraftGenID &+= 1
    dismissImagePlaygroundIfOpen()
    do {
        try companionStore.reset()
    } catch {
        app.log("companion reset error: \(error)")
    }
    bindCompanionToOverlay(.default, avatarImage: nil, size: companionState.settings.size)
    agentState.companionName = nil
    withAgent { $0.setCompanion(.default, celebrateIfVisible: false) }
    companionState.applyReset(defaultPreviewDataURI: nil)
    refreshActiveCompanionPreview(profile: .default, avatarImage: nil)
    show(app, island)
    try? app.showMessage("Restored Pilot's default companion.", icon: "arrow.counterclockwise")
}

enum CompanionEventOutcome {
    case notHandled
    case keep
    case render
}

/// Handles any Companion Studio or draft preview block event (shared across the island and Settings panels).
func handleCompanionEvent(_ app: App, _ event: PanelEvent) -> CompanionEventOutcome {
    guard let block = event.block, CompanionBlocks.owns(block) else { return .notHandled }
    switch block {
    case CompanionBlocks.toggleStudio:
        companionState.toggleOpen()
        if companionState.isOpen {
            if companionState.activePreviewDataURI == nil {
                let profile = companionState.activeProfile
                let avatar = companionStore.loadAvatarImage(for: profile)
                refreshActiveCompanionPreview(profile: profile, avatarImage: avatar)
            }
            if companionState.settings.engine.supportsModelListing {
                refreshCompanionImageModels(for: companionState.settings.engine, baseURL: companionState.settings.baseURL)
            }
        }
        return .render
    case CompanionBlocks.prompt:
        if let text = event.text {
            companionState.promptText = text
        }
        if event.kind == .submit {
            startCompanionDraft(
                app,
                prompt: event.text ?? companionState.promptText,
                engine: companionState.settings.engine,
                variation: 0
            )
            return .render
        }
        return .keep
    case CompanionBlocks.size:
        guard let raw = event.text, let size = CompanionSize(rawValue: raw) else { return .keep }
        companionState.selectSize(size)
        _ = try? companionSettingsStore.save(companionState.settings)
        let profile = companionState.activeProfile
        let avatar = companionStore.loadAvatarImage(for: profile)
        bindCompanionToOverlay(profile, avatarImage: avatar, size: companionState.settings.size)
        return .render
    case CompanionBlocks.engine:
        guard let raw = event.text, let engine = CompanionImageEngine(rawValue: raw) else { return .keep }
        companionState.selectEngine(engine, hasKey: hasCompanionEngineKey(engine))
        _ = try? companionSettingsStore.save(companionState.settings)
        if engine.supportsModelListing {
            refreshCompanionImageModels(for: engine, baseURL: companionState.settings.baseURL)
        }
        return .render
    case CompanionBlocks.modelPick:
        guard let value = event.text else { return .keep }
        companionState.selectModel(value)
        _ = try? companionSettingsStore.save(companionState.settings)
        return .render
    case CompanionBlocks.modelCustom:
        guard event.kind == .submit, let value = event.text else { return .keep }
        companionState.selectModel(value)
        _ = try? companionSettingsStore.save(companionState.settings)
        return .render
    case CompanionBlocks.baseURL:
        guard event.kind == .submit, let value = event.text else { return .keep }
        if companionState.setBaseURL(value) {
            _ = try? companionSettingsStore.save(companionState.settings)
        }
        return .render
    case CompanionBlocks.apiKey:
        guard event.kind == .submit, let rawKey = event.text,
              let keyName = companionState.settings.engine.keyName else { return .keep }
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .keep }
        if !dryRun {
            guard KeychainStore.save(trimmed, account: keyName) else {
                companionState.statusMessage = "The API key was not saved in the Keychain."
                return .render
            }
        }
        companionState.hasEngineKey = true
        companionState.statusMessage = "API key saved in your Keychain."
        if AgentModels.keyName(for: agentState.model) == keyName {
            agentState.hasKey = true
        }
        if keyName == "GEMINI_API_KEY" { deciderState.hasGeminiKey = true }
        if keyName == "OPENAI_API_KEY" { deciderState.hasOpenAIKey = true }
        withAgent { $0.refreshKey(forAccount: keyName) }
        if companionState.settings.engine.supportsModelListing {
            refreshCompanionImageModels(for: companionState.settings.engine, baseURL: companionState.settings.baseURL)
        }
        return .render
    case CompanionBlocks.upload:
        dismissImagePlaygroundIfOpen()
        startCompanionUpload(app)
        return .render
    case CompanionBlocks.testOnScreen:
        guard !companionState.testingOnScreen else { return .keep }
        if dryRun {
            companionState.statusMessage = "On-screen companion preview is disabled in dry-run mode."
        } else {
            companionState.testingOnScreen = true
            let profile = companionState.activeProfile
            let waker = tool.waker
            DispatchQueue.main.async {
                CompanionAppKit.runOnScreenTest(dryRun: dryRun, profile: profile) {
                    waker.later { app in
                        companionState.testingOnScreen = false
                        show(app, island)
                    }
                }
            }
        }
        return .render
    case CompanionBlocks.reset:
        resetCompanion(app)
        return .render
    case CompanionBlocks.applyDraft:
        applyCompanionDraft(app)
        return .render
    case CompanionBlocks.retryDraft:
        if case .ready(let ready) = companionState.draft, ready.profile.engineUsed == "upload" {
            startCompanionUpload(app)
            return .render
        }
        let nextPrompt: String
        let nextEngine: CompanionImageEngine
        let nextVariation: Int
        switch companionState.draft {
        case .ready(let ready):
            nextPrompt = ready.profile.prompt.isEmpty ? lastCompanionPrompt : ready.profile.prompt
            nextEngine = lastCompanionEngine
            nextVariation = ready.variation + 1
        case .failed(let prompt, let engine, _):
            nextPrompt = prompt
            nextEngine = engine
            nextVariation = lastCompanionVariation + 1
        default:
            nextPrompt = lastCompanionPrompt
            nextEngine = lastCompanionEngine
            nextVariation = lastCompanionVariation + 1
        }
        startCompanionDraft(app, prompt: nextPrompt, engine: nextEngine, variation: nextVariation)
        return .render
    case CompanionBlocks.cancelDraft:
        companionDraftGenID &+= 1
        dismissImagePlaygroundIfOpen()
        companionStore.clearDraft()
        companionState.cancelDraft()
        return .render
    case CompanionBlocks.fallbackLiving:
        let prompt: String
        if case .failed(let failedPrompt, _, _) = companionState.draft {
            prompt = failedPrompt
        } else {
            prompt = lastCompanionPrompt
        }
        startCompanionDraft(app, prompt: prompt, engine: .living, variation: 0)
        return .render
    case CompanionBlocks.refreshModels:
        if companionState.settings.engine.supportsModelListing {
            refreshCompanionImageModels(for: companionState.settings.engine, baseURL: companionState.settings.baseURL)
        }
        return .render
    default:
        return .notHandled
    }
}

let island: Panel = tool.panel(PilotTool.islandPanel, onOpen: { app, _ in
    pilot.refresh()
    refreshModels(includeAgy: false)
    if companionState.isOpen && companionState.settings.engine.supportsModelListing {
        refreshCompanionImageModels(for: companionState.settings.engine, baseURL: companionState.settings.baseURL)
    }
    return currentIslandPage(composer: app.supports(.composer))
}, onEvent: { app, panel, event in
    switch handleCompanionEvent(app, event) {
    case .render:
        let composer = app.supports(.composer)
        _ = settingsPanel.render(currentSettingsPage(composer: composer))
        return .page(currentIslandPage(composer: composer))
    case .keep:
        return .keep
    case .notHandled:
        break
    }
    switch handleWorkflowEvent(event) {
    case .render:
        let composer = app.supports(.composer)
        _ = settingsPanel.render(currentSettingsPage(composer: composer))
        return .page(currentIslandPage(composer: composer))
    case .keep:
        return .keep
    case .notHandled:
        break
    }
    switch event.block {
    case "checkScreen"?: startScreen(app, panel)
    case "showOverlay"?: startOverlay(app, panel)
    case AgentBlocks.task?:
        guard event.kind == .submit, let text = event.text else { return .keep }
        if dryRun {
            switch CompanionIntent.classify(text) {
            case .reset:
                resetCompanion(app)
            case .customize(let prompt):
                startCompanionDraft(app, prompt: prompt, engine: companionState.settings.engine, variation: 0)
            case .none:
                break
            }
        } else {
            withAgent { $0.run(text) }
        }
    case AgentBlocks.mode?:
        guard let value = event.text, let mode = AgentMode(rawValue: value) else { return .keep }
        agentState.mode = mode
        remember(app, AgentSettings.modeKey, mode.rawValue)
        withAgent { $0.setMode(mode) }
    case AgentBlocks.app?:
        let picked = event.text.flatMap { $0.isEmpty ? nil : $0 }
        agentState.targetApp = picked
        remember(app, AgentSettings.appKey, picked ?? "")
        withAgent { $0.setTargetApp(picked) }
    case AgentBlocks.talk?:
        // Dry-run mode (VITRUVIAN_PILOT_DRY_RUN) has no microphone.
        if dryRun { agentState.error = "Talk is off here: Pilot runs without its microphone in this mode." }
        talk()
    case AgentBlocks.stop?:
        withAgent { $0.stopTask() }
    case let block? where AgentBlocks.answer(block) != nil:
        let (approved, id) = AgentBlocks.answer(block)!
        withAgent { $0.answerConfirm(approved, id: id) }
    case AgentBlocks.provider?:
        guard let value = event.text, let picked = ModelProvider(rawValue: value) else { return .keep }
        if picked.typesModel {
            agentState.providerPick = ModelProvider.of(agentState.model) == picked ? nil : picked
        } else if ModelProvider.of(agentState.model) == picked {
            agentState.providerPick = nil
        } else if let model = PilotModels.defaultModel(picked, lists: agentState.modelLists), let vendor = picked.vendor {
            useModel(app, "\(vendor):\(model)")
        } else {
            // Its models are not read yet: it starts on its default once they are.
            agentState.providerPick = picked
        }
        if picked.isLive { refreshModels(includeAgy: picked == .agy || picked == .chatgpt) }
    case AgentBlocks.routineName?:
        guard event.kind == .submit else { return .keep }
        let typed = event.text ?? ""
        withAgent { $0.saveRoutine(named: typed) }
    case AgentBlocks.routineDismiss?:
        withAgent { $0.dismissRoutineOffer() }
    case let block? where AgentBlocks.routineButton(block) != nil:
        let (run, i) = AgentBlocks.routineButton(block)!
        withAgent { run ? $0.runRoutine(at: i) : $0.deleteRoutine(at: i) }
    case AgentBlocks.live?:
        guard !dryRun else {
            agentState.error = "Live is off here: Pilot runs without its microphone in this mode."
            return .page(pilot.islandPage(agent: agentState, companion: companionState, composer: app.supports(.composer)))
        }
        let on = agentState.live.on
        withAgent { on ? $0.stopLive() : $0.startLive() }
    case AgentBlocks.liveKey?:
        guard event.kind == .submit, let key = event.text else { return .keep }
        withAgent { $0.saveLiveKey(key) }
        if let keyName = loadPreferences(app).liveKeyName,
           !key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            if keyName == companionState.settings.engine.keyName {
                companionState.hasEngineKey = true
            }
            if keyName == "GEMINI_API_KEY" { deciderState.hasGeminiKey = true }
            if keyName == "OPENAI_API_KEY" { deciderState.hasOpenAIKey = true }
        }
    case AgentBlocks.localPull?:
        guard !agentState.localPull.running, !dryRun else { return .keep }
        pullLocalModel()
    case AgentBlocks.chatgptSignIn?:
        guard !agentState.chatgptLogin.running, !dryRun else { return .keep }
        signInWithChatGPT()
    case AgentBlocks.modelPick?:
        guard let model = event.text, !model.isEmpty, let vendor = agentState.provider.vendor else { return .keep }
        useModel(app, "\(vendor):\(model)")
    case AgentBlocks.model?:
        guard event.kind == .submit, let spec = event.text else { return .keep }
        let trimmed = spec.trimmingCharacters(in: .whitespaces)
        if AgentModels.valid(trimmed) { remember(app, AgentSettings.modelKey, trimmed) }
        withAgent { $0.setModel(spec) }
    case AgentBlocks.key?:
        guard event.kind == .submit, let key = event.text else { return .keep }
        withAgent { $0.saveKey(key) }
        if let keyName = AgentModels.keyName(for: agentState.model),
           !key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            if keyName == companionState.settings.engine.keyName {
                companionState.hasEngineKey = true
            }
            if keyName == "GEMINI_API_KEY" { deciderState.hasGeminiKey = true }
            if keyName == "OPENAI_API_KEY" { deciderState.hasOpenAIKey = true }
        }
    default: return .keep
    }
    return .page(currentIslandPage(composer: app.supports(.composer)))
})

let settingsPanel: Panel = tool.panel(PilotTool.settingsPanel, onOpen: { app, _ in
    companionState.hasEngineKey = hasCompanionEngineKey(companionState.settings.engine)
    refreshDeciderPanelState()
    refreshVoicePanelState(app)
    refreshFastLanePanelState()
    refreshAppNotesPanelState()
    refreshPointerPanelState()
    refreshWorkflowPanelState()
    refreshTelemetryPanelState()
    if companionState.activePreviewDataURI == nil {
        let profile = companionState.activeProfile
        let avatar = companionStore.loadAvatarImage(for: profile)
        refreshActiveCompanionPreview(profile: profile, avatarImage: avatar)
    }
    if companionState.settings.engine.supportsModelListing {
        refreshCompanionImageModels(for: companionState.settings.engine, baseURL: companionState.settings.baseURL)
    }
    return currentSettingsPage(composer: app.supports(.composer))
}, onEvent: { app, _, event in
    for outcome in [
        handleDeciderEvent(event),
        handleVoiceEvent(app, event),
        handleFastLaneEvent(event),
        handleAppNotesEvent(event),
        handlePointerEvent(event),
        handleWorkflowEvent(event),
        handleTelemetryEvent(event),
        handleCompanionEvent(app, event),
    ] {
        switch outcome {
        case .render:
            let composer = app.supports(.composer)
            _ = island.render(currentIslandPage(composer: composer))
            return .page(currentSettingsPage(composer: composer))
        case .keep:
            return .keep
        case .notHandled:
            continue
        }
    }
    return .keep
})

/// Pilot's options in Atrium's Settings, as saved.
func loadPreferences(_ app: App) -> PilotPreferences {
    PilotPreferences.load(bool: { (try? app.value($0))?.boolValue },
                          string: { (try? app.value($0))?.stringValue })
}

// A change in Atrium's Settings applies from the next task.
tool.onPreferencesChanged = { app, changed in
    guard changed.keys.contains(where: PilotPreferences.keys.contains) else { return }
    let prefs = loadPreferences(app)
    voiceState.speakRepliesEnabled = prefs.speakReplies
    DispatchQueue.main.async { voice?.language = prefs.transcriptionLanguage }
    withAgent { $0.setPreferences(prefs) }
    show(app, island)
}

/// Plans with `spec` from the next task on, and remembers it.
func useModel(_ app: App, _ spec: String) {
    agentState.providerPick = nil
    agentState.model = spec
    remember(app, AgentSettings.modelKey, spec)
    withAgent { $0.setModel(spec) }
}

/// Reads the models Ollama, oMLX and (with `includeAgy`) agy offer now, off
/// the toolkit's thread, and shows them.
func refreshModels(includeAgy: Bool) {
    let waker = tool.waker
    PilotModels.readAll(includeAgy: includeAgy, brain: brainPath) { lists in
        waker.later { app in
            for (provider, models) in lists { agentState.modelLists[provider] = models }
            // A provider picked before its models were read starts on its default.
            if let p = agentState.providerPick, p != .other, let vendor = p.vendor,
               let model = PilotModels.defaultModel(p, lists: agentState.modelLists) {
                useModel(app, "\(vendor):\(model)")
            }
            show(app, island)
        }
    }
}

/// Get a small local model: Ollama pulls `PilotModels.localStarter`
/// (`/api/pull`, streamed), the panel shows how far it is, and Pilot plans
/// with it when it is there.
func pullLocalModel() {
    agentState.localPull = .pulling(status: "starting", fraction: nil)
    let waker = tool.waker
    let model = PilotModels.localStarter
    DispatchQueue.global(qos: .utility).async {
        var req = URLRequest(url: URL(string: "http://127.0.0.1:11434/api/pull")!, timeoutInterval: 3600)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try? JSONSerialization.data(withJSONObject: ["model": model, "stream": true])
        let reader = PullReader { status, fraction in
            waker.later { app in
                agentState.localPull = .pulling(status: status, fraction: fraction)
                show(app, island)
            }
        }
        let session = URLSession(configuration: .default, delegate: reader, delegateQueue: nil)
        session.dataTask(with: req).resume()
        reader.done.wait()
        session.finishTasksAndInvalidate()
        let failure = reader.failure
        waker.later { app in
            if let failure {
                agentState.localPull = .failed("Ollama could not get \(model): \(failure)")
            } else {
                agentState.localPull = .idle
                useModel(app, "ollama:\(model)")
            }
            show(app, island)
            refreshModels(includeAgy: false)
        }
    }
}

/// Reads Ollama's pull stream line by line.
final class PullReader: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    let done = DispatchSemaphore(value: 0)
    var failure: String?
    private var buffer = Data()
    private let update: (String, Double?) -> Void
    init(update: @escaping (String, Double?) -> Void) { self.update = update }

    func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        buffer.append(data)
        while let nl = buffer.firstIndex(of: 0x0A) {
            let line = buffer[buffer.startIndex..<nl]
            buffer.removeSubrange(buffer.startIndex...nl)
            guard let p = PilotModels.pullProgress(Data(line)) else { continue }
            if let e = p.error { failure = e } else { update(p.status, p.fraction) }
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if let error, failure == nil { failure = error.localizedDescription }
        if let http = task.response as? HTTPURLResponse, http.statusCode != 200, failure == nil {
            failure = "HTTP \(http.statusCode)"
        }
        done.signal()
    }
}

/// Sign in with ChatGPT: `pilot-brain chatgpt login` runs Codex's own
/// sign-in (it opens the page in the browser and saves its own sign-in;
/// Pilot never sees it). Its sign-in link is offered in the panel too, and
/// the ChatGPT models are read again when it ends.
func signInWithChatGPT() {
    agentState.chatgptLogin = .waiting(link: nil)
    let waker = tool.waker
    let p = Process()
    p.executableURL = URL(fileURLWithPath: brainPath)
    p.arguments = ["chatgpt", "login"]
    let out = Pipe()
    let err = Pipe()
    p.standardOutput = out
    p.standardError = err
    out.fileHandleForReading.readabilityHandler = { handle in
        let read = PipeRead.next(handle)  // never availableData: it raises on EAGAIN, which ends the tool
        if read == .end { handle.readabilityHandler = nil }
        guard case .data(let data) = read else { return }
        let chunk = String(decoding: data, as: UTF8.self)
        guard let link = chunk.split(whereSeparator: \.isNewline).lazy
            .compactMap({ PilotModels.signInLink(in: String($0)) }).first else { return }
        waker.later { app in
            if agentState.chatgptLogin.running { agentState.chatgptLogin = .waiting(link: link) }
            show(app, island)
        }
    }
    p.terminationHandler = { done in
        out.fileHandleForReading.readabilityHandler = nil
        let why = String(decoding: err.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let ok = done.terminationStatus == 0
        waker.later { app in
            agentState.chatgptLogin = ok ? .idle : .failed(why.isEmpty ? "Sign-in did not finish. Try again." : why)
            // A brain started before the sign-in starts again with it.
            if ok, ModelProvider.of(agentState.model) == .chatgpt {
                let spec = agentState.model
                withAgent { _ = $0.setModel(spec) }
            }
            show(app, island)
            refreshModels(includeAgy: true)
        }
    }
    do {
        try p.run()
    } catch {
        agentState.chatgptLogin = .failed("Could not start the sign-in: \(error.localizedDescription)")
    }
}

/// Results come back on other threads; the toolkit's waker brings them to
/// its own thread before they touch `pilot` or the app.
func startScreen(_ app: App, _ panel: Panel) {
    let waker = tool.waker
    pilot.startScreen { result in
        waker.later { app in
            pilot.finishScreen(result)
            show(app, panel)
            try? app.showMessage("Screen capture: \(result.summary)", icon: result.icon)
        }
    }
    show(app, panel)
}

func startOverlay(_ app: App, _ panel: Panel) {
    let waker = tool.waker
    pilot.startOverlay { result in
        waker.later { app in
            pilot.finishOverlay(result)
            show(app, panel)
            try? app.showMessage("Overlay: \(result.summary)", icon: result.icon)
        }
    }
    show(app, panel)
}

tool.command("checkScreen") { app in startScreen(app, island) }
tool.command("showOverlay") { app in startOverlay(app, island) }
tool.command("talk") { app in
    talk()
    show(app, island)
}
tool.command("stop") { app in
    withAgent { $0.stopTask() }
    show(app, island)
}
/// Ends the brain; the next task starts a fresh one.
tool.command("reconnect") { app in
    withAgent { $0.shutdown() }
    show(app, island)
}
/// Opens Companion Studio inside Pilot's island panel.
tool.command("customizeCompanion") { app in
    companionState.openStudio()
    if companionState.activePreviewDataURI == nil {
        let profile = companionState.activeProfile
        let avatar = companionStore.loadAvatarImage(for: profile)
        refreshActiveCompanionPreview(profile: profile, avatarImage: avatar)
    }
    if companionState.settings.engine.supportsModelListing {
        refreshCompanionImageModels(for: companionState.settings.engine, baseURL: companionState.settings.baseURL)
    }
    show(app, island)
    try? app.showMessage("Companion Studio opened in the Pilot island panel.", icon: "sparkles")
}
/// Opens Pilot's island panel to trigger saved routines or multi-app workflows (also bindable as a global shortcut).
tool.command("runRoutine") { app in
    refreshWorkflowPanelState()
    show(app, island)
    let total = agentState.routines.count + workflowState.workflows.count
    if total == 0 {
        try? app.showMessage("No saved routines or workflows yet. Finish a task or add a workflow in Pilot Settings.", icon: "repeat")
    } else if workflowState.workflows.count == 1,
              agentState.routines.isEmpty,
              let only = workflowState.workflows.first,
              only.parameters.isEmpty,
              !dryRun {
        withAgent { $0.run(only.invocation(arguments: "")) }
        try? app.showMessage("Running workflow \"\(only.name)\".", icon: "repeat")
    } else {
        try? app.showMessage("Pick any of your \(total) routine(s)/workflow(s) in the Pilot island panel.", icon: "repeat")
    }
}

/// Freefall's self-test: the scripted Demo model in dry-run on blank frames,
/// through the real brain and session, with no permission needed.
tool.command("selfTest") { app in
    let waker = tool.waker
    DispatchQueue.main.async {
        let test = AgentRunner(brainPath: brainPath)
        test.selfTest = true
        var reported = false
        test.changed = {
            let s = test.state
            let result: String?
            switch (s.phase, s.history.first?.state) {
            case (_, "done"?): result = "Self-test passed: the brain planned a dry run and the session ran it."
            case (.failed(let why), _): result = "Self-test failed: \(why)"
            case (_, "stopped"?): result = "Self-test failed: \(s.history.first?.note ?? "the task stopped")"
            default: result = nil
            }
            guard let result, !reported else { return }
            reported = true
            test.changed = {}
            test.shutdown()
            waker.later { app in try? app.showMessage(result, icon: result.contains("passed") ? "checkmark.circle" : "xmark.octagon") }
        }
        test.run("show me a dry run")
    }
    _ = app
}

// The status goes when the program ends, so it is set each time it starts.
/// The confirmation a notification was last posted for.
var noticedConfirm: String?

/// A line waits for the person's OK: say so in a macOS notification too, as
/// the island may be closed. Clicking it allows that one line (the tap names
/// it); no answer is a no when the countdown ends.
func noticeConfirm(_ app: App, _ confirm: AgentConfirm?) {
    guard let confirm, confirm.id != noticedConfirm else { return }
    noticedConfirm = confirm.id
    do {
        try app.showNotice("Pilot wants to: \(confirm.summary)",
                           detail: "Click to allow it. With no answer, Pilot does not.",
                           icon: "hand.raised", system: true,
                           tap: NoticeTap(panel: PilotTool.islandPanel, block: AgentBlocks.allow(confirm.id)))
    } catch {
        app.log("no notice: \(error)")
    }
}

/// Saves one of Pilot's settings in Atrium's storage for the tool.
func remember(_ app: App, _ key: String, _ value: String) {
    do { try app.setValue(.string(value), for: key) } catch { app.log("not saved: \(key): \(error)") }
}

tool.onStart = { app in
    didStart = true
    AccessibilityCleanup.start(in: app.dataFolder)
    // Load persisted companion profile, image engine settings, decider settings, voice settings, and fast-lane settings from `<ToolData>/`.
    companionStore = CompanionStore(toolDataDirectory: app.dataFolder)
    companionSettingsStore = CompanionSettingsStore(toolDataDirectory: app.dataFolder)
    deciderSettingsStore = PilotDeciderSettingsStore(toolDataDirectory: app.dataFolder)
    voiceSettingsStore = PilotVoiceSettingsStore(toolDataDirectory: app.dataFolder)
    fastlaneSettingsStore = PilotFastLaneSettingsStore(toolDataDirectory: app.dataFolder)
    appNotesStore = PilotAppNotesStore(toolDataDirectory: app.dataFolder)
    pointerSettingsStore = PilotPointerSettingsStore(toolDataDirectory: app.dataFolder)
    workflowStore = PilotWorkflowStore(toolDataDirectory: app.dataFolder)
    telemetrySettingsStore = PilotTelemetrySettingsStore(toolDataDirectory: app.dataFolder)
    let loadedProfile = companionStore.load()
    let loadedAvatar = companionStore.loadAvatarImage(for: loadedProfile)
    let loadedImageSettings = companionSettingsStore.load()
    let loadedDeciderSettings = deciderSettingsStore.load()
    let loadedVoiceSettings = voiceSettingsStore.load()
    var loadedFastLaneSettings = fastlaneSettingsStore.load()
    let loadedAppNotesSettings = appNotesStore.loadSettings()
    let loadedPointerSettings = pointerSettingsStore.load()
    let loadedWorkflows = workflowStore.load()
    let loadedTelemetrySettings = telemetrySettingsStore.load()
    if !FileManager.default.fileExists(atPath: workflowStore.fileURL.path) {
        _ = try? workflowStore.save(loadedWorkflows)
    }
    // Ensure `<ToolData>/fastlane/settings.json` exists with 0700/0600 permissions so `pilot-brain` reads a canonical file.
    if !FileManager.default.fileExists(atPath: fastlaneSettingsStore.fileURL.path) {
        do {
            _ = try fastlaneSettingsStore.save(loadedFastLaneSettings)
        } catch {
            loadedFastLaneSettings = .failClosed
            fastlaneState.statusMessage = "Could not initialize Fast-Lane settings: \(error.localizedDescription)"
        }
    }

    bindCompanionToOverlay(loadedProfile, avatarImage: loadedAvatar, size: loadedImageSettings.size)
    companionState.activeProfile = loadedProfile
    companionState.settings = loadedImageSettings
    companionState.hasEngineKey = hasCompanionEngineKey(loadedImageSettings.engine)
    deciderState.settings = loadedDeciderSettings
    voiceState.settings = loadedVoiceSettings
    fastlaneState.settings = loadedFastLaneSettings
    fastlaneState.configPath = fastlaneSettingsStore.fileURL.path
    fastlaneState.hasFirecrawlKey = !dryRun && KeychainStore.has(account: PilotFastLaneSettings.firecrawlKeyAccount)
    appNotesState.settings = loadedAppNotesSettings
    refreshAppNotesPanelState()
    pointerState.settings = loadedPointerSettings
    pointerState.hasKey = !dryRun && KeychainStore.has(account: PilotPointerSettings.dexterKeyAccount)
    workflowState.workflows = loadedWorkflows
    telemetryState.settings = loadedTelemetrySettings
    refreshTelemetryPanelState()
    refreshVoicePanelState(app)
    agentState.companionName = loadedProfile.effectiveBrandName

    if !dryRun {
        let waker = tool.waker
        // Enqueued on DispatchQueue.main right after bindCompanionToOverlay for strict FIFO ordering.
        DispatchQueue.main.async {
            let (playgroundAvailable, previewURI) = MainActor.assumeIsolated {
                (
                    CompanionAppKit.isImagePlaygroundAvailable(dryRun: dryRun),
                    CompanionPreviewRenderer.renderPreviewDataURI(
                        profile: loadedProfile,
                        avatarImage: loadedAvatar
                    )
                )
            }
            waker.later { app in
                companionState.imagePlaygroundAvailable = playgroundAvailable
                if !playgroundAvailable && companionState.settings.engine == .applePlayground {
                    companionState.settings.engine = .living
                }
                if companionState.activeProfile == loadedProfile {
                    companionState.activePreviewDataURI = previewURI
                }
                show(app, island)
            }
        }
    }

    // What was picked last time: the mode, the app and the model.
    let saved = AgentSettings.load { key in try? app.value(key).stringValue }
    agentState.mode = saved.mode
    agentState.targetApp = saved.targetApp
    agentState.model = saved.model
    refreshDeciderPanelState()
    let prefs = loadPreferences(app)
    DispatchQueue.main.async { voice?.language = prefs.transcriptionLanguage }
    let kept = PilotRoutines.decode(try? app.value(PilotRoutines.storageKey).stringValue)
    let detectedSpeaker = voiceState.speakerExecutablePath
    let fastlaneConfigPath = fastlaneSettingsStore.fileURL.path
    let workflowConfigPath = workflowStore.fileURL.path
    withAgent { runner in
        runner.setCompanion(loadedProfile, celebrateIfVisible: false)
        runner.setDeciderSettings(loadedDeciderSettings)
        runner.setVoiceSettings(loadedVoiceSettings, speakerExecutablePath: detectedSpeaker)
        runner.setFastLaneSettings(loadedFastLaneSettings, configPath: fastlaneConfigPath)
        runner.setAppNotesSettings(loadedAppNotesSettings)
        runner.setPointerSettings(loadedPointerSettings)
        runner.setWorkflowConfigPath(workflowConfigPath)
        runner.setTelemetrySettings(loadedTelemetrySettings)
        runner.setPreferences(prefs)
        runner.setRoutines(kept)
        runner.routinesChanged = { list in remember(app, PilotRoutines.storageKey, PilotRoutines.encode(list)) }
        runner.setMode(saved.mode)
        runner.setTargetApp(saved.targetApp)
        runner.setModel(saved.model)
    }
    show(app, island)
    refreshModels(includeAgy: true)
    if loadedImageSettings.engine.supportsModelListing {
        refreshCompanionImageModels(for: loadedImageSettings.engine, baseURL: loadedImageSettings.baseURL)
    }
}

// Permissions can change while Pilot runs; read them again now and then.
tool.every(seconds: 30) { app in
    let before = pilot.readiness
    pilot.refresh()
    if pilot.readiness != before { show(app, island) }
}

if dryRun {
    tool.run()
} else {
    DispatchQueue.main.async {
        let runner = AgentRunner(brainPath: brainPath)
        let waker = tool.waker
        runner.companionIntentHandler = { intent in
            switch intent {
            case .none:
                return false
            case .reset:
                waker.later { app in resetCompanion(app) }
                return true
            case .customize(let prompt):
                waker.later { app in
                    startCompanionDraft(app, prompt: prompt, engine: companionState.settings.engine, variation: 0)
                }
                return true
            }
        }
        runner.changed = {
            let snapshot = runner.state
            waker.later { app in
                // The model lists and the provider picked are the panel's own.
                var next = snapshot
                next.modelLists = agentState.modelLists
                next.providerPick = agentState.providerPick
                next.chatgptLogin = agentState.chatgptLogin
                next.localPull = agentState.localPull
                agentState = next
                noticeConfirm(app, snapshot.confirm)
                show(app, island)
            }
        }
        agent = runner
        let folder = URL(fileURLWithPath: brainPath).deletingLastPathComponent().deletingLastPathComponent()
        let talker = PilotVoice(
            dataFolder: URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true),
            bundleRoot: folder.appendingPathComponent("voice", isDirectory: true))
        talker.changed = { phase, error in runner.setVoice(phase, error: error) }
        talker.heard = { text, pointer in runner.heardSpeech(text, pointer: pointer) }
        talker.language = runner.preferences.transcriptionLanguage
        voice = talker
        let snapshot = runner.state
        waker.later { app in
            if !didStart {
                var next = snapshot
                next.modelLists = agentState.modelLists
                next.providerPick = agentState.providerPick
                next.chatgptLogin = agentState.chatgptLogin
                next.localPull = agentState.localPull
                if next.companionName == nil, let existing = agentState.companionName {
                    next.companionName = existing
                }
                agentState = next
            } else if agentState.model == snapshot.model {
                agentState.hasKey = snapshot.hasKey
            }
            show(app, island)
        }
    }
    let link = Thread {
        let code = tool.serve()
        AccessibilityCleanup.finish()
        exit(code)
    }
    link.name = "vitruvian-pilot.link"
    link.stackSize = 8 << 20
    link.start()
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    app.run()
}
