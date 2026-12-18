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

import Foundation
import FreefallCore
import PilotToolCore
import VitruvianToolKit
import VitruvianToolProtocol
import XCTest

/// Stands in for the screen: answers with what a test sets, and holds the
/// callbacks so a test decides when a check ends.
final class FakeChecks: PilotChecks, @unchecked Sendable {
    var granted = Readiness(screenRecording: true, accessibility: true)
    var screenCalls = 0
    var overlayCalls = 0
    var pendingScreen: ((CheckResult) -> Void)?
    var pendingOverlay: ((CheckResult) -> Void)?

    func readiness() -> Readiness { granted }

    func checkScreen(_ done: @escaping @Sendable (CheckResult) -> Void) {
        screenCalls += 1
        pendingScreen = done
    }

    func checkOverlay(_ done: @escaping @Sendable (CheckResult) -> Void) {
        overlayCalls += 1
        pendingOverlay = done
    }
}

final class PilotToolCoreTests: XCTestCase {
    func testMissingPermissionsAreNamedInSettingsOrder() {
        XCTAssertEqual(Readiness(screenRecording: false, accessibility: false).missing,
                       ["Accessibility", "Screen Recording"])
        XCTAssertEqual(Readiness(screenRecording: true, accessibility: false).missing, ["Accessibility"])
        XCTAssertTrue(Readiness(screenRecording: true, accessibility: true).ready)
    }

    func testScreenCheckRunsOnceAtATimeAndLandsItsResult() {
        let fake = FakeChecks()
        let pilot = PilotTool(runner: fake)
        XCTAssertTrue(pilot.startScreen { _ in })
        XCTAssertEqual(pilot.checks.screen, .running)
        XCTAssertFalse(pilot.startScreen { _ in }, "a second start while one runs must be refused")
        XCTAssertEqual(fake.screenCalls, 1)
        pilot.finishScreen(.passed("1280×800 JPEG, 90 KB"))
        XCTAssertEqual(pilot.checks.screen, .passed("1280×800 JPEG, 90 KB"))
        XCTAssertTrue(pilot.startScreen { _ in })
        XCTAssertEqual(fake.screenCalls, 2)
    }

    func testScreenCheckFailsWithoutCapturingWhenAtriumLacksScreenRecording() {
        let fake = FakeChecks()
        fake.granted = Readiness(screenRecording: false, accessibility: true)
        let pilot = PilotTool(runner: fake)
        pilot.startScreen { _ in }
        XCTAssertEqual(fake.screenCalls, 0, "no capture may start without the permission")
        XCTAssertEqual(pilot.checks.screen, .failed("Vitruvian Atrium does not have Screen Recording"))
    }

    func testScreenCheckReadsPermissionsAgainFirst() {
        let fake = FakeChecks()
        fake.granted = Readiness(screenRecording: false, accessibility: true)
        let pilot = PilotTool(runner: fake)
        fake.granted = Readiness(screenRecording: true, accessibility: true)
        pilot.startScreen { _ in }
        XCTAssertEqual(fake.screenCalls, 1, "a permission granted after launch must be seen")
    }

    func testOverlayCheckRunsOnceAtATime() {
        let fake = FakeChecks()
        let pilot = PilotTool(runner: fake)
        XCTAssertTrue(pilot.startOverlay { _ in })
        XCTAssertFalse(pilot.startOverlay { _ in })
        XCTAssertEqual(fake.overlayCalls, 1)
        pilot.finishOverlay(.failed("the window server did not show the overlay"))
        XCTAssertEqual(pilot.checks.overlay, .failed("the window server did not show the overlay"))
    }

    func testStatusPutsRunningFirstThenPermissionsThenFailures() {
        let fake = FakeChecks()
        let pilot = PilotTool(runner: fake)
        XCTAssertEqual(pilot.islandStatus().state, .ok)

        pilot.finishOverlay(.failed("x"))
        XCTAssertEqual(pilot.islandStatus().state, .failure)

        fake.granted = Readiness(screenRecording: false, accessibility: false)
        pilot.refresh()
        let status = pilot.islandStatus()
        XCTAssertEqual(status.state, .attention)
        XCTAssertEqual(status.text, "Pilot needs Accessibility and Screen Recording for Vitruvian Atrium")

        pilot.startOverlay { _ in }
        XCTAssertEqual(pilot.islandStatus().state, .busy)
    }

