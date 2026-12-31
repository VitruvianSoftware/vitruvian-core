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

import CoreGraphics
import Foundation
import FreefallClient
import FreefallCore
import Network
import PilotToolCore
import Security
import XCTest

/// What an Allow must survive: it comes from a person, and the screen it was
/// given for is still the one there (patch 010).
final class ApprovalTests: XCTestCase {
    // MARK: a person gave it

    func refusal(_ last: ApprovalOrigin.Press?, listening: Bool = true, assistive: Bool = false, trusted: Bool = false) -> String? {
        ApprovalOrigin.refusal(last: last, now: 100, listening: listening, assistive: assistive, trusted: { _ in trusted })
    }

    func testOnlyAPersonsPressCounts() {
        XCTAssertNil(refusal(.init(pid: 0, time: 99.9)), "a real mouse, trackpad or keyboard")
        XCTAssertNotNil(refusal(.init(pid: 4321, time: 99.9)), "another program's click")
        XCTAssertNil(refusal(.init(pid: 4321, time: 99.9), trusted: true), "Vitruvian Remote, screen sharing")
        XCTAssertNotNil(refusal(.init(pid: 0, ours: true, time: 99.9), trusted: true), "Pilot's own")
        // Pressed through accessibility: no event at all, or only an old one.
        XCTAssertEqual(refusal(nil), ApprovalOrigin.notAPerson)
        XCTAssertEqual(refusal(.init(pid: 0, time: 90)), ApprovalOrigin.notAPerson)
        XCTAssertNil(refusal(nil, assistive: true), "VoiceOver presses buttons that way")
        XCTAssertNotNil(refusal(.init(pid: 4321, time: 99.9), assistive: true), "a program's click is still a program's")
        XCTAssertEqual(refusal(nil, listening: false), ApprovalOrigin.cannotTell)
        // The pill's accessibility action, even just after the person's click.
        let mine = ApprovalOrigin.Press(pid: 0, time: 99.9)
        XCTAssertNotNil(ApprovalOrigin.refusal(last: mine, now: 100, listening: true, assistive: false, viaAccessibility: true) { _ in true })
        XCTAssertNil(ApprovalOrigin.refusal(last: nil, now: 100, listening: true, assistive: true, viaAccessibility: true) { _ in false })
    }

