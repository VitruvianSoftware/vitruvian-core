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
import Foundation
import PilotToolCore
import VitruvianToolKit
import VitruvianToolProtocol

// Freefall's client names itself in what a person sees or hears through
// Brand.name (patch 001): Pilot's own name, set before anything reads it.
setenv("FREEFALL_BRAND_NAME", "Vitruvian Pilot", 1)
// Screenshots keep enough detail on a wide screen (patch 002).
PilotCapture.apply()
// Drive clicks land even when another app is in front (patch 003).
PilotClicks.apply()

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

/// Shows what Pilot knows now: the island page and the closed island's mark.
func show(_ app: App, _ island: Panel) {
    _ = island.render(pilot.islandPage(agent: agentState, composer: app.supports(.composer)))
    let status = pilot.islandStatus()
    // While a task runs, the closed island says what Pilot is doing.
    let activity: UIText? = agentState.busy ? .plain(agentState.label.isEmpty ? "Working" : agentState.label) : nil
    do {
        try app.status(status.state, text: .plain(status.text), activity: activity)
    } catch {
        app.log("no status: \(error)")
    }
}

let island = tool.panel(PilotTool.islandPanel, onOpen: { app, _ in
    pilot.refresh()
    refreshModels(includeAgy: false)
    return pilot.islandPage(agent: agentState, composer: app.supports(.composer))
}, onEvent: { app, panel, event in
    switch event.block {
    case "checkScreen"?: startScreen(app, panel)
    case "showOverlay"?: startOverlay(app, panel)
    case AgentBlocks.task?:
        guard event.kind == .submit, let text = event.text else { return .keep }
        withAgent { $0.run(text) }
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
            return .page(pilot.islandPage(agent: agentState, composer: app.supports(.composer)))
        }
        let on = agentState.live.on
        withAgent { on ? $0.stopLive() : $0.startLive() }
    case AgentBlocks.liveKey?:
        guard event.kind == .submit, let key = event.text else { return .keep }
        withAgent { $0.saveLiveKey(key) }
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
    default: return .keep
    }
    return .page(pilot.islandPage(agent: agentState, composer: app.supports(.composer)))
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
    DispatchQueue.main.async { voice?.language = prefs.transcriptionLanguage }
    withAgent { $0.setPreferences(prefs) }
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
        let chunk = String(decoding: handle.availableData, as: UTF8.self)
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
    // What was picked last time: the mode, the app and the model.
    let saved = AgentSettings.load { key in try? app.value(key).stringValue }
    agentState.mode = saved.mode
    agentState.targetApp = saved.targetApp
    agentState.model = saved.model
    let prefs = loadPreferences(app)
    DispatchQueue.main.async { voice?.language = prefs.transcriptionLanguage }
    let kept = PilotRoutines.decode(try? app.value(PilotRoutines.storageKey).stringValue)
    withAgent { runner in
        runner.setPreferences(prefs)
        runner.setRoutines(kept)
        runner.routinesChanged = { list in remember(app, PilotRoutines.storageKey, PilotRoutines.encode(list)) }
        runner.setMode(saved.mode)
        runner.setTargetApp(saved.targetApp)
        runner.setModel(saved.model)
    }
    show(app, island)
    refreshModels(includeAgy: true)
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
        talker.heard = { text in runner.heardSpeech(text) }
        talker.language = runner.preferences.transcriptionLanguage
        voice = talker
        let snapshot = runner.state
        waker.later { app in
            agentState = snapshot
            show(app, island)
        }
    }
    let link = Thread { exit(tool.serve()) }
    link.name = "vitruvian-pilot.link"
    link.stackSize = 8 << 20
    link.start()
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    app.run()
}
