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
import MacPermissions
import RemoteMenuCore
import XCTest

final class RemotePermissionsTests: XCTestCase {
    let agentApp = URL(
        fileURLWithPath: "/Users/x/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app")

    // Written by the agent's PermissionsReport::to_json (macagent/rs/src/permissions.rs),
    // whose exact output its tests pin, in the order the agent lists them.
    let agentReport = #"{"services":[{"service":"full_disk_access","status":"denied"},{"service":"screen_recording","status":"granted"},{"service":"accessibility","status":"not_determined"},{"service":"automation","status":"unknown"},{"service":"local_network","status":"unknown"}],"responsible_path":"/Users/x/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app/Contents/MacOS/vitruvian-remote-agent"}"#

    @MainActor
    func testEveryRowIsTheAgentsAndReadFromIt() throws {
        let rows = RemotePermissions.requirements(agentAppURL: agentApp)
        XCTAssertEqual(rows.map(\.permission), [.screenRecording, .accessibility, .fullDiskAccess, .automation, .localNetwork])
        XCTAssertEqual(rows.filter(\.isOptional).map(\.permission), [.fullDiskAccess, .localNetwork])
        for row in rows {
            guard case .helper(let appURL) = row.origin else {
                return XCTFail("\(row.id) would be read from the menu app, which holds none of these")
            }
            XCTAssertEqual(appURL, agentApp, row.id)
            XCTAssertTrue(row.id.hasPrefix("agent."), row.id)
            XCTAssertFalse(row.reason.isEmpty, row.id)
        }
        let automation = try XCTUnwrap(rows.first { $0.permission == .automation })
        XCTAssertEqual(automation.automationTargets, [AutomationTarget(bundleID: "com.apple.systemevents", name: "System Events")])
        XCTAssertEqual(PermissionCenter.duplicateIDs(in: rows), [])
    }

    func testTheDraggableAppIsTheOneAroundTheAgentBinary() {
        XCTAssertEqual(
            RemotePermissions.agentAppURL(forAgentBinary: agentApp.appendingPathComponent("Contents/MacOS/vitruvian-remote-agent"))?.path,
            agentApp.path)
        // The menu app's own copy runs as its child, so the menu app is the one macOS asks about.
        XCTAssertEqual(
            RemotePermissions.agentAppURL(
                forAgentBinary: URL(fileURLWithPath: "/Applications/VitruvianRemote.app/Contents/MacOS/vitruvian-remote-agent"))?.path,
            "/Applications/VitruvianRemote.app")
        // A bare binary from an install before the app: nothing to drag.
        XCTAssertNil(RemotePermissions.agentAppURL(forAgentBinary: URL(fileURLWithPath: "/Users/x/.local/bin/vitruvian-remote-agent")))
    }

    func testTheAgentsReportDecodes() throws {
        let report = try AgentClient.decodePermissionReport(Data(agentReport.utf8), status: 200)
        XCTAssertEqual(report.status(for: .fullDiskAccess), .denied)
        XCTAssertEqual(report.status(for: .screenRecording), .granted)
        XCTAssertEqual(report.status(for: .accessibility), .notDetermined)
        XCTAssertEqual(report.status(for: .automation), .unknown)
        XCTAssertEqual(report.status(for: .localNetwork), .unknown)
        XCTAssertEqual(
            report.responsiblePath,
            "/Users/x/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app/Contents/MacOS/vitruvian-remote-agent")

        // A refusal or an older agent without the route is "can't check", not a report.
        XCTAssertThrowsError(try AgentClient.decodePermissionReport(
            Data(#"{"error":"permissions are only answered on this Mac"}"#.utf8), status: 403))
        XCTAssertThrowsError(try AgentClient.decodePermissionReport(Data(#"{"error":"not found"}"#.utf8), status: 404))
    }

    func testRowsReadCantCheckWhileTheAgentIsDown() async {
        // Nothing listens on the discard port, so the fetch fails at once.
        let client = AgentClient(baseURL: URL(string: "http://127.0.0.1:9")!, binaryURL: URL(fileURLWithPath: "/nonexistent"))
        let rows = RemotePermissions.requirements(agentAppURL: agentApp)
        let report = await RemotePermissions.helperSource(client: client).statuses(for: rows)
        for row in rows {
            XCTAssertEqual(report.statuses[row.id]?.overall, .unknown, row.id)
            XCTAssertEqual(report.statuses[row.id]?.note, "The helper isn't running", row.id)
        }
    }

    func testInfoPlistCoversEveryRowAndMatchesTheAgentApp() throws {
        let menu = try plist(named: "apps/mobile/vitruvian-remote/macmenu/Resources/Info.plist")
        let rows = RemotePermissions.requirements(agentAppURL: agentApp)
        XCTAssertEqual(missingUsageDescriptionKeys(for: rows, infoDictionary: menu), [])

        // When the menu app runs the agent as its child, macOS asks on the
        // menu app's behalf, so it carries the agent app's reasons word for word.
        let agent = try plist(named: "apps/mobile/vitruvian-remote/macagent/Resources/AgentInfo.plist")
        let keys = agent.keys.filter { $0.hasPrefix("NS") && $0.hasSuffix("UsageDescription") }.sorted()
        XCTAssertEqual(keys, [
            "NSAppleEventsUsageDescription", "NSCameraUsageDescription", "NSDesktopFolderUsageDescription",
            "NSDocumentsFolderUsageDescription", "NSDownloadsFolderUsageDescription", "NSLocalNetworkUsageDescription",
            "NSMicrophoneUsageDescription",
        ])
        for key in keys {
            XCTAssertEqual(menu[key] as? String, agent[key] as? String, key)
        }
    }

    /// A plist from the runfiles under Bazel, or from the tree.
    private func plist(named path: String) throws -> [String: Any] {
        var candidates: [URL] = []
        let env = ProcessInfo.processInfo.environment
        if let root = env["TEST_SRCDIR"], let ws = env["TEST_WORKSPACE"] {
            candidates.append(URL(fileURLWithPath: root).appendingPathComponent(ws).appendingPathComponent(path))
        }
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            candidates.append(dir.appendingPathComponent(path))
            dir.deleteLastPathComponent()
        }
        let dictionary = candidates.lazy.compactMap { NSDictionary(contentsOf: $0) as? [String: Any] }.first
        return try XCTUnwrap(dictionary, "\(path) not found")
    }
}