    func testOnlyAPressThatGoesToAnAppOfferingAllowCounts() throws {
        // Made here and never posted. Which app an event goes to is macOS's to
        // say, so the receiver is written in.
        func event(_ e: CGEvent?, to pid: Int64) throws -> CGEvent {
            let e = try XCTUnwrap(e)
            e.setIntegerValueField(.eventTargetUnixProcessID, value: pid)
            return e
        }
        func key(_ code: CGKeyCode, to pid: Int64) throws -> CGEvent {
            try event(CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true), to: pid)
        }
        func press(_ type: CGEventType, _ e: CGEvent) -> ApprovalOrigin.Press? {
            ApprovalOrigin.press(type, e, time: 100) { $0 == 70 }
        }
        let click = CGEvent(mouseEventSource: CGEventSource(stateID: .hidSystemState), mouseType: .leftMouseDown,
                            mouseCursorPosition: CGPoint(x: 5, y: 5), mouseButton: .left)
        let made = try XCTUnwrap(press(.leftMouseDown, try event(click, to: 70)))
        XCTAssertEqual(made.pid, getpid(), "macOS names the program that made it")
        XCTAssertFalse(made.ours)
        XCTAssertNotNil(refusal(made))
        XCTAssertNil(press(.leftMouseDown, try event(click, to: 71)), "a click in another app")
        XCTAssertNotNil(press(.keyDown, try key(36, to: 70)))
        XCTAssertNil(press(.keyDown, try key(49, to: 71)), "a space typed in another app")
        XCTAssertNil(press(.keyDown, try key(0, to: 70)), "a letter presses nothing")
    }

    func testRemoteControlIsKnownByItsSignatureOrPlace() {
        XCTAssertTrue(ApprovalOrigin.offersAllow(getpid()))
        XCTAssertFalse(ApprovalOrigin.offersAllow(1))
        XCTAssertFalse(ApprovalOrigin.carriesAPerson(getpid()))
        // The check does find a match when there is one: launchd is Apple's.
        XCTAssertTrue(ApprovalOrigin.meets(1, ["anchor apple"]))
        XCTAssertFalse(ApprovalOrigin.carriesAPerson(1), "Apple's, but no remote control")
        XCTAssertEqual(ApprovalOrigin.path(of: 1), "/sbin/launchd")
        // Every requirement is one macOS can read: a typo would match nothing.
        for text in ApprovalOrigin.remoteControl {
            var r: SecRequirement?
            XCTAssertEqual(SecRequirementCreateWithString(text as CFString, [], &r), errSecSuccess, text)
        }
        // Where Atrium and Remote's own installer put the helper.
        XCTAssertEqual(ApprovalOrigin.remoteHelpers(home: "/U"), [
            "/U/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.remote/bin/vitruvian-remote-agent",
            "/U/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app/Contents/MacOS/vitruvian-remote-agent",
        ])
    }

    func testARefusedAllowLeavesTheQuestionOpenAndDenyStillWorks() {
        let model = BuddyModel()
        var replies: [Bool] = []
        model.onConfirm = { _, ok in replies.append(ok) }
        var why: String? = "another program pressed it"
        var checks = 0
        model.approvalCheck = { _ in checks += 1; return why }
        let bridge = ConfirmBridge(model: model) { _ in }
        model.requestConfirm(id: "cf_1", summary: "press return", countdown: 10)
        XCTAssertFalse(bridge.answer("cf_1", approved: true), "too soon")
        XCTAssertEqual(checks, 1, "a yes that came too soon uses its press up as well")
        Thread.sleep(forTimeInterval: BuddyModel.approveSettle + 0.1)
        XCTAssertFalse(bridge.answer("cf_1", approved: true))
        XCTAssertEqual(replies, [])
        XCTAssertEqual(model.confirm?.id, "cf_1", "the person can still answer")
        why = nil
        XCTAssertTrue(bridge.answer("cf_1", approved: true))
        why = "another program pressed it"
        model.requestConfirm(id: "cf_2", summary: "press return", countdown: 10)
        XCTAssertTrue(bridge.answer("cf_2", approved: false), "a no always counts")
        XCTAssertEqual(replies, [true, false])
    }

    func testThePanelsAllowNeedsNoPointerOnThePillButThePillsOwnDoes() {
        let model = BuddyModel()
        var replies: [Bool] = []
        model.onConfirm = { _, ok in replies.append(ok) }
        model.requestConfirm(id: "cf_1", summary: "press return", countdown: 10)
        Thread.sleep(forTimeInterval: BuddyModel.approveSettle + 0.1)
        model.answerConfirm(true, source: .click)
        XCTAssertEqual(replies, [], "a click that crossed the pill")
        XCTAssertTrue(ConfirmBridge(model: model) { _ in }.answer("cf_1", approved: true))
        XCTAssertEqual(replies, [true])
    }

    func testThePanelSaysWhyAllowDidNothing() throws {
        var s = AgentState()
        s.confirm = AgentConfirm(id: "cf_1", summary: "press return")
        s.allowIgnored = "Allow was ignored: another program (Other) pressed it."
        let page = PilotTool(runner: DryRunChecks()).islandPage(agent: s, composer: true)
        XCTAssertTrue(String(decoding: try JSONEncoder().encode(page), as: UTF8.self).contains("another program (Other) pressed it"))
    }

    // MARK: the screen is still the same

    func testAPointIsCheckedHoweverLongTheAnswerTook() {
        func history(_ later: Int, changing: [Int]) -> FrameHistory {
            var h = FrameHistory(capacity: FrameHistory.confirmCapacity)
            h.forgottenIsStale = true
            h.record(seq: 1, ts: 0, changedRect: [0, 0, 1280, 800])
            h.record(seq: 2, ts: 0.25, changedRect: changing)
            for i in 0..<later { h.record(seq: UInt32(3 + i), ts: 0.5 + Double(i) / 4, changedRect: [0, 0, 10, 10]) }
            return h
        }
        // The button moved at once, then 25 s of a spinner elsewhere.
        let moved = history(100, changing: [400, 400, 200, 100])
        XCTAssertTrue(moved.isStale(seq: 1, now: 26, point: (500, 450)))
        XCTAssertFalse(moved.isStale(seq: 1, now: 26, point: (1000, 700)), "nothing changed there")
        // Out of memory: what happened since is unknown, so it counts as changed.
        XCTAssertTrue(history(2000, changing: [0, 0, 10, 10]).isStale(seq: 1, now: 600, point: (1000, 700)))
        // A young frame is trusted for a line that runs at once, not for one
        // the user was asked about.
        XCTAssertFalse(moved.isStale(seq: 1, now: 1, point: (500, 450)))
        XCTAssertTrue(moved.isStale(seq: 1, now: 1, point: (500, 450), grace: false))
        // Upstream's, kept for a client that does not set the switch.
        var old = FrameHistory()
        for i in 1...100 { old.record(seq: UInt32(i), ts: Double(i) / 4, changedRect: [400, 400, 200, 100]) }
        XCTAssertFalse(old.isStale(seq: 1, now: 26, point: (500, 450)))
    }

    func testKeysGoWhereTheyWouldHaveGoneWhenAsked() {
        let field = KeyTarget.Field(role: "AXTextField", title: "Subject")
        let asked = KeyTarget(pid: 7, window: 70, field: field)
        XCTAssertNil(asked.changed(to: asked))
        XCTAssertNotNil(asked.changed(to: KeyTarget(pid: 8, window: 70, field: field)))
        XCTAssertNotNil(asked.changed(to: KeyTarget(pid: 7, window: 71, field: field)))
        XCTAssertNotNil(asked.changed(to: KeyTarget(pid: 7, window: 70, field: .init(role: "AXTextField", title: "Password"))))
        XCTAssertNotNil(asked.changed(to: KeyTarget(pid: 7, window: 70, field: .init(role: "AXTextField", title: "Subject", dialog: "Delete all?"))))
        XCTAssertNotNil(asked.changed(to: KeyTarget(pid: 7, window: 70)), "no longer known")
        // An app that never names its fields is held to its window.
        XCTAssertNil(KeyTarget(pid: 7, window: 70).changed(to: asked))
        XCTAssertNotNil(KeyTarget(pid: 7, window: 70).changed(to: KeyTarget(pid: 7, window: 71)))
    }

    /// Drive kept to one app sends keys to that app, whatever is in front, so
    /// that is the app to compare before and after the answer.
    func testKeysOfADriveKeptToOneAppDoNotFollowTheFront() {
        XCTAssertTrue(KeyTarget.followsFront(drive: true, keptToTarget: false))
        XCTAssertFalse(KeyTarget.followsFront(drive: true, keptToTarget: true))
        XCTAssertFalse(KeyTarget.followsFront(drive: false, keptToTarget: false))
    }

    /// The saved list of apps to set back is read at the start and gone after
    /// it, and gone again once Pilot ends (this one names no running process).
    func testTheAccessibilityListIsClearedAtTheStartAndTheEnd() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer {
            SecureFieldMask.manualStateFile = nil
            try? FileManager.default.removeItem(at: folder)
        }
        let list = folder.appendingPathComponent("manual-accessibility.json")
        for end in [{ AccessibilityCleanup.start(in: folder) }, { AccessibilityCleanup.finish() }] {
            try Data("[[99999999,1,1]]".utf8).write(to: list)
            end()
            XCTAssertFalse(FileManager.default.fileExists(atPath: list.path))
        }
    }

    /// A dry run (it posts nothing) against a stand-in brain that asks about
    /// `press return`, hears yes, and sends it. Its one result.
    func resultOfAnAllowedReturn(recheck: Bool, moving: Bool) throws -> CommandResult {
        if recheck { setenv("FREEFALL_RECHECK_AFTER_CONFIRM", "1", 1) }
        defer { unsetenv("FREEFALL_RECHECK_AFTER_CONFIRM") }
        let brain = try StandInBrain()
        defer { brain.stop() }
        var config = SessionConfig()
        config.brainURL = brain.url
        config.mode = .dryRun
        config.captureEnabled = false
        config.inputTap = false
        config.autoConfirm = true
        let session = ClientSession(config: config, overlay: nil)
        defer { session.close() }
        let reads = Reads()
        session.readKeyTarget = { _ in KeyTarget(pid: 7, window: moving ? reads.next() : 70) }
        let got = expectation(description: "a result")
        var result: CommandResult?
        brain.heard = { env in
            switch env.type {
            case EventType.sessionCreate:
                brain.send(EventType.sessionCreated, ["session": "s_1"])
            case EventType.confirmReply:
                brain.send(EventType.commands, ["cmds": [["cmd_id": "c_1", "line": "press return", "mode": "dry-run"]]])
            case EventType.commandResults:
                result = try? env.payload(CommandResults.self).results.first
                got.fulfill()
            default: break
            }
        }
        session.events.connected = { _ in
            brain.send(EventType.confirmRequest, ["confirm_id": "cf_1", "cmd_id": "c_1", "summary": "press return", "countdown_s": 60])
        }
        session.start()
        wait(for: [got], timeout: 20)
        return try XCTUnwrap(result)
    }

    func testAnAllowedKeyDoesNotRunOnceAnotherWindowIsInFront() throws {
        let same = try resultOfAnAllowedReturn(recheck: true, moving: false)
        XCTAssertTrue(same.ok, same.error ?? "")
        let moved = try resultOfAnAllowedReturn(recheck: true, moving: true)
        XCTAssertFalse(moved.ok)
        XCTAssertEqual(moved.error, "stale_target")
        XCTAssertTrue(try resultOfAnAllowedReturn(recheck: false, moving: true).ok, "unset: as upstream")
    }
}

