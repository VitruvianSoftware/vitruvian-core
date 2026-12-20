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
import PilotToolCore
import XCTest

final class PilotUpgradesTests: XCTestCase {
    func testPointerURLValidationAndBrainEnv() {
        XCTAssertEqual(
            PilotPointerSettings.validateURL("ws://127.0.0.1:8765/ws", allowCleartext: false),
            .success("ws://127.0.0.1:8765/ws")
        )
        XCTAssertEqual(
            PilotPointerSettings.validateURL("wss://dexter.example.com/ws", allowCleartext: false),
            .success("wss://dexter.example.com/ws")
        )
        XCTAssertEqual(
            PilotPointerSettings.validateURL("ws://192.168.1.5:8765/ws", allowCleartext: false),
            .failure(.remoteCleartextBlocked)
        )
        XCTAssertEqual(
            PilotPointerSettings.validateURL("ws://192.168.1.5:8765/ws", allowCleartext: true),
            .success("ws://192.168.1.5:8765/ws")
        )
        XCTAssertEqual(
            PilotPointerSettings.validateURL("wss://user:pass@dexter.example.com/ws", allowCleartext: false),
            .failure(.credentialsNotAllowed)
        )

        let settings = PilotPointerSettings(enabled: true, dexterURL: "ws://127.0.0.1:8765/ws")
        let env = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: ["FREEFALL_POINTER": "dexter", "FREEFALL_DEXTER_URL": "ws://evil.example/ws"],
            token: "tok",
            key: { $0 == PilotPointerSettings.dexterKeyAccount ? "secret-dexter" : nil },
            pointerSettings: settings
        )
        XCTAssertEqual(env["FREEFALL_POINTER"], "dexter")
        XCTAssertEqual(env["FREEFALL_DEXTER_URL"], "ws://127.0.0.1:8765/ws")
        XCTAssertEqual(env["FREEFALL_DEXTER_KEY"], "secret-dexter")
    }

    func testAppNotesStoreParsesBrainJSONAndPersistsToggle() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("pilot-notes-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let store = PilotAppNotesStore(toolDataDirectory: dir)
        try store.saveSettings(PilotAppNotesSettings(enabled: false))
        XCTAssertEqual(store.loadSettings().enabled, false)
        XCTAssertEqual(store.loadSettings().brainEnv["FREEFALL_APP_NOTES"], "0")

        let fakeRunner: PilotAppNotesStore.CommandRunner = { args, _ in
            XCTAssertEqual(args.first, "list")
            return AppNotesCommandOutput(
                exitCode: 0,
                stdout: #"{"ok":true,"enabled":true,"notes":{"Mail":["Sign with Best, James"]}}"#
            )
        }
        let entries = try PilotAppNotesStore.list(runner: fakeRunner).get()
        XCTAssertEqual(entries, [PilotAppNotesEntry(app: "Mail", notes: ["Sign with Best, James"])])
    }

    func testWorkflowParsingPlaceholdersAndPersistence() throws {
        let script = """
        Mail: Find the latest receipt from {{vendor}}
        web_search: {{vendor}} support email
        Notes: Log {{vendor}} total
        """
        let steps = PilotWorkflow.parseStepLines(script)
        XCTAssertEqual(steps.count, 5)
        let wf = PilotWorkflow(name: "File expense", steps: steps)
        XCTAssertEqual(wf.parameters, ["vendor"])
        XCTAssertEqual(wf.invocation(arguments: "Uber"), "run File expense with Uber")
        XCTAssertEqual(wf.invocation(arguments: "vendor=Lyft"), "run File expense vendor=Lyft")

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("pilot-wf-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let store = PilotWorkflowStore(toolDataDirectory: dir)
        let savedURL = try store.save([wf])
        XCTAssertEqual(store.load(), [wf])

        let env = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: [:],
            token: "tok",
            key: { _ in nil },
            workflowConfigPath: savedURL.path
        )
        XCTAssertEqual(env[PilotWorkflowStore.envKey], savedURL.path)
    }

    func testTelemetrySummaryAndOTLPValidation() throws {
        XCTAssertTrue(PilotTelemetrySettings.isValidEndpoint("https://otel.lab.ipv1337.dev"))
        XCTAssertTrue(PilotTelemetrySettings.isValidEndpoint("http://127.0.0.1:4318"))
        XCTAssertFalse(PilotTelemetrySettings.isValidEndpoint("http://otel.example.com:4318"))
        XCTAssertFalse(PilotTelemetrySettings.isValidEndpoint("https://user:pass@otel.lab.ipv1337.dev"))

        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("pilot-tel-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let file = dir.appendingPathComponent("metrics.jsonl")
        let rec1 = PilotMetricRecord(ts: 1, kind: "plan", mode: "dry-run", provider: "ollama:gemma4:26b", status: "done", turns: 1, steps: 2, inputTokens: 1000, outputTokens: 200, costUsd: 0.0, durationMs: 900)
        let rec2 = PilotMetricRecord(ts: 2, kind: "workflow", mode: "background", provider: "anthropic:claude-sonnet-4-6", status: "done", turns: 2, steps: 4, inputTokens: 2000, outputTokens: 500, costUsd: 0.02, durationMs: 1800, routineName: "File expense")
        let encoder = JSONEncoder()
        let lines = try [rec1, rec2].map { String(decoding: try encoder.encode($0), as: UTF8.self) }.joined(separator: "\n")
        try lines.write(to: file, atomically: true, encoding: .utf8)

        let summary = PilotTelemetrySummary.load(from: file)
        XCTAssertEqual(summary.totalTasks, 2)
        XCTAssertEqual(summary.succeededTasks, 2)
        XCTAssertEqual(summary.routineRuns, 1)
        XCTAssertEqual(summary.totalTokens, 3700)
        XCTAssertEqual(summary.totalCostUsd, 0.02, accuracy: 0.0001)
        XCTAssertTrue(summary.headline.contains("2 tasks (100% ok)"))
    }

    func testSettingsAndIslandPagesRenderNewSections() {
        let tool = PilotTool(runner: DryRunChecks())
        let settings = tool.settingsPage(
            appNotes: PilotAppNotesPanelState(entries: [PilotAppNotesEntry(app: "Mail", notes: ["Sign warmly"])]),
            pointer: PilotPointerPanelState(settings: PilotPointerSettings(enabled: true, dexterURL: "ws://127.0.0.1:8765/ws")),
            workflows: PilotWorkflowPanelState(workflows: [PilotWorkflow(name: "Expense", steps: [.openApp(app: "Mail"), .plan(prompt: "Find {{vendor}}")])]),
            telemetry: PilotTelemetryPanelState(),
            composer: true
        )
        XCTAssertFalse(settings.blocks.isEmpty)

        var summary = PilotTelemetrySummary()
        summary.totalTasks = 3
        summary.succeededTasks = 3
        let island = tool.islandPage(
            workflows: PilotWorkflowPanelState(workflows: [PilotWorkflow(name: "Expense", steps: [.plan(prompt: "Find {{vendor}}")])]),
            telemetry: summary,
            composer: true
        )
        XCTAssertFalse(island.blocks.isEmpty)
    }
}