    func testIslandLinksToSettingsOnlyForMissingPermissions() throws {
        let fake = FakeChecks()
        fake.granted = Readiness(screenRecording: false, accessibility: true)
        let pilot = PilotTool(runner: fake)
        let json = try String(decoding: JSONEncoder().encode(pilot.islandPage()), as: UTF8.self)
        XCTAssertTrue(json.contains("Privacy_ScreenCapture"))
        XCTAssertFalse(json.contains("Privacy_Accessibility"))
        XCTAssertTrue(json.contains("checkScreen"))
        XCTAssertTrue(json.contains("showOverlay"))
    }

    func testDryRunIsOnlyTheExactValueOne() {
        XCTAssertTrue(isDryRun([dryRunVariable: "1"]))
        XCTAssertFalse(isDryRun([dryRunVariable: "true"]))
        XCTAssertFalse(isDryRun([:]))
    }

    func testDryRunChecksNeverReportRunning() {
        let pilot = PilotTool(runner: DryRunChecks())
        let box = ResultBox()
        pilot.startScreen { box.value = $0 }
        XCTAssertEqual(box.value, .passed("dry run, nothing captured"))
    }

    func testVersionMatchesTheManifest() throws {
        let url = try XCTUnwrap(Self.manifestURL())
        let manifest = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
        XCTAssertEqual(manifest?["version"] as? String, ToolVersion.current)
        XCTAssertEqual(manifest?["id"] as? String, "dev.vitruvian.pilot")
    }

    /// The manifest from the test's runfiles.
    static func manifestURL() -> URL? {
        let env = ProcessInfo.processInfo.environment
        let roots = [env["TEST_SRCDIR"].map { "\($0)/_main" }, env["RUNFILES_DIR"].map { "\($0)/_main" },
                     FileManager.default.currentDirectoryPath].compactMap { $0 }
        return roots.map { URL(fileURLWithPath: $0).appendingPathComponent("apps/extensions/atrium/vitruvian-pilot/vitruvian-tool.json") }
            .first { FileManager.default.fileExists(atPath: $0.path) }
    }

    func testBrainLogParserAcceptsLoopbackSessionAndRejectsUnsafeLines() {
        let url = BrainLogParser.parseListeningURL(
            from: "pilot-brain: listening on ws://127.0.0.1:54321/v1/session (dry-run, fake:demo)"
        )
        XCTAssertEqual(url?.absoluteString, "ws://127.0.0.1:54321/v1/session")

        XCTAssertNil(BrainLogParser.parseListeningURL(from: "pilot-brain: listening on ws://0.0.0.0:8765/v1/session"))
        XCTAssertNil(BrainLogParser.parseListeningURL(from: "pilot-brain: listening on ws://example.com:8765/v1/session"))
        XCTAssertNil(BrainLogParser.parseListeningURL(from: "pilot-brain: listening on ws://127.0.0.1:8765/wrong"))
        XCTAssertNil(BrainLogParser.parseListeningURL(from: "pilot-brain: listening on ws://127.0.0.1/v1/session"))
        XCTAssertNil(BrainLogParser.parseListeningURL(from: "starting up"))
    }

    func testBrainEndpointValidatorEnforcesLoopbackForCleartextWS() {
        XCTAssertEqual(
            try BrainEndpointValidator.validate("ws://127.0.0.1:8765/v1/session").get().absoluteString,
            "ws://127.0.0.1:8765/v1/session"
        )
        XCTAssertEqual(
            try BrainEndpointValidator.validate("wss://brain.example.com/v1/session").get().absoluteString,
            "wss://brain.example.com/v1/session"
        )
        if case .success = BrainEndpointValidator.validate("ws://brain.example.com/v1/session") {
            XCTFail("remote cleartext ws:// must be rejected")
        }
        if case .success = BrainEndpointValidator.validate("wss://user:secret@brain.example.com/v1/session") {
            XCTFail("embedded credentials must be rejected")
        }
    }

    func testPilotSettingsParsingAndArguments() {
        let defaults = PilotSettings.from(preferences: [:])
        XCTAssertEqual(defaults.brainArguments(), ["--port", "0"])
        XCTAssertEqual(defaults.mode, .dryRun)

        let configured = PilotSettings.from(preferences: [
            "provider": .string(" ollama:gemma4:26b "),
            "coordinates": .string("norm1000"),
            "mode": .string("background"),
            "brainURL": .string("  "),
        ])
        XCTAssertEqual(
            configured.brainArguments(),
            ["--port", "0", "--provider", "ollama:gemma4:26b", "--coordinates", "norm1000"]
        )
        XCTAssertEqual(configured.mode, .background)

        var modeChanged = configured
        modeChanged.mode = .drive
        XCTAssertFalse(modeChanged.requiresBrainRestart(comparedTo: configured))
        XCTAssertTrue(modeChanged.requiresSessionRestart(comparedTo: configured))
    }

