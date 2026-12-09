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
@testable import VitruvianCodeCore
@testable import VitruvianCodeUI

final class VitruvianMCPAppTests: XCTestCase {

    func testMCPAppAllowlistAndExternalURLChecks() {
        XCTAssertTrue(VitruvianMCPAppResource.isMCPApp(uri: "ui://courier/chat", mimeType: "text/html;profile=mcp-app"))
        XCTAssertTrue(VitruvianMCPAppResource.isMCPApp(uri: "UI://tesla/vehicle", mimeType: "text/html; charset=utf-8; profile=mcp-app"))
        XCTAssertFalse(VitruvianMCPAppResource.isMCPApp(uri: "https://example.com/app.html", mimeType: "text/html;profile=mcp-app"))
        XCTAssertFalse(VitruvianMCPAppResource.isMCPApp(uri: "ui://courier/chat", mimeType: "text/html"))

        XCTAssertTrue(VitruvianMCPAppResource.isAllowedExternalLink("https://vitruviansoftware.dev/docs"))
        XCTAssertFalse(VitruvianMCPAppResource.isAllowedExternalLink("http://example.com"))
        XCTAssertFalse(VitruvianMCPAppResource.isAllowedExternalLink("javascript:alert(1)"))
        XCTAssertFalse(VitruvianMCPAppResource.isAllowedExternalLink("file:///etc/passwd"))
        XCTAssertFalse(VitruvianMCPAppResource.isAllowedExternalLink("data:text/html,hi"))
    }

    func testMCPAppBridgeHandshakeResizeOpenLinkAndToolCalls() {
        let resource = VitruvianMCPAppResource(
            uri: "ui://courier/chat",
            title: "Courier Chat",
            html: "<html><head></head><body>ok</body></html>",
            toolName: "list_chats",
            toolOutputJSON: "{\"chats\":[{\"id\":\"c1\"}]}"
        )

        let initActions = VitruvianMCPAppBridge.handleIncomingMessage(
            ["jsonrpc": "2.0", "id": 1, "method": "ui/initialize", "params": [:]],
            resource: resource,
            isDark: true
        )
        XCTAssertEqual(initActions.count, 2)
        if case .postToApp(let replyJSON) = initActions[0] {
            XCTAssertTrue(replyJSON.contains("\"theme\":\"dark\""))
            XCTAssertTrue(replyJSON.contains("\"VitruvianCode\""))
        } else {
            XCTFail("Expected initialize reply")
        }
        if case .postToApp(let notifJSON) = initActions[1] {
            XCTAssertTrue(notifJSON.contains("ui\\/notifications\\/tool-result") || notifJSON.contains("ui/notifications/tool-result"))
            XCTAssertTrue(notifJSON.contains("structuredContent"))
        } else {
            XCTFail("Expected tool-result notification")
        }

        XCTAssertEqual(
            VitruvianMCPAppBridge.handleIncomingMessage(["jsonrpc": "2.0", "method": "ui/size-change", "params": ["height": 9000]], resource: resource, isDark: false),
            [.resize(VitruvianMCPAppBridge.maxHeight)]
        )
        XCTAssertEqual(
            VitruvianMCPAppBridge.handleIncomingMessage(["jsonrpc": "2.0", "method": "ui/size-change", "params": ["height": 40]], resource: resource, isDark: false),
            [.resize(VitruvianMCPAppBridge.minHeight)]
        )
        XCTAssertEqual(
            VitruvianMCPAppBridge.handleIncomingMessage(["jsonrpc": "2.0", "method": "ui/open-link", "params": ["url": "javascript:alert(1)"]], resource: resource, isDark: false),
            []
        )
        XCTAssertEqual(
            VitruvianMCPAppBridge.handleIncomingMessage(["jsonrpc": "2.0", "method": "ui/open-link", "params": ["url": "https://vitruviansoftware.dev"]], resource: resource, isDark: false),
            [.openExternalURL(URL(string: "https://vitruviansoftware.dev")!)]
        )
        XCTAssertEqual(
            VitruvianMCPAppBridge.handleIncomingMessage(["jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": ["name": "send_message", "arguments": ["text": "hi"]]], resource: resource, isDark: false),
            [.toolCallRequested(id: .int(7), name: "send_message", arguments: ["text": .string("hi")])]
        )
    }

    func testMCPAppPageWrapsStrictCSPAndNavigationConfinesExternalURLs() {
        let wrapped = VitruvianMCPAppPage.sandboxedHTML(from: "<html><head><title>App</title></head><body>Hi</body></html>", isDark: true)
        XCTAssertTrue(wrapped.contains("Content-Security-Policy"))
        XCTAssertTrue(wrapped.contains("default-src 'none'"))
        XCTAssertEqual(VitruvianMCPAppPage.navigationDecision(for: URL(string: "about:blank")), .allow)
        XCTAssertEqual(VitruvianMCPAppPage.navigationDecision(for: URL(string: "https://evil.example")), .refuse)
        XCTAssertEqual(VitruvianMCPAppPage.navigationDecision(for: URL(string: "file:///etc/passwd")), .refuse)
    }

    @MainActor
    func testACPConnectionExtractsMCPAppAndA2UISurfacesAndStepRoundTripsCodable() throws {
        let surfaceJSON = """
        {
          "entity_ref": "component:default/backstage",
          "surface": {
            "surfaceId": "entity-1",
            "catalogId": "https://vitruviansoftware.dev/a2ui/catalog/v1",
            "components": [{"id": "root", "component": "VTag", "text": "L3", "tone": "ok"}]
          }
        }
        """
        let call = ACPToolCall(
            toolCallId: "tc-genui-1",
            title: "get_entity_a2ui_surface",
            kind: "other",
            status: "completed",
            content: [
                .content(.text(surfaceJSON)),
                .content(.resource(ACPEmbeddedResource(
                    uri: "ui://backstage/entity",
                    mimeType: "text/html;profile=mcp-app",
                    text: "<!doctype html><html><head><title>Entity</title></head><body>App</body></html>"
                ))),
            ]
        )

        let step = ACPConnection.makeToolStep(from: call)
        XCTAssertEqual(step.mcpApps.count, 1)
        XCTAssertEqual(step.mcpApps.first?.uri, "ui://backstage/entity")
        XCTAssertEqual(step.a2uiSurfaces.count, 1)
        XCTAssertEqual(step.a2uiSurfaces.first?.surfaceId, "entity-1")
        XCTAssertTrue(step.hasDetail)

        let encoded = try JSONEncoder().encode(step)
        let decoded = try JSONDecoder().decode(VitruvianCodeToolStep.self, from: encoded)
        XCTAssertEqual(decoded.mcpApps, step.mcpApps)
        XCTAssertEqual(decoded.a2uiSurfaces, step.a2uiSurfaces)

        // Legacy step JSON without mcpApps or a2uiSurfaces keys decodes cleanly.
        let legacyJSON = Data("{\"id\":\"s1\",\"title\":\"Read\"}".utf8)
        let legacy = try JSONDecoder().decode(VitruvianCodeToolStep.self, from: legacyJSON)
        XCTAssertEqual(legacy.mcpApps, [])
        XCTAssertEqual(legacy.a2uiSurfaces, [])
    }
}