/// A new window number for each read.
private final class Reads: @unchecked Sendable {
    private let lock = NSLock()
    private var n: UInt32 = 0
    func next() -> UInt32 { lock.withLock { n += 1; return n } }
}

/// A brain's WebSocket on loopback; `heard` runs on the main queue.
private final class StandInBrain: @unchecked Sendable {
    let url: URL
    var heard: (Envelope) -> Void = { _ in }
    private let listener: NWListener
    private var peer: NWConnection?

    init() throws {
        let tcp = NWParameters.tcp
        tcp.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        tcp.defaultProtocolStack.applicationProtocols.insert(NWProtocolWebSocket.Options(), at: 0)
        listener = try NWListener(using: tcp)
        let ready = DispatchSemaphore(value: 0)
        listener.stateUpdateHandler = { if case .ready = $0 { ready.signal() } }
        let box = Box()
        listener.newConnectionHandler = { box.brain?.take($0) }
        listener.start(queue: .global())
        guard ready.wait(timeout: .now() + 10) == .success, let port = listener.port else { throw POSIXError(.EADDRNOTAVAIL) }
        url = URL(string: "ws://127.0.0.1:\(port.rawValue)/v1/session")!
        box.brain = self
    }

    private final class Box: @unchecked Sendable { weak var brain: StandInBrain? }

    private func take(_ c: NWConnection) {
        peer = c
        c.start(queue: .main)
        read(c)
    }

    private func read(_ c: NWConnection) {
        c.receiveMessage { [weak self] data, _, _, error in
            guard let self, error == nil, let data else { return }
            if let env = try? Envelope.decode(String(decoding: data, as: UTF8.self)) { self.heard(env) }
            self.read(c)
        }
    }

    func send(_ type: String, _ data: JSONValue) {
        guard let text = try? Envelope(type: type, session: "s_1", ts: 0, data: data).encoded() else { return }
        let context = NWConnection.ContentContext(identifier: "text", metadata: [NWProtocolWebSocket.Metadata(opcode: .text)])
        peer?.send(content: Data(text.utf8), contentContext: context, isComplete: true, completion: .contentProcessed { _ in })
    }

    func stop() {
        peer?.cancel()
        listener.cancel()
    }
}
