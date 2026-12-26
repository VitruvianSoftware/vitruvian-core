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

import FreefallClient
import FreefallCore
import Foundation
import PilotToolCore
import VitruvianToolProtocol
import XCTest

/// Pilot's agent against the real Rust brain (`PILOT_BRAIN` points at it):
/// the self-test runs the scripted Demo model in dry-run with blank frames,
/// as Freefall's app `--self-test` does, so it needs no permission.
final class AgentRunnerTests: XCTestCase {
    private func brainPath() throws -> String {
        let env = ProcessInfo.processInfo.environment
        guard let rel = env["PILOT_BRAIN"] else { throw XCTSkip("PILOT_BRAIN is not set") }
        let base = env["TEST_SRCDIR"].map { "\($0)/_main/" } ?? ""
        return FileManager.default.fileExists(atPath: base + rel) ? base + rel : rel
    }

    func testATaskRunsThroughTheBrainAndIsDone() throws {
        KeychainStore.service = "dev.vitruvian.pilot.test.\(UUID().uuidString)"
        let logs = FileManager.default.temporaryDirectory.appendingPathComponent("pilot-logs-\(UUID().uuidString)")
        let runner = AgentRunner(brainPath: try brainPath(), logs: logs)
        runner.selfTest = true
        let done = expectation(description: "the task is done")
        var seen: [String] = []
        var fulfilled = false
        runner.changed = {
            for t in runner.state.history where !seen.contains(t.state) { seen.append(t.state) }
            // More updates follow "done" (Listening, the session's tail);
            // on a slower machine they come before wait() returns.
            if runner.state.history.first?.state == "done", !fulfilled {
                fulfilled = true
                done.fulfill()
            }
        }
        runner.run("show me a dry run")
        wait(for: [done], timeout: 30)
        XCTAssertEqual(runner.state.phase, .ready)
        XCTAssertEqual(runner.state.history.first?.title, "show me a dry run")
        XCTAssertTrue(seen.contains("active"), "\(seen)")
        XCTAssertEqual(runner.state.said, "This is a dry run. I plan every click and key, and post nothing.")
        // The Demo model's three planned lines, shown and not sent.
        XCTAssertEqual(runner.state.steps.count, 3, "\(runner.state.steps)")
        XCTAssertTrue(runner.state.steps.allSatisfy { $0.hasPrefix("Would: ") }, "\(runner.state.steps)")
        XCTAssertTrue(runner.state.steps.last?.contains("hello from Freefall") == true, "\(runner.state.steps)")
        // The session log has the run, line by line.
        let log = (try? String(contentsOf: runner.sessionLogURL, encoding: .utf8)) ?? ""
        for want in ["session dry-run", "label Thinking", "step ", "via dry-run", "say: This is a dry run", " done: show me a dry run"] {
            XCTAssertTrue(log.contains(want), "no \"\(want)\" in:\n\(log)")
        }
        runner.changed = {}
        runner.shutdown()
    }

    func testBackgroundWithTheWholeScreenIsRefused() {
        // No brain starts and nothing is sent: the task never leaves the panel.
        let runner = AgentRunner(brainPath: "/nonexistent/pilot-brain")
        runner.setMode(.background)
        runner.run("type hello")
        XCTAssertEqual(runner.state.error, AgentRunner.backgroundNeedsApp)
        XCTAssertNil(runner.state.pending)
        XCTAssertTrue(runner.state.history.isEmpty)
        XCTAssertEqual(runner.state.phase, .idle)
        // A running app (this test's own process), so nothing is opened.
        let me = try! XCTUnwrap(NSRunningApplication.current.localizedName)
        runner.setTargetApp(me)
        runner.run("type hello")
        XCTAssertNotEqual(runner.state.error, AgentRunner.backgroundNeedsApp, "with an app picked it starts")
        XCTAssertNil(runner.state.opening)
    }

