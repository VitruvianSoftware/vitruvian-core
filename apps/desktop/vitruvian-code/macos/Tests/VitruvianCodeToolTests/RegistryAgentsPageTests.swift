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

import XCTest

import VitruvianCodeCore
import VitruvianCodeToolCore
import VitruvianToolKit
import VitruvianToolProtocol

/// The settings page's Agents section: the ACP registry's agents, added and
/// removed through the same list and engine code as the standalone app's
/// "Add from ACP Registry" picker. The registry and its downloads are fakes;
/// nothing reaches the network and nothing real installs.
@MainActor
final class RegistryAgentsPageTests: XCTestCase {
    private typealias Tests = VitruvianCodeToolTests

    private var folder: URL!
    private var state: String { folder.appendingPathComponent("state").path }
    private var rig: Tests.Rig!
    private var link: Tests.Link!
    private var settings: ToolSettings!
    private var engine: ToolEngine!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-code-agents-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        rig = Tests.Rig()
        link = Tests.Link()
        settings = ToolSettings(folder: folder)
        engine = ToolEngine(environment: rig.environment, host: settings)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: folder)
    }

    /// Two agents: OpenCode, a Mac binary, and one that needs uv, which this Mac lacks.
    private nonisolated static let index = """
    {"version": "1.0.0", "agents": [
      {"id": "opencode", "name": "OpenCode", "version": "2.4.1", "description": "The open source coding agent",
       "distribution": {"binary": {"darwin-aarch64": {"archive": "https://example.test/opencode", "cmd": "./opencode",
         "args": ["acp"]}}}},
      {"id": "pytool", "name": "Py Tool", "version": "1.0.0", "description": "",
       "distribution": {"uvx": {"package": "pytool==1.0.0"}}}
    ]}
    """

    private func installer(failDownload: Bool = false, index: String = RegistryAgentsPageTests.index) -> ACPRegistryInstaller {
        let host = ACPRegistryHost(
            fetch: { _, _, _ in Data(index.utf8) },
            download: { _, destination, _, _ in
                if failDownload { throw URLError(.cannotConnectToHost) }
                try "#!/bin/sh\necho agent\n".write(toFile: destination, atomically: true, encoding: .utf8)
                chmod(destination, 0o755)
                return "unchecked"
            },
            run: { _, _, _, _, _ in .init(status: 127, stdout: "") },
            findProgram: { _, _ in nil })
        return ACPRegistryInstaller(stateDirectory: state, host: host, environment: ["PATH": "/usr/bin:/bin"],
                                    platformTarget: "darwin-aarch64")
    }

    private func tool(_ list: ACPRegistryAgentList?) -> VitruvianCodeTool {
        VitruvianCodeTool(parts: .init(link: link, settings: settings, engine: engine, window: Tests.Window(),
                                       registry: list))
    }

    private func page(_ tool: VitruvianCodeTool) throws -> UITree {
        try XCTUnwrap(tool.pagePreview(VitruvianCodeTool.settingsPanel))
    }

    private func agentRows(_ tree: UITree) -> [UIListRow] {
        guard case .list(let list)? = tree.blocks.first(where: { $0.id == Pages.Block.agents })?.content else { return [] }
        return list.rows
    }

    private func buttonTitle(_ tree: UITree, _ id: String) -> String? {
        guard case .button(let button)? = tree.blocks.first(where: { $0.id == id })?.content else { return nil }
        return button.title.text(for: "en")
    }

    private func captions(_ tree: UITree) -> [String] {
        tree.blocks.compactMap { block in
            if case .text(let text) = block.content { return text.text.text(for: "en") }
            return nil
        }
    }

    private func tap(_ tool: VitruvianCodeTool, _ block: String, row: String? = nil) async {
        _ = tool.settingsEvent(PanelEvent(block: block, kind: .tap, value: row.map { .string($0) }))
        await tool.agentWork?.value
    }

    func testTheSettingsPageListsTheRegistrysAgentsWithVersionAndState() async throws {
        let tool = tool(ACPRegistryAgentList(installer: installer()))
        _ = tool.settingsPage()
        await tool.agentWork?.value

        let tree = try page(tool)
        XCTAssertTrue(tree.blocks.contains { block in
            if case .heading(let heading) = block.content { return heading.text.text(for: "en") == "Agents" }
            return false
        }, "the Agents section is on the page")
        let rows = agentRows(tree)
        XCTAssertEqual(rows.map(\.id), ["opencode", "pytool"])
        XCTAssertEqual(rows.map { $0.title.text(for: "en") }, ["OpenCode", "Py Tool"])
        XCTAssertEqual(rows.map { $0.subtitle?.text(for: "en") }, ["2.4.1", "1.0.0"], "each with its version")
        XCTAssertEqual(rows.map { $0.trailing?.text(for: "en") }, ["Not added", "Needs uv"])
        XCTAssertNil(buttonTitle(tree, Pages.Block.addAgent), "nothing is added before an agent is picked")
        XCTAssertFalse(FileManager.default.fileExists(atPath: state + "/agents"), "listing installs nothing")
        XCTAssertTrue(link.rendered.contains { $0.panel == VitruvianCodeTool.settingsPanel },
                      "the open page is drawn again once the list has loaded")

        _ = tool.settingsEvent(PanelEvent(block: Pages.Block.agentSearch, kind: .change, value: .string("py")))
        XCTAssertEqual(agentRows(try page(tool)).map(\.id), ["pytool"], "the search filters the list")
    }

    func testAddingSavesTheProviderThePickerSavesAndRemovingTakesItAway() async throws {
        let list = ACPRegistryAgentList(installer: installer())
        let tool = tool(list)
        _ = tool.settingsPage()
        await tool.agentWork?.value

        await tap(tool, Pages.Block.agents, row: "opencode")
        XCTAssertEqual(buttonTitle(try page(tool), Pages.Block.addAgent), "Add OpenCode")
        await tap(tool, Pages.Block.addAgent)

        let saved = try XCTUnwrap(settings.savedProviders.first { $0.registryAgent != nil }, "a provider was saved")
        // What the standalone's picker saves: ACPRegistryAgentList.add's provider for this agent,
        // named apart from the built-in OpenCode, kept in the host's saved providers.
        let agent = try XCTUnwrap(list.agents.first { $0.id == "opencode" })
        let pickerScratch = folder.appendingPathComponent("picker").path
        let pickerList = ACPRegistryAgentList(installer: ACPRegistryInstaller(
            stateDirectory: pickerScratch, host: ACPRegistryHost(
                fetch: { _, _, _ in Data(Self.index.utf8) },
                download: { _, destination, _, _ in
                    try "#!/bin/sh\n".write(toFile: destination, atomically: true, encoding: .utf8)
                    chmod(destination, 0o755)
                    return "unchecked"
                },
                run: { _, _, _, _, _ in .init(status: 127, stdout: "") }, findProgram: { _, _ in nil }),
            environment: [:], platformTarget: "darwin-aarch64"))
        let picked = await pickerList.add(agent, existing: VitruvianCodeCLIProvider.available(saved: []))
        let expected = try XCTUnwrap(picked)
        var sameID = expected
        sameID.id = saved.id
        XCTAssertEqual(saved, sameID)
        XCTAssertEqual(saved.name, "OpenCode (ACP)")
        XCTAssertEqual(saved.connection, .acp)
        XCTAssertEqual(saved.registryAgent, VitruvianCodeRegistryAgent(agentID: "opencode", version: "2.4.1"))
        XCTAssertTrue(engine.providers.contains(saved), "the chat can pick it")
        XCTAssertNotNil(ACPRegistryInstaller.installedReceipt(stateDirectory: state, agentID: "opencode", version: "2.4.1"))

        let added = try page(tool)
        XCTAssertEqual(agentRows(added).first?.trailing?.text(for: "en"), "Added")
        XCTAssertNil(buttonTitle(added, Pages.Block.addAgent))
        XCTAssertEqual(buttonTitle(added, Pages.Block.removeAgent), "Remove OpenCode")

        await tap(tool, Pages.Block.removeAgent)
        XCTAssertFalse(settings.savedProviders.contains { $0.registryAgent != nil }, "the provider is gone")
        XCTAssertNil(ACPRegistryInstaller.installedReceipt(stateDirectory: state, agentID: "opencode", version: "2.4.1"),
                     "and its installed copy with it")
        XCTAssertEqual(agentRows(try page(tool)).first?.trailing?.text(for: "en"), "Not added")
    }

    /// Claude Code on Claude ACP keeps the adapter's version on the built-in provider, so the
    /// registry offers "Update" for claude-acp. Moving it to the listed version must still work
    /// through the shared engine code, as it did in the standalone's picker.
    func testUpdatingTheClaudeACPAdapterMovesTheBuiltInClaudeProvider() async throws {
        let index = """
        {"version": "1.0.0", "agents": [
          {"id": "claude-acp", "name": "Claude ACP", "version": "0.114.0", "description": "",
           "distribution": {"binary": {"darwin-aarch64": {"archive": "https://example.test/claude-acp",
             "cmd": "./claude-acp", "args": []}}}}
        ]}
        """
        var claude = VitruvianCodeCLIProvider.claude
        claude.connection = .claudeACP
        claude.registryAgent = .init(agentID: "claude-acp", version: "0.113.0")
        settings.savedProviders = [claude]
        engine.providersChanged()

        let list = ACPRegistryAgentList(installer: installer(index: index))
        await list.load()
        let agent = try XCTUnwrap(list.agents.first)
        XCTAssertEqual(list.status(of: agent, providers: engine.providers),
                       .updateAvailable(installed: "0.113.0", latest: "0.114.0"))

        let moved = await engine.updateRegistryAgent(agent, with: list)
        XCTAssertEqual(moved?.id, claude.id, "the built-in Claude Code provider is the one moved")
        let now = try XCTUnwrap(engine.providers.first { $0.id == claude.id })
        XCTAssertEqual(now.registryAgent?.version, "0.114.0")
        XCTAssertEqual(now.connection, .claudeACP)
    }

    func testAFailedInstallSavesNothingAndSaysWhyOnThePage() async throws {
        let tool = tool(ACPRegistryAgentList(installer: installer(failDownload: true)))
        _ = tool.settingsPage()
        await tool.agentWork?.value
        await tap(tool, Pages.Block.agents, row: "opencode")
        await tap(tool, Pages.Block.addAgent)

        XCTAssertTrue(settings.savedProviders.isEmpty, "nothing saved")
        let tree = try page(tool)
        let row = try XCTUnwrap(agentRows(tree).first)
        let error = try XCTUnwrap(row.subtitle?.text(for: "en"))
        XCTAssertNotEqual(error, "2.4.1", "the row shows why it failed")
        XCTAssertTrue(captions(tree).contains(error), "and so does the picked agent's detail")
        XCTAssertEqual(buttonTitle(tree, Pages.Block.addAgent), "Add OpenCode", "it can be tried again")
    }

    func testWithoutARegistryThePageHasNoAgentsSection() throws {
        let tool = tool(nil)
        _ = tool.settingsPage()
        let tree = try page(tool)
        XCTAssertNil(tree.blocks.first { $0.id == Pages.Block.agents })
        XCTAssertNil(tool.registryAgents())
    }
}