    func testLazyConnectFlushesQueuedPromptAndTracksSessionEvents() throws {
        let fakeChecks = FakeChecks()
        let transport = FakeSessionTransport()
        let pilot = PilotTool(runner: fakeChecks, transport: transport)

        XCTAssertTrue(pilot.submitPrompt("open Safari"))
        XCTAssertEqual(transport.connectCalls, 1)
        XCTAssertEqual(transport.sentTexts, [], "prompt must wait until connected")

        transport.emit(.startingBrain)
        XCTAssertEqual(pilot.islandStatus().state, .busy)

        transport.emit(.connected(brain: "vitruvian-pilot/rust", provider: "fake:demo"))
        XCTAssertEqual(transport.sentTexts, ["open Safari"])
        XCTAssertEqual(pilot.connection, .connected(brain: "vitruvian-pilot/rust", provider: "fake:demo"))

        transport.emit(.taskUpdated(id: "t1", state: "running", title: "open Safari", notes: ["Opening Safari"]))
        for i in 1...8 {
            transport.emit(.commandDone(verb: "step\(i)", ok: true, via: "dry-run", error: nil))
        }
        XCTAssertEqual(pilot.task?.steps.count, PilotTaskSnapshot.maxSteps)
        XCTAssertEqual(pilot.task?.steps.first, "step3 (dry-run)")

        let activeJson = String(
            decoding: try JSONEncoder().encode(pilot.islandPage(supportsChoice: true, supportsComposer: true)),
            as: UTF8.self
        )
        XCTAssertTrue(activeJson.contains("\"ask\""))
        XCTAssertTrue(activeJson.contains("\"mode\""))
        XCTAssertTrue(activeJson.contains("\"stop\""))
        XCTAssertTrue(activeJson.contains("\"submitTitle\""))

        let legacyJson = String(
            decoding: try JSONEncoder().encode(pilot.islandPage(supportsChoice: false, supportsComposer: false)),
            as: UTF8.self
        )
        XCTAssertFalse(legacyJson.contains("\"submitTitle\""))
        XCTAssertFalse(legacyJson.contains("\"clearOnSubmit\""))

        transport.emit(.say("Opened Safari (dry run)."))
        transport.emit(.taskUpdated(id: "t1", state: "done", title: "open Safari", notes: []))
        XCTAssertEqual(pilot.lastReply, "Opened Safari (dry run).")
        XCTAssertEqual(pilot.task?.isActive, false)
        XCTAssertEqual(pilot.islandStatus().state, .ok)
    }

    func testSubmitPromptFailsClosedWithoutScreenRecording() {
        let fakeChecks = FakeChecks()
        fakeChecks.granted = Readiness(screenRecording: false, accessibility: true)
        let transport = FakeSessionTransport()
        let pilot = PilotTool(runner: fakeChecks, transport: transport)

        XCTAssertFalse(pilot.submitPrompt("scroll down"))
        XCTAssertEqual(transport.connectCalls, 0)
        XCTAssertNotNil(pilot.lastError)
    }

    func testDryRunOnlyErrorTranslatesPlainlyAndModeChangeReconnects() {
        let fakeChecks = FakeChecks()
        let transport = FakeSessionTransport()
        let pilot = PilotTool(runner: fakeChecks, transport: transport)

        pilot.connect()
        transport.emit(.connected(brain: "vitruvian-pilot/rust", provider: "fake:demo"))
        transport.emit(.error(code: "dry_run_only", message: "dry-run only"))
        XCTAssertTrue(pilot.lastError?.contains("Dry-run") == true)

        var updated = pilot.settings
        updated.mode = .background
        pilot.updateSettings(updated)
        XCTAssertEqual(transport.connectCalls, 2)

        pilot.stopTask()
        XCTAssertEqual(transport.stopCalls, 1)
        pilot.disconnect()
        XCTAssertEqual(transport.disconnectCalls, 1)
    }
}

final class FakeSessionTransport: PilotSessionTransport, @unchecked Sendable {
    var connectCalls = 0
    var disconnectCalls = 0
    var stopCalls = 0
    var sentTexts: [String] = []
    private var sink: (@Sendable (PilotSessionEvent) -> Void)?

    func connect(settings: PilotSettings, onEvent: @escaping @Sendable (PilotSessionEvent) -> Void) {
        connectCalls += 1
        sink = onEvent
    }

    func sendText(_ text: String) {
        sentTexts.append(text)
    }

    func stopTask() {
        stopCalls += 1
    }

    func disconnect() {
        disconnectCalls += 1
    }

    func emit(_ event: PilotSessionEvent) {
        sink?(event)
    }
}

final class ResultBox: @unchecked Sendable {
    var value: CheckResult?
}
