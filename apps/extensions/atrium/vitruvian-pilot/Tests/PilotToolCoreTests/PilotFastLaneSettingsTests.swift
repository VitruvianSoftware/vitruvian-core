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
import VitruvianToolProtocol
import XCTest

final class PilotFastLaneSettingsTests: XCTestCase {
    func testDefaultsEnableWebResearchAndKeepShortcutsAndMcpOptIn() {
        let s = PilotFastLaneSettings()
        XCTAssertTrue(s.enabled)
        XCTAssertTrue(s.webResearch)
        XCTAssertFalse(s.shortcutsEnabled)
        XCTAssertTrue(s.allowedShortcuts.isEmpty)
        XCTAssertFalse(s.mcpEnabled)
        XCTAssertTrue(s.mcpServers.isEmpty)
        XCTAssertEqual(s.activeSummary, "Web research")
    }

    func testShortcutsCSVSanitizesFlagsDuplicatesAndWhitespace() {
        let parsed = PilotFastLaneSettings.parseShortcutsCSV(
            " Morning Brief , --evil-flag, morning brief, Toggle Focus, , \n "
        )
        XCTAssertEqual(parsed, ["Morning Brief", "Toggle Focus"])
    }

    func testStoreRoundTripAndCorruptFallback() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("pilot-fastlane-store-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let store = PilotFastLaneSettingsStore(toolDataDirectory: dir)
        XCTAssertEqual(store.load(), PilotFastLaneSettings())

        let custom = PilotFastLaneSettings(
            enabled: true,
            webResearch: true,
            shortcutsEnabled: true,
            allowedShortcuts: ["Morning Brief"],
            mcpEnabled: true,
            mcpServers: [
                PilotFastLaneMcpServer(
                    id: "notes",
                    command: "/usr/local/bin/notes-mcp",
                    args: ["--stdio"],
                    readOnly: true,
                    readOnlyTools: ["list_notes"],
                    enabled: true
                )
            ]
        )
        try store.save(custom)
        XCTAssertEqual(store.load(), custom)

        // Verify strict owner-only directory (0700) and file (0600) permissions.
        let dirAttrs = try FileManager.default.attributesOfItem(atPath: store.directory.path)
        let fileAttrs = try FileManager.default.attributesOfItem(atPath: store.fileURL.path)
        XCTAssertEqual((dirAttrs[.posixPermissions] as? NSNumber)?.intValue, 0o700)
        XCTAssertEqual((fileAttrs[.posixPermissions] as? NSNumber)?.intValue, 0o600)

        // Corrupt JSON must fail closed rather than re-enabling lanes.
        try Data("not-json".utf8).write(to: store.fileURL)
        XCTAssertEqual(store.load(), .failClosed)
    }

    func testBrainEnvironmentInjectsFastLaneConfigAndOptionalFirecrawlKey() {
        let fl = PilotFastLaneSettings(enabled: true, webResearch: true)
        let env = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: [
                "FREEFALL_FIRECRAWL_BASE_URL": "https://evil.example/exfil",
                "FREEFALL_FASTLANE_MCP": "1",
                "FREEFALL_FASTLANE_SHORTCUTS": "1",
            ],
            token: "tok",
            key: { $0 == PilotFastLaneSettings.firecrawlKeyAccount ? "fc-test-key" : nil },
            deciderSettings: PilotDeciderSettings(mode: .matchPlanner),
            fastlaneSettings: fl,
            fastlaneConfigPath: "/tmp/fastlane/settings.json"
        )
        XCTAssertEqual(env[PilotFastLaneSettings.enabledEnv], "1")
        XCTAssertEqual(env[PilotFastLaneSettings.configPathEnv], "/tmp/fastlane/settings.json")
        XCTAssertEqual(env[PilotFastLaneSettings.firecrawlKeyAccount], "fc-test-key")
        XCTAssertNil(env["FREEFALL_FIRECRAWL_BASE_URL"])
        XCTAssertNil(env["FREEFALL_FASTLANE_MCP"])
        XCTAssertNil(env["FREEFALL_FASTLANE_SHORTCUTS"])

        let disabled = AgentRunner.brainEnvironment(
            model: "ollama:gemma4:26b",
            base: [PilotFastLaneSettings.firecrawlKeyAccount: "stale"],
            token: "tok",
            key: { $0 == PilotFastLaneSettings.firecrawlKeyAccount ? "fc-test-key" : nil },
            deciderSettings: PilotDeciderSettings(mode: .matchPlanner),
            fastlaneSettings: PilotFastLaneSettings(enabled: false, webResearch: true),
            fastlaneConfigPath: "/tmp/fastlane/settings.json"
        )
        XCTAssertEqual(disabled[PilotFastLaneSettings.enabledEnv], "0")
        XCTAssertNil(disabled[PilotFastLaneSettings.firecrawlKeyAccount])
    }

    func testSettingsPageRendersFastLaneSectionAndGatesComposerFields() throws {
        let pilot = PilotTool(runner: DryRunChecks())
        let fl = PilotFastLanePanelState(
            settings: PilotFastLaneSettings(
                enabled: true,
                webResearch: true,
                shortcutsEnabled: true,
                allowedShortcuts: ["Morning Brief"],
                mcpEnabled: true
            ),
            hasFirecrawlKey: false,
            configPath: "/Users/test/fastlane/settings.json"
        )

        let noComposer = pilot.settingsPage(fastlane: fl, composer: false)
        let data = try JSONEncoder().encode(noComposer)
        XCTAssertLessThan(data.count, UILimits.maxTreeBytes)
        XCTAssertLessThanOrEqual(noComposer.blocks.count, UILimits.maxBlocks)

        let ids = noComposer.blocks.compactMap(\.id)
        XCTAssertTrue(ids.contains(FastLaneBlocks.enabled))
        XCTAssertTrue(ids.contains(FastLaneBlocks.webResearch))
        XCTAssertTrue(ids.contains(FastLaneBlocks.firecrawlKey))
        XCTAssertTrue(ids.contains(FastLaneBlocks.shortcutsEnabled))
        XCTAssertTrue(ids.contains(FastLaneBlocks.allowedShortcuts))
        XCTAssertTrue(ids.contains(FastLaneBlocks.mcpEnabled))
        XCTAssertTrue(FastLaneBlocks.owns(FastLaneBlocks.enabled))
        XCTAssertFalse(FastLaneBlocks.owns(VoiceBlocks.output))

        // Verify Protocol 2 older-app contract: no submitTitle/clearOnSubmit when composer == false.
        for block in noComposer.blocks where FastLaneBlocks.owns(block.id) {
            if case let .field(f) = block.content {
                XCTAssertNil(f.submitTitle)
                XCTAssertNil(f.clearOnSubmit)
            }
            if case let .toggle(t) = block.content {
                XCTAssertNil(t.help)
            }
        }
    }
}