    func testAModelPickedWhileATaskRunsIsUsedWhenItEnds() throws {
        let runner = AgentRunner(brainPath: "/nonexistent/pilot-brain")
        XCTAssertTrue(runner.setModel("ollama:gemma4:26b"))
        XCTAssertFalse(runner.state.modelAfterTask, "nothing running: it applies at once")

        // A task runs (the model, or the check that it worked): the pick
        // waits for it instead of cutting it off.
        runner.taskUpdated(AgentTask(id: "1", title: "open notes", state: "active"))
        XCTAssertTrue(runner.state.busy)
        XCTAssertTrue(runner.setModel("agy:gemini-helium-medium"))
        XCTAssertEqual(runner.state.model, "agy:gemini-helium-medium", "shown at once")
        XCTAssertTrue(runner.state.modelAfterTask)

        func page() throws -> String {
            let tree = PilotTool(runner: DryRunChecks()).islandPage(agent: runner.state, composer: true)
            return String(decoding: try JSONEncoder().encode(tree), as: UTF8.self)
        }
        let busy = try page()
        XCTAssertTrue(busy.contains("switches to agy:gemini-helium-medium when this task ends"))
        let tree = PilotTool(runner: DryRunChecks()).islandPage(agent: runner.state, composer: true)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(tree)) as? [String: Any])
        let blocks = (json["blocks"] as? [[String: Any]]) ?? []
        let picker = try XCTUnwrap(blocks.first { $0["id"] as? String == AgentBlocks.provider }, "\(blocks.map { $0["id"] ?? "" })")
        XCTAssertNotEqual(picker["enabled"] as? Bool, false, "the Provider picker stays usable while the task runs")

        runner.taskUpdated(AgentTask(id: "1", title: "open notes", state: "done"))
        XCTAssertFalse(runner.state.busy)
        XCTAssertFalse(runner.state.modelAfterTask, "the task ended: the brain restarts with the new model")
        XCTAssertFalse(try page().contains("when this task ends"))
    }

    func testAPickedAppThatIsNeitherRunningNorInstalledIsNamed() {
        let runner = AgentRunner(brainPath: "/nonexistent/pilot-brain")
        let app = "An App That Is Not Installed 7f3a"
        runner.setTargetApp(app)
        runner.run("type hello")
        XCTAssertEqual(runner.state.error,
                       "\(app) is not open, and Pilot could not find it to open it. Open it, or pick another app.")
        XCTAssertNil(runner.state.pending)
        XCTAssertNil(runner.state.opening)
        XCTAssertEqual(runner.state.phase, .idle, "no brain starts")
    }

    func testTheAppPickerListsRunningAppsFirstThenOnesItCanOpen() {
        let c = AgentApps.choices(running: ["notes", "Mail", "Finder"], installed: ["Mail", "TextEdit", "calculator", "Zed"],
                                  keeping: "Gone App")
        // The current choice first, running apps by name, then the rest in
        // the order given (most recently used first).
        XCTAssertEqual(c.map(\.title), ["Gone App (not open)", "Finder", "Mail", "notes", "TextEdit (not open)",
                                        "calculator (not open)", "Zed (not open)"])
        XCTAssertEqual(c.map(\.name).filter { $0 == "Mail" }.count, 1, "a running app is listed once")
        XCTAssertEqual(AgentApps.choices(running: ["A", "B"], installed: ["C"], keeping: nil, limit: 2).map(\.name), ["A", "B"])
        XCTAssertEqual(AgentApps.choices(running: ["A"], installed: [], keeping: "A").map(\.title), ["A"])
        // Atrium shows at most 64 options, Whole screen being one.
        let many = AgentApps.choices(running: (0..<40).map { "R\($0)" }, installed: (0..<200).map { "I\($0)" }, keeping: "K")
        XCTAssertEqual(many.count, AgentApps.maxChoices)
        XCTAssertEqual(AgentApps.maxChoices + 1, 64)
        XCTAssertEqual(many.first?.name, "K", "the current choice is never cut")
    }

    func testInstalledAppsAreTheTopLevelBundlesAndTheFirstFolderWins() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("pilot-apps-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: root) }
        let one = root.appendingPathComponent("one"), two = root.appendingPathComponent("two")
        for dir in ["one/Notes.app", "one/Sub/Deep.app", "one/.Hidden.app", "two/Notes.app", "two/Zed.app"] {
            try fm.createDirectory(at: root.appendingPathComponent(dir), withIntermediateDirectories: true)
        }
        try Data().write(to: one.appendingPathComponent("readme.txt"))
        let found = AgentApps.installed(in: [one, two, root.appendingPathComponent("missing")])
        XCTAssertEqual(Set(found.keys), ["Notes", "Zed"])
        XCTAssertEqual(found["Notes"]?.deletingLastPathComponent().lastPathComponent, "one")
    }

    func testWholeScreenSaysWhyToPickAnApp() {
        XCTAssertEqual(AgentState.wholeScreenHint(.background), "Background needs an app: pick the one Pilot works in.")
        for mode in [AgentMode.dryRun, .guide, .drive] {
            XCTAssertTrue(AgentState.wholeScreenHint(mode).hasPrefix("Pick an app:"), "\(mode)")
        }
    }

    func testABrainThatCannotStartIsReported() {
        let runner = AgentRunner(brainPath: "/nonexistent/pilot-brain")
        runner.run("anything")
        guard case .failed(let why) = runner.state.phase else {
            return XCTFail("\(runner.state.phase)")
        }
        XCTAssertTrue(why.contains("could not start its brain"), why)
        XCTAssertEqual(runner.state.history.first?.state, "stopped")
    }

    func testOnlyDriveStopsOnTheUsersInput() {
        let url = URL(string: "ws://127.0.0.1:1/v1/session")!
        func config(_ m: AgentMode) -> SessionConfig {
            AgentRunner.sessionConfig(url, token: "t", mode: m, selfTest: false)
        }
        XCTAssertFalse(config(.dryRun).interruptsOnInput, "typing after Run stopped a dry run")
        XCTAssertFalse(config(.background).interruptsOnInput)
        XCTAssertTrue(config(.drive).interruptsOnInput, "Drive must stop when the user takes over")
        XCTAssertTrue(config(.drive).driveConsent)
        XCTAssertFalse(config(.dryRun).driveConsent)
        // Guide never acts: no consent, and your own typing never stops it.
        XCTAssertEqual(config(.guide).mode, .guide)
        XCTAssertFalse(config(.guide).driveConsent)
        XCTAssertFalse(config(.guide).interruptsOnInput)
        XCTAssertEqual(AgentMode.allCases.map(\.rawValue), ["dry-run", "guide", "background", "drive"],
                       "the modes as Freefall names them on the wire, safest first")
        // An app picked: only its windows are captured, and input is aimed at it.
        let picked = AgentRunner.sessionConfig(url, token: "t", mode: .background, selfTest: false, targetApp: "TextEdit")
        XCTAssertEqual(picked.targetApp, "TextEdit")
        XCTAssertEqual(picked.captureMode, .app)
        XCTAssertEqual(config(.background).captureMode, .screen)
        XCTAssertNil(config(.background).targetApp)
    }

    func testStepsSayWhatRanAndKeepTheLastTwenty() {
        var s = AgentState()
        s.record(line: "say \"hi\"", via: "noop", ok: true, error: nil)
        s.record(line: "click 1 2", via: "dry-run", ok: true, error: nil)
        s.record(line: "done \"ok\"", via: "noop", ok: true, error: nil)
        s.record(line: "press cmd+n", via: "pid-events", ok: true, error: nil)
        s.record(line: "open \"Notez\"", via: "noop", ok: false, error: "open_not_found")
        // Guide's answer shows as what Pilot said; what it drew is a step.
        s.record(line: "answer \"1. Click File\"", via: "overlay", ok: true, error: nil)
        s.record(line: "box 0 0 30 10 \"menu\"", via: "overlay", ok: true, error: nil)
        XCTAssertEqual(s.steps, ["Would: click 1 2", "press cmd+n", "open \"Notez\": open_not_found",
                                 "box 0 0 30 10 \"menu\""])
        for i in 0..<30 { s.record(line: "move \(i) 0", via: "dry-run", ok: true, error: nil) }
        XCTAssertEqual(s.steps.count, AgentState.maxSteps)
        XCTAssertEqual(s.steps.last, "Would: move 29 0")
    }

    func testConfirmationsReachThePanelAndItsAnswerGoesBack() {
        let model = BuddyModel()
        var shown: [AgentConfirm?] = []
        let changed = expectation(description: "the panel heard of it")
        changed.expectedFulfillmentCount = 2
        let bridge = ConfirmBridge(model: model) { c in shown.append(c); changed.fulfill() }
        var replies: [(String, Bool)] = []
        model.onConfirm = { id, ok in replies.append((id, ok)) }
        model.requestConfirm(id: "cf_1", summary: "Type \"hello\"", countdown: 10)
        XCTAssertFalse(bridge.answer("cf_other", approved: true), "a stale id must not answer")
        Thread.sleep(forTimeInterval: BuddyModel.approveSettle + 0.1)
        XCTAssertTrue(bridge.answer("cf_1", approved: true))
        wait(for: [changed], timeout: 5)
        XCTAssertEqual(shown, [AgentConfirm(id: "cf_1", summary: "Type \"hello\""), nil])
        XCTAssertEqual(replies.map { $0.0 }, ["cf_1"])
        XCTAssertEqual(replies.map { $0.1 }, [true])
    }

    func testAnswersNameTheConfirmationTheyAnswer() {
        XCTAssertEqual(AgentBlocks.allow("cf_9"), "allow.cf_9")
        XCTAssertEqual(AgentBlocks.answer("allow.cf_9")?.0, true)
        XCTAssertEqual(AgentBlocks.answer("deny.cf_9")?.0, false)
        XCTAssertEqual(AgentBlocks.answer("deny.cf_9")?.1, "cf_9")
        XCTAssertNil(AgentBlocks.answer("stop"))
        XCTAssertNil(AgentBlocks.answer("allow"), "an answer with no id answers nothing")
    }

    func testEveryPagePilotDrawsIsOneTheAppAccepts() throws {
        // A page the app refuses is not drawn at all: one bad block id hid
        // the Allow button in Atrium. Round-trip each page through the
        // protocol's own decoder, which applies the app's rules.
        var s = AgentState()
        s.mode = .background
        s.history = [AgentTask(id: "1", title: "type hello", state: "active", note: nil)]
        s.steps = ["open \"TextEdit\"", "Would: press cmd+n"]
        s.said = "On it."
        s.targetApp = "An App That Is Not Running"
        s.confirm = AgentConfirm(id: "6ad290c3d9dadacf54ae6027eeb1ba43", summary: "type \"hello\" (the focused element is unknown)")
        var listening = s
        listening.voice = .listening
        var transcribing = s
        transcribing.voice = .transcribing
        var heard = AgentState()
        heard.heard = "open a new note in Notes"
        var guide = AgentState()
        guide.mode = .guide
        guide.opening = "Notes"
        guide.said = "1. Click **File**\n2. Click **New Note**"
        var agy = AgentState()
        agy.model = "agy:gemini-helium-medium"
        agy.modelLists = ["agy": ProviderModels(models: ["gemini-4-neon-high", "gemini-helium-medium"]),
                          "omlx": ProviderModels(models: [], problem: "not running")]
        var other = agy
        other.providerPick = .other
        var waiting = AgentState()
        waiting.providerPick = .omlx
        var cloud = AgentState()
        cloud.model = "anthropic:claude-opus-5-5"
        var code = AgentState()
        code.model = "claude-code:claude-sonnet-5-5"
        code.modelLists = ["claude-code": ProviderModels(models: PilotModels.claudeCodeModels),
                           "copilot": ProviderModels(models: [], problem: "not installed")]
        for (state, composer) in [(AgentState(), true), (s, true), (s, false), (listening, true), (transcribing, true), (heard, true),
                                  (guide, true), (agy, true), (other, false), (waiting, true), (cloud, true), (code, true)] {
            let tree = PilotTool(runner: DryRunChecks()).islandPage(agent: state, composer: composer)
            let data = try JSONEncoder().encode(tree)
            XCTAssertNoThrow(try JSONDecoder().decode(UITree.self, from: data), String(decoding: data, as: UTF8.self))
        }
    }

    func testBringingForwardAnAppThatIsNotRunningSaysSo() {
        XCTAssertFalse(AgentRunner.bringForward("An App That Is Not Running 4b1c"))
    }

    func testSettingsComeBackAndBadOnesKeepTheirDefaults() {
        let saved = ["mode": "background", "targetApp": "TextEdit", "model": "anthropic:claude-sonnet-5-5"]
        XCTAssertEqual(AgentSettings.load { saved[$0] },
                       AgentSettings(mode: .background, targetApp: "TextEdit", model: "anthropic:claude-sonnet-5-5"))
        XCTAssertEqual(AgentSettings.load { _ in nil }, AgentSettings())
        let guide = ["mode": "guide"]
        XCTAssertEqual(AgentSettings.load { guide[$0] }.mode, .guide)
        let bad = ["mode": "teleport", "targetApp": "", "model": "no colon"]
        XCTAssertEqual(AgentSettings.load { bad[$0] }, AgentSettings())
        // The manifest declares each key, untitled (never shown).
        XCTAssertEqual(AgentSettings.modeKey, "mode")
        XCTAssertEqual(AgentSettings.appKey, "targetApp")
        XCTAssertEqual(AgentSettings.modelKey, "model")
    }

    func testTheCompanionSaysPilotsNameNotFreefalls() {
        // Patch 001: FREEFALL_BRAND_NAME (set for this test target) names the
        // client in what a person sees or hears.
        XCTAssertEqual(Brand.name, "Pilot Under Test")
        let shown = [
            ScreenCapturer.needsAccessibility,
            ClientSession.unverifiedBrain,
            SecureFieldMask.Hold.focusedUnknown.overlayText,
            SecureFieldMask.Hold.webFieldUnknown.overlayText,
            SecureFieldMask.Hold.webPageHidden.overlayText,
        ]
        for text in shown {
            XCTAssertTrue(text.contains("Pilot Under Test"), text)
            XCTAssertFalse(text.contains("Freefall"), text)
        }
    }

    func testWideScreensKeepTheirShortEdgeAndOthersAreAsUpstream() {
        func size(_ w: Double, _ h: Double, _ scale: Double = 1, short: Int = PilotCapture.minShortEdge,
                  long: Int = PilotCapture.maxLongEdge) -> [Int] {
            let (a, b) = Mapping.frameSize(widthPt: w, heightPt: h, scale: scale, maxEdge: 1280,
                                           minShortEdge: short, maxLongEdge: long)
            return [a, b]
        }
        // Upstream (patch 002 off): the long edge is capped at 1280.
        XCTAssertEqual(size(7680, 2160, short: 0, long: 0), [1280, 360])
        // A 32:9 screen keeps 720 pixels on its short edge.
        XCTAssertEqual(size(7680, 2160), [2560, 720])
        // 16:9 is as upstream, in points or Retina pixels.
        XCTAssertEqual(size(2560, 1440), [1280, 720])
        XCTAssertEqual(size(1512, 982, 2), [1280, 831])
        // Wider still: the long edge stops at 2560.
        XCTAssertEqual(size(10000, 1000), [2560, 256])
        // Portrait: the short edge is the width.
        XCTAssertEqual(size(1080, 1920), [720, 1280])
        // Small areas are never enlarged.
        XCTAssertEqual(size(800, 200), [800, 200])
    }

    func testPilotTurnsPatch002OnForEveryCapture() {
        let before = (getenv("FREEFALL_FRAME_MIN_SHORT_EDGE").map { String(cString: $0) },
                      getenv("FREEFALL_FRAME_MAX_LONG_EDGE").map { String(cString: $0) })
        defer {
            for (k, v) in [("FREEFALL_FRAME_MIN_SHORT_EDGE", before.0), ("FREEFALL_FRAME_MAX_LONG_EDGE", before.1)] {
                if let v { setenv(k, v, 1) } else { unsetenv(k) }
            }
        }
        unsetenv("FREEFALL_FRAME_MIN_SHORT_EDGE")
        unsetenv("FREEFALL_FRAME_MAX_LONG_EDGE")
        XCTAssertEqual(CaptureOptions().minShortEdge, 0, "unset, upstream's sizing")
        PilotCapture.apply()
        let o = CaptureOptions()
        XCTAssertEqual([o.maxEdge, o.minShortEdge, o.maxLongEdge], [1280, 720, 2560])
        XCTAssertEqual(Mapping.envEdge("FREEFALL_FRAME_MIN_SHORT_EDGE"), 720)
        setenv("FREEFALL_FRAME_MIN_SHORT_EDGE", "-5", 1)
        XCTAssertEqual(Mapping.envEdge("FREEFALL_FRAME_MIN_SHORT_EDGE"), 0, "nonsense is upstream's sizing")
    }

    func testADriveClickBringsTheAppUnderItForwardFirst() {
        func row(_ pid: Int32, _ x: Double, _ y: Double, _ w: Double, _ h: Double, layer: Int = 0, alpha: Double = 1,
                 number: Int = 0) -> [String: Any] {
            [kCGWindowOwnerPID as String: NSNumber(value: pid), kCGWindowLayer as String: NSNumber(value: layer),
             kCGWindowAlpha as String: NSNumber(value: alpha), kCGWindowNumber as String: NSNumber(value: number),
             kCGWindowBounds as String: ["X": CGFloat(x), "Y": CGFloat(y), "Width": CGFloat(w), "Height": CGFloat(h)]]
        }
        let own: pid_t = 1
        // Front to back: Atrium's island (a panel), Claude over the middle,
        // Chrome under it all.
        let rows = [row(50, 3000, 0, 1600, 300, layer: 25), row(1, 0, 0, 7680, 2160, number: 9),
                    row(20, 1900, 0, 2000, 2160), row(30, 0, 0, 3840, 2160), row(40, 0, 0, 10, 10, alpha: 0)]
        let owner = { (x: Double, y: Double) in
            Executor.clickOwner(rows, at: (x, y), own: own, ownClickThrough: [9])
        }
        XCTAssertEqual(owner(980, 690), 30, "the video: Chrome, under Pilot's click-through overlay")
        XCTAssertEqual(owner(2534, 499), 20, "Claude covers the middle")
        XCTAssertNil(owner(3100, 100), "a panel on top: nothing to bring forward")
        XCTAssertNil(owner(9000, 100), "no window there")
        XCTAssertNil(Executor.clickOwner([row(1, 0, 0, 100, 100, number: 3)], at: (5, 5), own: own, ownClickThrough: []),
                     "Freefall's own window that takes clicks")

        let ex = Executor(mode: .drive)
        // The executor's own windows are this process's: none in the list.
        ex.windowRows = { rows.filter { ($0[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value != own } }
        ex.frontmostWait = 0.05
        var front: pid_t = 20
        var activated: [pid_t] = []
        ex.frontmostPID = { front }
        ex.bringForward = { pid in activated.append(pid); front = pid }
        let click = [OSEvent(.mouseMove, x: 980, y: 690), OSEvent(.mouseDown, x: 980, y: 690), OSEvent(.mouseUp, x: 980, y: 690)]
        ex.activateBeforeClick = false
        ex.bringClickedAppForward(click)
        XCTAssertEqual(activated, [], "off, as upstream")
        ex.activateBeforeClick = true
        ex.bringClickedAppForward([OSEvent(.mouseMove, x: 980, y: 690)])
        XCTAssertEqual(activated, [], "a move is not a click")
        ex.bringClickedAppForward(click)
        XCTAssertEqual(activated, [30], "Chrome comes forward before the click")
        ex.bringClickedAppForward(click)
        XCTAssertEqual(activated, [30], "already in front: nothing to do")
    }

    func testADriveClickIsPostedOnlyAfterItsAppCameForward() {
        let poster = RecordingPoster()
        let ex = Executor(mode: .drive, poster: poster)
        ex.activateBeforeClick = true
        ex.frontmostWait = 0.05
        ex.windowRows = {
            [[kCGWindowOwnerPID as String: NSNumber(value: 30), kCGWindowLayer as String: NSNumber(value: 0),
              kCGWindowBounds as String: ["X": CGFloat(0), "Y": CGFloat(0), "Width": CGFloat(3840), "Height": CGFloat(2160)]]]
        }
        var front: pid_t = 20
        var postedBeforeActivation: Int?
        ex.frontmostPID = { front }
        ex.bringForward = { pid in postedBeforeActivation = poster.log.count; front = pid }
        let screen = DisplayGeometry(id: 1, x: 0, y: 0, widthPt: 7680, heightPt: 2160, scale: 1)
        let out = ex.execute(.click(x: 980, y: 690, button: .left, count: 1),
                             mapping: Mapping(shotW: 7680, shotH: 2160, display: screen))
        XCTAssertTrue(out.ok, "\(out.error ?? "")")
        XCTAssertEqual(front, 30, "the app under the click came forward")
        XCTAssertEqual(postedBeforeActivation, 0, "before any event of the click was posted")
        XCTAssertTrue(poster.log.contains { $0.0.kind == .mouseDown }, "and the click was posted")
    }

    func testPilotTurnsPatch003On() {
        let before = getenv("FREEFALL_ACTIVATE_BEFORE_CLICK").map { String(cString: $0) }
        defer { if let before { setenv("FREEFALL_ACTIVATE_BEFORE_CLICK", before, 1) } else { unsetenv("FREEFALL_ACTIVATE_BEFORE_CLICK") } }
        unsetenv("FREEFALL_ACTIVATE_BEFORE_CLICK")
        XCTAssertFalse(Executor(mode: .drive).activateBeforeClick, "unset, as upstream")
        PilotClicks.apply()
        XCTAssertTrue(Executor(mode: .drive).activateBeforeClick)
    }

    func testASpecNamesItsProviderAndModel() {
        XCTAssertEqual(ModelProvider.of("ollama:gemma4:26b"), .ollama)
        XCTAssertEqual(ModelProvider.model("ollama:gemma4:26b"), "gemma4:26b")
        XCTAssertEqual(ModelProvider.of("agy:gemini-helium-medium"), .agy)
        XCTAssertEqual(ModelProvider.of(" OMLX :m"), .omlx)
        XCTAssertEqual(ModelProvider.of("claude:claude-opus-5-5"), .anthropic)
        XCTAssertEqual(ModelProvider.of("google:gemini-3.1-flash-lite"), .gemini)
        XCTAssertEqual(ModelProvider.of("deepseek:deepseek-flash"), .other)
        XCTAssertEqual(ModelProvider.of("other:x"), .other)
        XCTAssertEqual(ModelProvider.of("nonsense"), .other)
        var s = AgentState()
        s.model = "agy:gemini-helium-medium"
        XCTAssertEqual(s.provider, .agy)
        s.providerPick = .other
        XCTAssertEqual(s.provider, .other, "Other shows the typed field without changing the model")
    }

    func testClaudeCodeAndCopilotArePickedLikeTheOtherHarnesses() {
        XCTAssertEqual(ModelProvider.of("claude-code:claude-sonnet-5-5"), .claudeCode)
        XCTAssertEqual(ModelProvider.of("copilot:auto"), .copilot)
        XCTAssertEqual(ModelProvider.of("claude:claude-sonnet-5-5"), .anthropic, "claude: stays Anthropic's API")
        XCTAssertTrue(ModelProvider.claudeCode.isHarness && ModelProvider.copilot.isHarness && ModelProvider.agy.isHarness)
        XCTAssertFalse(ModelProvider.anthropic.isHarness)
        XCTAssertNil(AgentModels.keyName(for: "claude-code:claude-sonnet-5-5"), "its own sign-in: no key field")
        XCTAssertNil(AgentModels.keyName(for: "copilot:auto"))
        XCTAssertEqual(AgentModels.brainSpec(for: "claude-code:claude-sonnet-5-5"), "claude-code:claude-sonnet-5-5")
        XCTAssertEqual(AgentModels.decider(for: "copilot:auto"), "structured:copilot:auto")
        let lists = ["claude-code": ProviderModels(models: PilotModels.claudeCodeModels),
                     "copilot": ProviderModels(models: PilotModels.copilotModels)]
        XCTAssertEqual(PilotModels.defaultModel(.claudeCode, lists: lists), "claude-sonnet-5-5")
        XCTAssertEqual(PilotModels.defaultModel(.copilot, lists: lists), "auto")
        XCTAssertNil(PilotModels.defaultModel(.claudeCode, lists: [:]), "not installed: nothing to start on")
        XCTAssertEqual(PilotModels.installed(["/nonexistent/claude"], models: ["m"]), ProviderModels(models: [], problem: "not installed"))
        XCTAssertEqual(PilotModels.installed(["/bin/ls"], models: ["m"]), ProviderModels(models: ["m"]))
        for p in [ModelProvider.claudeCode, .copilot] {
            XCTAssertTrue(AgentState.providerHint(p)?.contains("sandbox") == true, "\(p)")
        }
    }

    func testTheChatGPTPlanIsPickedLikeAHarnessAndSignsInFromThePanel() throws {
        XCTAssertEqual(ModelProvider.of("chatgpt:default"), .chatgpt)
        XCTAssertTrue(ModelProvider.chatgpt.isHarness && ModelProvider.chatgpt.isLive)
        XCTAssertNil(AgentModels.keyName(for: "chatgpt:default"), "its own sign-in: no key field")
        XCTAssertTrue(AgentState.providerHint(.chatgpt)?.contains("sandbox") == true)

        let signedIn = PilotModels.chatgptModels(Data(#"{"signIn":"chatgpt","home":"pilot","models":["gpt-6-luna","default"]}"#.utf8))
        XCTAssertEqual(signedIn, ProviderModels(models: ["default", "gpt-6-luna"]), "default first, once")
        XCTAssertEqual(PilotModels.defaultModel(.chatgpt, lists: ["chatgpt": signedIn]), "default")
        for (json, problem) in [(#"{"signIn":"api-key"}"#, "Codex uses an API key; sign in with ChatGPT"),
                                (#"{"signIn":"signed-out"}"#, "not signed in"),
                                (#"{"signIn":"missing"}"#, "not installed"),
                                (#"{"signIn":"unknown"}"#, "could not tell if Codex is signed in"),
                                ("not json", "could not ask Codex")] {
            XCTAssertEqual(PilotModels.chatgptModels(Data(json.utf8)), ProviderModels(models: [], problem: problem), json)
        }
        XCTAssertNil(PilotModels.defaultModel(.chatgpt, lists: ["chatgpt": ProviderModels(models: [], problem: "not signed in")]))

        // The button: only for an installed Codex that is not on ChatGPT.
        XCTAssertTrue(PilotModels.needsChatGPTSignIn(["chatgpt": ProviderModels(models: [], problem: "not signed in")]))
        XCTAssertFalse(PilotModels.needsChatGPTSignIn(["chatgpt": ProviderModels(models: [], problem: "not installed")]))
        XCTAssertFalse(PilotModels.needsChatGPTSignIn(["chatgpt": signedIn]))
        XCTAssertFalse(PilotModels.needsChatGPTSignIn([:]), "not read yet")

        // Only OpenAI's own sign-in page is ever offered.
        let line = "navigate to this URL to authenticate: https://auth.openai.com/oauth/authorize?client_id=x&state=y."
        XCTAssertEqual(PilotModels.signInLink(in: line)?.host, "auth.openai.com")
        XCTAssertNil(PilotModels.signInLink(in: "https://auth.openai.com.evil.example/oauth"))
        XCTAssertNil(PilotModels.signInLink(in: "http://auth.openai.com/oauth"))
        XCTAssertNil(PilotModels.signInLink(in: "https://user@auth.openai.com/oauth"))
        XCTAssertNil(PilotModels.signInLink(in: "https://auth.openai.com:8443/oauth"))
        XCTAssertNil(PilotModels.signInLink(in: "Starting local login server on http://localhost:1455."))

        func page(_ s: AgentState) throws -> String {
            let tree = PilotTool(runner: DryRunChecks()).islandPage(agent: s, composer: true)
            let data = try JSONEncoder().encode(tree)
            XCTAssertNoThrow(try JSONDecoder().decode(UITree.self, from: data))
            return String(decoding: data, as: UTF8.self)
        }
        var s = AgentState()
        s.providerPick = .chatgpt
        s.modelLists = ["chatgpt": ProviderModels(models: [], problem: "Codex uses an API key; sign in with ChatGPT")]
        XCTAssertTrue(try page(s).contains(AgentBlocks.chatgptSignIn))
        s.chatgptLogin = .waiting(link: URL(string: "https://auth.openai.com/oauth/authorize?x=1"))
        let waiting = try page(s)
        XCTAssertFalse(waiting.contains(AgentBlocks.chatgptSignIn), "no second sign-in while one runs")
        XCTAssertTrue(waiting.contains("auth.openai.com"), "the page's link is offered")
        s.chatgptLogin = .failed("Codex signed in with an API key; pick Sign in with ChatGPT on the page.")
        XCTAssertTrue(try page(s).contains(AgentBlocks.chatgptSignIn), "it can be tried again")
        s.chatgptLogin = .idle
        s.providerPick = nil
        s.model = "chatgpt:default"
        s.modelLists = ["chatgpt": signedIn]
        let ready = try page(s)
        XCTAssertFalse(ready.contains(AgentBlocks.chatgptSignIn))
        XCTAssertTrue(ready.contains("gpt-6-luna"))
        XCTAssertFalse(ChatGPTLogin.idle.running)
        XCTAssertTrue(ChatGPTLogin.waiting(link: nil).running)
    }

    func testLiveIsOffUntilPickedAndSaysWhoHearsYou() throws {
        let off = PilotPreferences()
        XCTAssertNil(off.liveSpec)
        XCTAssertNil(off.brainEnv["FREEFALL_LIVE"])
        var config = SessionConfig()
        off.apply(to: &config)
        XCTAssertFalse(config.speakLive)

        let gemini = PilotPreferences.load(bool: { _ in nil }, string: { $0 == "live" ? "gemini-live:gemini-live-1" : nil })
        XCTAssertEqual(gemini.brainEnv["FREEFALL_LIVE"], "gemini-live:gemini-live-1")
        XCTAssertEqual(gemini.liveKeyName, "GEMINI_API_KEY")
        XCTAssertEqual(gemini.liveCompany, "Google")
        gemini.apply(to: &config)
        XCTAssertTrue(config.speakLive, "Live answers in a voice")
        let openai = PilotPreferences.load(bool: { _ in nil }, string: { $0 == "live" ? "openai-realtime:gpt-realtime-2.1" : nil })
        XCTAssertEqual(openai.liveKeyName, "OPENAI_API_KEY")
        XCTAssertNil(PilotPreferences.load(bool: { _ in nil }, string: { $0 == "live" ? "fake:fixture" : nil }).liveSpec,
                     "only the models offered")

        let env = AgentRunner.brainEnvironment(model: "ollama:m", base: ["FREEFALL_LIVE": "fake:fixture"], token: "t",
                                               key: { $0 == "GEMINI_API_KEY" ? "g-key" : nil }, preferences: gemini)
        XCTAssertEqual(env["FREEFALL_LIVE"], "gemini-live:gemini-live-1", "the setting, never an inherited one")
        XCTAssertEqual(env["GEMINI_API_KEY"], "g-key", "Live's key from the Keychain")
        let none = AgentRunner.brainEnvironment(model: "ollama:m", base: ["FREEFALL_LIVE": "fake:fixture"], token: "t",
                                                key: { _ in "x" },
                                                deciderSettings: PilotDeciderSettings(mode: .matchPlanner))
        XCTAssertNil(none["FREEFALL_LIVE"])
        XCTAssertNil(none["GEMINI_API_KEY"], "no key handed over for a Live that is off")

        func page(_ s: AgentState) throws -> String {
            let tree = PilotTool(runner: DryRunChecks()).islandPage(agent: s, composer: true)
            let data = try JSONEncoder().encode(tree)
            XCTAssertNoThrow(try JSONDecoder().decode(UITree.self, from: data))
            return String(decoding: data, as: UTF8.self)
        }
        var s = AgentState()
        XCTAssertFalse(try page(s).contains(AgentBlocks.live), "off: nothing shown")
        s.liveSpec = "gemini-live:gemini-live-1"
        s.liveCompany = "Google"
        let needsKey = try page(s)
        XCTAssertTrue(needsKey.contains(AgentBlocks.liveKey))
        XCTAssertTrue(needsKey.contains("streams your microphone and screen to Google"), "who hears you, always said")
        s.hasLiveKey = true
        XCTAssertTrue(try page(s).contains("Go live"))
        s.live = LiveStatus(on: true)
        XCTAssertTrue(try page(s).contains("End live"))
        s.live = LiveStatus(on: false, error: "no GEMINI_API_KEY")
        XCTAssertTrue(try page(s).contains("Live: no GEMINI_API_KEY"))
    }

    func testALocalModelIsOneClickAndTimingsAreSummed() throws {
        let line = { (s: String) in PilotModels.pullProgress(Data(s.utf8)) }
        XCTAssertEqual(line(#"{"status": "pulling manifest"}"#)?.status, "pulling manifest")
        XCTAssertNil(line(#"{"status": "pulling manifest"}"#)?.fraction)
        XCTAssertEqual(line(#"{"status": "pulling abc", "completed": 50, "total": 200}"#)?.fraction, 0.25)
        XCTAssertEqual(line(#"{"status": "x", "completed": 5, "total": 0}"#)?.fraction, nil, "no total: no fraction")
        XCTAssertEqual(line(#"{"error": "pull model manifest: file does not exist"}"#)?.error, "pull model manifest: file does not exist")
        XCTAssertNil(line("not json"))

        func page(_ s: AgentState) throws -> String {
            let tree = PilotTool(runner: DryRunChecks()).islandPage(agent: s, composer: true)
            let data = try JSONEncoder().encode(tree)
            XCTAssertNoThrow(try JSONDecoder().decode(UITree.self, from: data))
            return String(decoding: data, as: UTF8.self)
        }
        var s = AgentState()
        s.model = "ollama:gemma4:26b"
        s.modelLists = ["ollama": ProviderModels(models: ["gemma4:26b"])]
        XCTAssertTrue(try page(s).contains(AgentBlocks.localPull), "offered when it is not there")
        s.modelLists = ["ollama": ProviderModels(models: ["gemma4:26b", PilotModels.localStarter])]
        XCTAssertFalse(try page(s).contains(AgentBlocks.localPull), "not when it is")
        s.modelLists = ["ollama": ProviderModels(models: [], problem: "not running")]
        XCTAssertTrue(try page(s).contains("Get Ollama"), "Ollama is not running: offer to get it")
        s.modelLists = ["ollama": ProviderModels(models: ["gemma4:26b"])]
        s.localPull = .pulling(status: "pulling", fraction: 0.5)
        let pulling = try page(s)
        XCTAssertFalse(pulling.contains(AgentBlocks.localPull), "no second pull")
        XCTAssertTrue(pulling.contains("Getting \(PilotModels.localStarter)"))

        let r = { (obs: Double, inf: Double?) -> ClockReport in
            try! JSONDecoder().decode(ClockReport.self, from: Data(#"{"cmd_id": "c", "obs": \#(obs)\#(inf.map { ", \"inf\": \($0)" } ?? "")}"#.utf8))
        }
        let list = [r(0.010, 1.0), r(0.020, nil), r(0.030, 3.0)]
        let m = PilotTimings.medians(list)
        XCTAssertEqual(m.first { $0.0 == "Seeing the screen" }?.1, 20)
        XCTAssertEqual(m.first { $0.0 == "Model" }?.1, 2000, "the median of the steps that reported it")
        XCTAssertNil(m.first { $0.0 == "Feedback" }, "a clock no step reported is left out")
        XCTAssertEqual(PilotTimings.keep(r(0.1, nil), in: Array(repeating: r(0.2, nil), count: 60)).count, PilotTimings.kept)
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("clocks-\(UUID().uuidString).jsonl")
        PilotTimings.append(list[0], to: file)
        PilotTimings.append(list[1], to: file)
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8).split(separator: "\n").count, 2)
        s.clocks = list
        XCTAssertTrue(try page(s).contains("median of the last 3 steps"))
    }

    func testRoutinesAreKeptNamedAndShown() throws {
        let plan = try JSONDecoder().decode(RoutinePlan.self, from: Data(
            #"{"request": "search for {1}", "target": "Notes", "steps": [{"action": "press", "role": "AXButton", "label": "Search"}]}"#.utf8))
        let a = NamedRoutine(name: "Search", plan: plan)
        XCTAssertEqual(PilotRoutines.decode(PilotRoutines.encode([a])), [a])
        XCTAssertEqual(PilotRoutines.decode("not json"), [])
        XCTAssertEqual(PilotRoutines.decode(nil), [])
        XCTAssertEqual(PilotRoutines.name("  my\nroutine  "), "my routine")
        XCTAssertNil(PilotRoutines.name("   "))
        XCTAssertEqual(PilotRoutines.name(String(repeating: "a", count: 100))?.count, 64)
        var other = plan
        other.request = "x"
        let b = NamedRoutine(name: "search", plan: other)
        XCTAssertEqual(PilotRoutines.saving(b, in: [a]), [b], "the same name, any case, replaces it")
        let many = (0..<40).map { NamedRoutine(name: "r\($0)", plan: plan) }
        XCTAssertEqual(PilotRoutines.saving(a, in: many).count, PilotRoutines.max)
        XCTAssertEqual(PilotRoutines.saving(a, in: many).last, a, "the newest is kept")

        XCTAssertEqual(AgentBlocks.routineButton(AgentBlocks.routineRun(3))?.0, true)
        XCTAssertEqual(AgentBlocks.routineButton(AgentBlocks.routineDelete(2))?.1, 2)
        XCTAssertNil(AgentBlocks.routineButton("routine.run.x"))
        XCTAssertNil(AgentBlocks.routineButton("allow.1"))

        var s = AgentState()
        s.routineOffer = RoutineOffer(title: "search for cats", plan: plan)
        s.routines = [a]
        let tree = PilotTool(runner: DryRunChecks()).islandPage(agent: s, composer: true)
        let page = String(decoding: try JSONEncoder().encode(tree), as: UTF8.self)
        XCTAssertTrue(page.contains(AgentBlocks.routineName) && page.contains(AgentBlocks.routineDismiss))
        XCTAssertTrue(page.contains(AgentBlocks.routineRun(0)) && page.contains(AgentBlocks.routineDelete(0)))
        XCTAssertNoThrow(try JSONDecoder().decode(UITree.self, from: JSONEncoder().encode(tree)))

        var on = PilotPreferences()
        on.applyProcessEnv()
        XCTAssertEqual(ProcessInfo.processInfo.environment["FREEFALL_ROUTINES"], "1")
        XCTAssertTrue(ClientSession(config: SessionConfig(), overlay: nil).keepsRoutines)
        on.keepRoutines = false
        on.applyProcessEnv()
        XCTAssertFalse(ClientSession(config: SessionConfig(), overlay: nil).keepsRoutines, "unset: as upstream")
        PilotPreferences().applyProcessEnv()

        let memory = PilotPreferences.load(bool: { _ in nil }, string: { $0 == "memory" ? "  I sign 'Best, Sam'\n" : nil })
        XCTAssertEqual(memory.memory, "I sign 'Best, Sam'")
        let long = PilotPreferences.load(bool: { _ in nil }, string: { $0 == "memory" ? String(repeating: "m", count: 3000) : nil })
        XCTAssertEqual(long.memory.count, PilotPreferences.maxMemory)

        let hide = PilotPreferences.load(bool: { _ in nil }, string: { $0 == "hideApps" ? " 1Password, com.tinyspeck.slackmacgap " : nil })
        hide.applyProcessEnv()
        let excluded = ScreenCapturer.excludedApps()
        XCTAssertEqual(excluded, ["1password", "com.tinyspeck.slackmacgap"])
        XCTAssertTrue(ScreenCapturer.isExcluded(bundleID: "com.1password.1password", name: "1Password", in: excluded))
        XCTAssertTrue(ScreenCapturer.isExcluded(bundleID: "com.tinyspeck.slackmacgap", name: "Slack", in: excluded))
        XCTAssertFalse(ScreenCapturer.isExcluded(bundleID: "com.apple.Notes", name: "Notes", in: excluded))
        PilotPreferences().applyProcessEnv()
        XCTAssertEqual(ScreenCapturer.excludedApps(), [], "unset: as upstream")

        XCTAssertNil(PilotPreferences().transcriptionLanguage, "detected unless chosen")
        let spanish = PilotPreferences.load(bool: { _ in nil }, string: { $0 == "speechLanguage" ? "es" : nil })
        XCTAssertEqual(spanish.transcriptionLanguage, "es")
        XCTAssertEqual(spanish.brainEnv["FREEFALL_STT_LANGUAGE"], "es")
        XCTAssertEqual(PilotPreferences().brainEnv["FREEFALL_INSTANT_LANGUAGES"], "1")
        XCTAssertNil(PilotPreferences.load(bool: { _ in nil }, string: { $0 == "speechLanguage" ? "klingon" : nil }).transcriptionLanguage)
        XCTAssertNil(AgentRunner.brainEnvironment(model: "ollama:m", base: ["FREEFALL_STT_LANGUAGE": "fr"], token: "t",
                                                  key: { _ in nil })["FREEFALL_STT_LANGUAGE"])
    }

    func testTheGatewaysArePickedWithTheirOwnKeys() {
        XCTAssertEqual(ModelProvider.of("vercel:google/gemini-3.1-flash-lite"), .vercel)
        XCTAssertEqual(ModelProvider.of("trustedrouter:trustedrouter/auto"), .trustedrouter)
        XCTAssertEqual(ModelProvider.of("azure:my-deployment"), .azure)
        XCTAssertEqual(AgentModels.keyName(for: "vercel:x"), "AI_GATEWAY_API_KEY")
        XCTAssertEqual(AgentModels.keyName(for: "trustedrouter:x"), "TRUSTEDROUTER_API_KEY")
        XCTAssertEqual(AgentModels.keyName(for: "azure:x"), "AZURE_OPENAI_API_KEY")
        XCTAssertTrue(ModelProvider.azure.typesModel && ModelProvider.other.typesModel)
        XCTAssertFalse(ModelProvider.vercel.typesModel)
        XCTAssertNil(PilotModels.defaultModel(.azure, lists: [:]), "a deployment is typed")

        let vercel = Data(#"{"data": [{"id": "alibaba/happywan", "type": "video", "tags": ["vision"]}, {"id": "xai/grok-5", "type": "language", "tags": ["vision", "tool-use"]}, {"id": "openai/gpt-6", "type": "language", "tags": ["vision"]}, {"id": "openai/text-only", "type": "language", "tags": ["tool-use"]}, {"id": "google/gemini-3.1-flash-lite", "type": "language", "tags": ["vision"]}]}"#.utf8)
        XCTAssertEqual(PilotModels.gatewayModels(vercel, first: PilotModels.vercelDefault),
                       ["google/gemini-3.1-flash-lite", "openai/gpt-6", "xai/grok-5"],
                       "the default first, then the big labs; no video or text-only model")
        let router = Data(#"{"data": [{"id": "meta/llama-text", "architecture": {"input_modalities": ["text"]}}, {"id": "qwen/qwen3-vl", "architecture": {"input_modalities": ["text", "image"]}}, {"id": "trustedrouter/auto", "architecture": {"input_modalities": ["text", "image"]}}]}"#.utf8)
        let routed = PilotModels.gatewayModels(router, first: PilotModels.trustedRouterDefault)
        XCTAssertEqual(routed, ["trustedrouter/auto", "qwen/qwen3-vl"])
        XCTAssertEqual(PilotModels.defaultModel(.trustedrouter, lists: ["trustedrouter": ProviderModels(models: routed)]),
                       "trustedrouter/auto")
        XCTAssertEqual(PilotModels.gatewayModels(Data("nope".utf8), first: "x"), [])

        var prefs = PilotPreferences()
        XCTAssertNil(prefs.brainEnv["FREEFALL_AZURE_BASE_URL"])
        prefs = PilotPreferences.load(bool: { _ in nil }, string: { $0 == "azureResource" ? " https://acme.openai.azure.com " : nil })
        XCTAssertEqual(prefs.brainEnv["FREEFALL_AZURE_BASE_URL"], "https://acme.openai.azure.com")
        for bad in ["acme.openai.azure.com", "https://evil.example", "https://a.b.openai.azure.com", "https://.openai.azure.com",
                    "https://acme-longer-name.example.org"] {
            XCTAssertFalse(PilotPreferences.isAzureResource(bad), bad)
        }
        XCTAssertTrue(PilotPreferences.isAzureResource("https://acme-eu.openai.azure.com/openai/v1"))
        XCTAssertEqual(ModelProvider.of("gemini-computer-use:gemini-4-neon"), .geminiComputerUse)
        XCTAssertEqual(AgentModels.keyName(for: "gemini-computer-use:gemini-4-neon"), "GEMINI_API_KEY", "Gemini's own key")
        XCTAssertEqual(PilotModels.defaultModel(.geminiComputerUse, lists: [:]), "gemini-4-neon")
        XCTAssertLessThanOrEqual(ModelProvider.allCases.count, 64)
    }

    func testSettingsReachTheSessionAndTheBrain() throws {
        let off = PilotPreferences()
        XCTAssertTrue(off.confirmations && off.drawingsVisible && off.flyToTargets)
        XCTAssertFalse(off.askEveryAction || off.speakReplies)
        XCTAssertEqual(off.pointer, .standard)

        let saved: [String: Bool] = ["confirmations": false, "askEveryAction": true, "speakReplies": true,
                                     "drawingsVisible": false, "flyToTargets": false]
        let p = PilotPreferences.load(bool: { saved[$0] }, string: { $0 == "pointer" ? "keep-going" : nil })
        XCTAssertEqual(PilotPreferences.load(bool: { _ in nil }, string: { ["memory", "hideApps"].contains($0) ? nil : "nonsense" }), off,
                       "unknown values keep defaults (Memory is free text)")

        var config = SessionConfig()
        p.apply(to: &config)
        XCTAssertFalse(config.confirmations)
        XCTAssertEqual(config.speech, SpeechSettings(enabled: true))
        XCTAssertFalse(config.drawingsVisible)
        XCTAssertFalse(config.flyToTargets)
        XCTAssertEqual(config.pointerTolerance, .standard, "keep-going changes motion only through patch 004")
        var assist = PilotPreferences()
        assist.pointer = .assistive
        assist.apply(to: &config)
        XCTAssertEqual(config.pointerTolerance, .assistive)

        let url = URL(string: "ws://127.0.0.1:1/v1/session")!
        let live = AgentRunner.sessionConfig(url, token: "t", mode: .drive, selfTest: false, preferences: p)
        XCTAssertFalse(live.confirmations)
        let selfTest = AgentRunner.sessionConfig(url, token: "t", mode: .drive, selfTest: true, preferences: p)
        XCTAssertTrue(selfTest.confirmations, "the self-test keeps Freefall's defaults")

        let env = AgentRunner.brainEnvironment(model: "ollama:m", base: ["FREEFALL_ASK_EVERY_ACTION": "1"], token: "t",
                                               key: { _ in nil })
        XCTAssertNil(env["FREEFALL_ASK_EVERY_ACTION"], "only the setting turns it on")
        let asked = AgentRunner.brainEnvironment(model: "ollama:m", base: [:], token: "t", key: { _ in nil }, preferences: p)
        XCTAssertEqual(asked["FREEFALL_ASK_EVERY_ACTION"], "1")
        XCTAssertEqual(PilotPreferences().brainEnv["FREEFALL_NUMBERS"], "1", "numbers are on unless turned off")
        let noNumbers = PilotPreferences.load(bool: { $0 == "numbers" ? false : nil }, string: { _ in nil })
        XCTAssertFalse(noNumbers.numbers, "the switch in Atrium's Settings turns them off")
        XCTAssertNil(AgentRunner.brainEnvironment(model: "ollama:m", base: ["FREEFALL_NUMBERS": "1"], token: "t",
                                                  key: { _ in nil }, preferences: noNumbers)["FREEFALL_NUMBERS"])

        p.applyProcessEnv()
        XCTAssertEqual(ProcessInfo.processInfo.environment["FREEFALL_MOTION_NEVER_STOPS"], "1")
        XCTAssertFalse(InputArbiter().motionStops)
        var arbiter = InputArbiter()
        let move = { (t: Double) in ObservedInput(kind: .mouseMove, time: t, x: t * 100, y: 0) }
        XCTAssertEqual([0.0, 0.05, 0.1, 0.15].map { arbiter.observe(move($0), agentBusy: true) }, [.ignore, .ignore, .ignore, .ignore])
        XCTAssertEqual(arbiter.observe(ObservedInput(kind: .mouseDown, time: 0.2), agentBusy: true), .interrupt,
                       "a click still stops it")
        off.applyProcessEnv()
        XCTAssertNil(ProcessInfo.processInfo.environment["FREEFALL_MOTION_NEVER_STOPS"])
        var standard = InputArbiter()
        XCTAssertEqual([0.0, 0.05, 0.1].map { standard.observe(move($0), agentBusy: true) }.last, .interrupt,
                       "unset: motion stops a task, as upstream")

        // Atrium draws each one in its Settings.
        let manifestFile = try XCTUnwrap(PilotToolCoreTests.manifestURL())
        let manifest = try JSONSerialization.jsonObject(with: Data(contentsOf: manifestFile)) as? [String: Any]
        let prefs = (manifest?["preferences"] as? [[String: Any]]) ?? []
        for key in PilotPreferences.keys {
            let pref = prefs.first { $0["id"] as? String == key }
            XCTAssertNotNil(pref?["title"], key)
        }
        let pointer = prefs.first { $0["id"] as? String == "pointer" }?["options"] as? [[String: Any]]
        XCTAssertEqual(Set(pointer?.compactMap { $0["value"] as? String } ?? []), Set(PilotPointer.allCases.map(\.rawValue)))
    }

    func testModelListsAreReadAsEachServerWritesThem() {
        let tags = Data(#"{"models": [{"name": "gemma4:26b"}, {"name": "llama3:8b"}, {"name": "qwen3-vl:8b"}, {"name": "old:1b"}]}"#.utf8)
        XCTAssertEqual(PilotModels.ollamaModels(tags: tags, capabilities: [
            "gemma4:26b": ["completion", "vision", "tools"], "llama3:8b": ["completion", "tools"], "qwen3-vl:8b": ["vision"],
        ]), ["gemma4:26b", "old:1b", "qwen3-vl:8b"], "text-only models are left out; one Ollama says nothing about is kept")
        XCTAssertEqual(PilotModels.ollamaModels(tags: Data("nope".utf8), capabilities: [:]), [])

        let omlx = Data(#"{"data": [{"id": "Qwen4-35B-A3B-oQ6e-mtp"}, {"id": "mlx-community--Qwen3-TTS-12Hz-1.7B-Base-4bit"}, {"id": "mlx-community--parakeet-tdt-0.6b-v3"}, {"id": "nomic-embed-text"}]}"#.utf8)
        XCTAssertEqual(PilotModels.omlxModels(omlx), ["Qwen4-35B-A3B-oQ6e-mtp"])

        let agy = "Fetching available models...\ngemini-4-neon-high\tGemini Neon (High)\ngemini-helium-medium\tGemini Helium (Medium)\n"
            + "gemini-pro-orchestrator-neon\tOrchestrator (Neon)\nclaude-opus-5-5-low\tClaude Opus 5.5 (Low)\n"
        XCTAssertEqual(PilotModels.agyModels(agy), ["gemini-4-neon-high", "gemini-helium-medium", "claude-opus-5-5-low"])
    }

    func testEachProviderStartsOnAModelThatWorks() {
        let lists = ["ollama": ProviderModels(models: ["gemma4:e4b", "gemma4:26b"]),
                     "agy": ProviderModels(models: ["gemini-4-neon-high", "gemini-helium-low", "gemini-helium-medium"]),
                     "omlx": ProviderModels(models: ["Qwen4-35B-A3B-oQ6e-mtp"])]
        XCTAssertEqual(PilotModels.defaultModel(.ollama, lists: lists), "gemma4:26b")
        XCTAssertEqual(PilotModels.defaultModel(.agy, lists: lists), "gemini-helium-medium", "the lowest tier that aimed right")
        XCTAssertEqual(PilotModels.defaultModel(.omlx, lists: lists), "Qwen4-35B-A3B-oQ6e-mtp")
        XCTAssertEqual(PilotModels.defaultModel(.anthropic, lists: [:]), "claude-haiku-5-5", "Freefall's own default")
        XCTAssertNil(PilotModels.defaultModel(.ollama, lists: [:]), "not read yet")
        XCTAssertNil(PilotModels.defaultModel(.other, lists: lists))
        XCTAssertEqual(PilotModels.fixed(.anthropic).first, "claude-haiku-5-5")
        XCTAssertEqual(Set(PilotModels.fixed(.anthropic)).count, PilotModels.fixed(.anthropic).count, "no model twice")
        XCTAssertEqual(PilotModels.options(.agy, lists: lists, current: "gemini-helium-xhigh").first, "gemini-helium-xhigh",
                       "the model in use stays listed")
        let many = ["ollama": ProviderModels(models: (0..<100).map { "m\($0)" })]
        XCTAssertEqual(PilotModels.options(.ollama, lists: many, current: nil).count, PilotModels.maxModels)
        XCTAssertLessThan(PilotModels.maxModels, 64)
    }

    func testOMLXModelsGoToTheBrainAsAnOpenAICompatibleServer() throws {
        let spec = "omlx:Qwen4-35B-A3B-oQ6e-mtp"
        XCTAssertEqual(AgentModels.brainSpec(for: spec), "openai-compatible:Qwen4-35B-A3B-oQ6e-mtp")
        XCTAssertEqual(AgentModels.brainSpec(for: " OMLX : m1"), "openai-compatible:m1")
        XCTAssertEqual(AgentModels.brainSpec(for: "ollama:gemma4:26b"), "ollama:gemma4:26b")
        XCTAssertEqual(AgentModels.decider(for: spec), "structured:openai-compatible:Qwen4-35B-A3B-oQ6e-mtp")
        XCTAssertNil(AgentModels.keyName(for: spec), "no key field: Pilot reads oMLX's own key")
        XCTAssertTrue(AgentModels.valid(spec))

        let fm = FileManager.default
        let home = fm.temporaryDirectory.appendingPathComponent("omlx-\(UUID().uuidString)")
        defer { try? fm.removeItem(at: home) }
        try fm.createDirectory(at: home, withIntermediateDirectories: true)
        // Nothing saved yet: oMLX's default address, and no key.
        XCTAssertEqual(AgentModels.brainEnv(for: spec, omlxHome: home),
                       ["FREEFALL_OPENAI_COMPATIBLE_BASE_URL": "http://127.0.0.1:8000/v1"])
        try Data(#"{"server": {"host": "localhost", "port": 8123}}"#.utf8).write(to: home.appendingPathComponent("settings.json"))
        try Data("  sk-test-omlx\n".utf8).write(to: home.appendingPathComponent("api-key"))
        XCTAssertEqual(AgentModels.brainEnv(for: spec, omlxHome: home),
                       ["FREEFALL_OPENAI_COMPATIBLE_BASE_URL": "http://localhost:8123/v1",
                        "OPENAI_COMPATIBLE_API_KEY": "sk-test-omlx"])
        // Listening on every interface: Pilot still talks to it on this Mac.
        try Data(#"{"server": {"host": "0.0.0.0", "port": 70000}}"#.utf8).write(to: home.appendingPathComponent("settings.json"))
        XCTAssertEqual(AgentModels.brainEnv(for: spec, omlxHome: home)["FREEFALL_OPENAI_COMPATIBLE_BASE_URL"],
                       "http://127.0.0.1:8000/v1")
        XCTAssertEqual(AgentModels.brainEnv(for: "ollama:gemma4:26b", omlxHome: home), [:])

        // The brain Pilot starts gets them, with its own token and nothing
        // left over from the environment it was given.
        let env = AgentRunner.brainEnvironment(model: spec, base: ["PATH": "/bin", BrainLaunch.ownerTokenEnv: "stale"],
                                               token: "t1", key: { _ in "never asked" }, omlxHome: home)
        XCTAssertEqual(env["FREEFALL_OPENAI_COMPATIBLE_BASE_URL"], "http://127.0.0.1:8000/v1")
        XCTAssertEqual(env["OPENAI_COMPATIBLE_API_KEY"], "sk-test-omlx")
        XCTAssertEqual(env[BrainLaunch.ownerTokenEnv], "t1")
        XCTAssertEqual(env["FREEFALL_EXIT_WITH_APP"], "1")
        XCTAssertEqual(env["PATH"], "/bin")
        let gemini = AgentRunner.brainEnvironment(model: "gemini:gemini-4-neon", base: [:], token: "t2",
                                                  key: { $0 == "GEMINI_API_KEY" ? "g-key" : nil }, omlxHome: home)
        XCTAssertEqual(gemini["GEMINI_API_KEY"], "g-key")
        XCTAssertNil(gemini["FREEFALL_OPENAI_COMPATIBLE_BASE_URL"])
    }

    func testModelsAndTheirKeys() {
        XCTAssertNil(AgentModels.keyName(for: "ollama:gemma4:26b"))
        XCTAssertEqual(AgentModels.keyName(for: "Anthropic:claude-sonnet-5-5"), "ANTHROPIC_API_KEY")
        XCTAssertEqual(AgentModels.keyName(for: "google:gemini-3.1-flash"), "GEMINI_API_KEY")
        XCTAssertEqual(AgentModels.decider(for: "ollama:gemma4:26b"), "structured:ollama:gemma4:26b")
        XCTAssertNil(AgentModels.decider(for: "openai:gpt-6"))
        XCTAssertEqual(AgentModels.decider(for: "anthropic:claude-sonnet-5-5"), "structured:anthropic:claude-sonnet-5-5")
        XCTAssertTrue(AgentModels.valid("ollama:gemma4:26b"))
        XCTAssertFalse(AgentModels.valid("gemma4"))
        XCTAssertFalse(AgentModels.valid("ollama: gemma"))
        XCTAssertEqual(BrainAddress.parse("pilot-brain: listening on ws://127.0.0.1:51234/v1/session (dry-run)")?.port, 51234)
        XCTAssertNil(BrainAddress.parse("pilot-brain: listening on ws://10.0.0.2:5/v1/session"))
    }
}
