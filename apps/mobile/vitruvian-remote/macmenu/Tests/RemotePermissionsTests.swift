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

    func testTheDragInAppIsTheOneMacOSHoldsResponsible() {
        let agentBinary = agentApp.path + "/Contents/MacOS/vitruvian-remote-agent"
        XCTAssertEqual(RemotePermissions.enclosingApp(ofPath: agentBinary)?.path, agentApp.path)
        // Child mode: the menu app runs the agent, so macOS holds the menu app responsible.
        let menuApp = "/Applications/VitruvianRemote.app/Contents/MacOS/VitruvianRemote"
        XCTAssertEqual(RemotePermissions.enclosingApp(ofPath: menuApp)?.path, "/Applications/VitruvianRemote.app")
        XCTAssertEqual(
            RemotePermissions.enclosingApp(ofPath: "/A.app/Contents/Library/LoginItems/B.app/Contents/MacOS/b")?.path,
            "/A.app/Contents/Library/LoginItems/B.app")
        XCTAssertEqual(
            RemotePermissions.enclosingApp(ofPath: "/System/Applications/Utilities/Terminal.app/Contents/MacOS/Terminal")?.path,
            "/System/Applications/Utilities/Terminal.app")
        XCTAssertNil(RemotePermissions.enclosingApp(ofPath: "/Users/x/.local/bin/vitruvian-remote-agent"))

        let installed: (String) -> Bool = { _ in true }
        let missing: (String) -> Bool = { _ in false }
        // The responsible app wins, even with the agent app installed.
        XCTAssertEqual(
            RemotePermissions.dragInAppURL(responsiblePath: menuApp, agentApp: agentApp, fileExists: installed)?.path,
            "/Applications/VitruvianRemote.app")
        // A bare responsible binary, or none known: the agent app, if it is there.
        XCTAssertEqual(
            RemotePermissions.dragInAppURL(
                responsiblePath: "/Users/x/.local/bin/vitruvian-remote-agent", agentApp: agentApp, fileExists: installed)?.path,
            agentApp.path)
        XCTAssertEqual(
            RemotePermissions.dragInAppURL(responsiblePath: nil, agentApp: agentApp, fileExists: installed)?.path,
            agentApp.path)
        XCTAssertNil(RemotePermissions.dragInAppURL(responsiblePath: nil, agentApp: agentApp, fileExists: missing))
    }

    func testAnOldAgentReadsTooOldAndADownOneNotRunning() async {
        let rows = RemotePermissions.requirements(agentAppURL: agentApp)
        let old = RemoteHelperSource { throw AgentClient.PermissionReportError(status: 404) }
        let oldReport = await old.statuses(for: rows)
        let down = RemoteHelperSource { throw URLError(.cannotConnectToHost) }
        let downReport = await down.statuses(for: rows)
        for row in rows {
            XCTAssertEqual(oldReport.statuses[row.id]?.overall, .unknown, row.id)
            XCTAssertEqual(oldReport.statuses[row.id]?.note, RemotePermissions.tooOldNote, row.id)
            XCTAssertEqual(downReport.statuses[row.id]?.overall, .unknown, row.id)
            XCTAssertEqual(downReport.statuses[row.id]?.note, "The helper isn't running", row.id)
        }
        XCTAssertEqual(RemotePermissions.tooOldNote, "This Mac helper is too old to report its permissions — update it")

        let working = RemoteHelperSource { try AgentClient.decodePermissionReport(Data(self.agentReport.utf8), status: 200) }
        let report = await working.statuses(for: rows)
        XCTAssertEqual(report.statuses["agent.screen_recording"]?.overall, .granted)
        XCTAssertNil(report.statuses["agent.screen_recording"]?.note)
    }

    func testFetchOutcomesTellAnOldAgentFromADownOne() async {
        XCTAssertEqual(AgentClient.permissionFetch(for: AgentClient.PermissionReportError(status: 404)), .tooOld)
        XCTAssertEqual(AgentClient.permissionFetch(for: AgentClient.PermissionReportError(status: 403)), .unreachable)
        XCTAssertEqual(AgentClient.permissionFetch(for: URLError(.cannotConnectToHost)), .unreachable)
        let client = AgentClient(baseURL: URL(string: "http://127.0.0.1:9")!, binaryURL: URL(fileURLWithPath: "/nonexistent"))
        let outcome = await client.fetchPermissions()
        XCTAssertEqual(outcome, .unreachable)
    }

    @MainActor
    func testFirstRunWaitsForAReportAndHappensOnce() throws {
        let model = RemotePermissionsModel(
            source: RemoteHelperSource { throw URLError(.cannotConnectToHost) }, agentApp: agentApp,
            fileExists: { _ in true })
        XCTAssertFalse(model.update(with: .unreachable))
        // An agent from before /v1/permissions: no window yet, so it isn't used up.
        XCTAssertFalse(model.update(with: .tooOld))
        let report = try AgentClient.decodePermissionReport(Data(agentReport.utf8), status: 200)
        XCTAssertTrue(model.update(with: .report(report)))
        XCTAssertFalse(model.update(with: .report(report)))
    }

    @MainActor
    func testRowsFollowTheAppMacOSHoldsResponsible() throws {
        let model = RemotePermissionsModel(
            source: RemoteHelperSource { throw URLError(.cannotConnectToHost) }, agentApp: agentApp,
            fileExists: { _ in true })
        XCTAssertEqual(model.appURL?.path, agentApp.path)
        XCTAssertEqual(helperApps(model.center), [agentApp.path])

        // Child mode: the agent reports the menu app as responsible.
        let child = HelperPermissionReport(
            services: [], responsiblePath: "/Applications/VitruvianRemote.app/Contents/MacOS/VitruvianRemote")
        let before = model.center
        _ = model.update(with: .report(child))
        XCTAssertFalse(model.center === before)
        XCTAssertEqual(helperApps(model.center), ["/Applications/VitruvianRemote.app"])
        // The rows' hints name the app from its location, as the package does.
        XCTAssertEqual(model.appURL?.deletingPathExtension().lastPathComponent, "VitruvianRemote")

        // Losing the agent for a moment keeps the rows where they are.
        let current = model.center
        _ = model.update(with: .unreachable)
        XCTAssertTrue(model.center === current)
        _ = model.update(with: .report(child))
        XCTAssertTrue(model.center === current)
    }

    @MainActor
    private func helperApps(_ center: PermissionCenter) -> Set<String> {
        Set(center.requirements.compactMap { requirement -> String? in
            guard case .helper(let url?) = requirement.origin else { return nil }
            return url.path
        })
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
        // The same set the vrelay connector declares: /v1/exec and the resume
        // endpoints run any program, so any of these prompts can be asked.
        XCTAssertEqual(keys, [
            "NSAppleEventsUsageDescription", "NSAudioCaptureUsageDescription", "NSBluetoothAlwaysUsageDescription",
            "NSCalendarsFullAccessUsageDescription", "NSCalendarsUsageDescription",
            "NSCalendarsWriteOnlyAccessUsageDescription", "NSCameraUsageDescription", "NSContactsUsageDescription",
            "NSDesktopFolderUsageDescription", "NSDocumentsFolderUsageDescription", "NSDownloadsFolderUsageDescription",
            "NSLocalNetworkUsageDescription", "NSLocationUsageDescription", "NSLocationWhenInUseUsageDescription",
            "NSMicrophoneUsageDescription", "NSNetworkVolumesUsageDescription", "NSPhotoLibraryUsageDescription",
            "NSRemindersFullAccessUsageDescription", "NSRemindersUsageDescription", "NSRemovableVolumesUsageDescription",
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
