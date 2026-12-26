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
import VrelaySetupCore
import XCTest

final class VrelayRequirementsTests: XCTestCase {
    let app = URL(fileURLWithPath: "/Applications/Vitruvian Desktop Relay.app", isDirectory: true)

    @MainActor
    func testTheSevenRowsInOrderWithTheirIDs() {
        let rows = VrelayRequirements.all(appURL: app)
        XCTAssertEqual(
            rows.map(\.permission),
            [.desktopFolder, .documentsFolder, .downloadsFolder, .automation, .accessibility, .screenRecording, .fullDiskAccess])
        XCTAssertEqual(
            rows.map(\.id),
            [
                "vrelay.desktop", "vrelay.documents", "vrelay.downloads", "vrelay.applescript", "vrelay.accessibility",
                "vrelay.screen_recording", "vrelay.full_disk_access",
            ])
        XCTAssertEqual(PermissionCenter.duplicateIDs(in: rows), [])
    }

    func testOnlyTheFoldersAndAppleScriptCanBeAskedThroughTheAgent() {
        let rows = VrelayRequirements.all(appURL: app)
        XCTAssertEqual(
            rows.filter(\.helperCanAsk).map(\.id),
            ["vrelay.desktop", "vrelay.documents", "vrelay.downloads", "vrelay.applescript"])
        // Accessibility, Screen Recording and Full Disk Access open their pane instead.
        XCTAssertEqual(rows.filter { !$0.helperCanAsk }.map(\.permission), [.accessibility, .screenRecording, .fullDiskAccess])
    }

    func testOptionalRows() {
        let rows = VrelayRequirements.all(appURL: app)
        XCTAssertEqual(rows.filter { !$0.isOptional }.map(\.id), ["vrelay.desktop", "vrelay.documents", "vrelay.downloads"])
    }

    func testReasonsAreTheSpecsCopy() {
        let reasons = VrelayRequirements.all(appURL: app).map(\.reason)
        XCTAssertEqual(
            reasons,
            [
                "So AI apps can read and save files on your Desktop.",
                "So AI apps can read and save files in Documents.",
                "So AI apps can read and save files in Downloads.",
                "Lets AI apps control other apps with AppleScript.",
                "Lets AI apps press keys and click for you. This also lets them read what apps show.",
                "Lets AI apps see your screen.",
                "Reaches everything, including Mail, Messages and other apps' data. Most people should leave this off.",
            ])
    }

    func testEveryRowIsReadFromTheAgentAndDragsTheOuterApp() {
        for row in VrelayRequirements.all(appURL: app) {
            guard case .helper(let appURL) = row.origin else {
                return XCTFail("\(row.id) would be read from the setup app, which holds none of these")
            }
            XCTAssertEqual(appURL, app, row.id)
        }
    }

    func testAutomationTargetsSystemEvents() throws {
        let row = try XCTUnwrap(VrelayRequirements.all(appURL: app).first { $0.permission == .automation })
        XCTAssertEqual(row.automationTargets, [AutomationTarget(bundleID: "com.apple.systemevents", name: "System Events")])
    }

    func testAskKeysAreOnlyForWhatTheAgentCanAsk() {
        XCTAssertEqual(VrelayRequirements.askKey(for: .desktopFolder), "desktop_folder")
        XCTAssertEqual(VrelayRequirements.askKey(for: .documentsFolder), "documents_folder")
        XCTAssertEqual(VrelayRequirements.askKey(for: .downloadsFolder), "downloads_folder")
        XCTAssertEqual(VrelayRequirements.askKey(for: .automation), "automation")
        XCTAssertNil(VrelayRequirements.askKey(for: .accessibility))
        XCTAssertNil(VrelayRequirements.askKey(for: .screenRecording))
        XCTAssertNil(VrelayRequirements.askKey(for: .fullDiskAccess))
    }

    /// The other half is in the connector's `permissions_tests.rs`: `vrelay` takes every key in the file.
    /// Both sides once tested only their own names, and every ask button here did nothing.
    func testTheRowsAskWithTheKeysInTheSharedFile() throws {
        let file = try XCTUnwrap(
            candidates(for: "apps/suites/vitruvian-relay/connector/setup/ask-keys.list").lazy
                .compactMap { try? String(contentsOf: $0, encoding: .utf8) }.first)
        let rows = VrelayRequirements.all(appURL: app).filter(\.helperCanAsk)
        XCTAssertEqual(
            rows.map { VrelayRequirements.askKey(for: $0.permission) },
            file.split(whereSeparator: \.isNewline).map(String.init))
    }

    // MARK: Info.plist

    func testInfoPlistIsARegularAppWithTheSetupBundleID() throws {
        let plist = try plist(named: "apps/suites/vitruvian-relay/connector/setup/Info.plist")
        XCTAssertEqual(plist["CFBundleIdentifier"] as? String, "dev.vitruvian.vrelay.setup")
        XCTAssertEqual(plist["LSUIElement"] as? Bool, false)
        XCTAssertEqual(plist["LSMinimumSystemVersion"] as? String, "14.0")
        XCTAssertEqual(plist["CFBundleIconFile"] as? String, "AppIcon")
        // It asks macOS for nothing, so it holds no usage descriptions.
        XCTAssertEqual(plist.keys.filter { $0.hasSuffix("UsageDescription") }, [])
    }

    /// Where a file of the repository may be: the runfiles under Bazel, or the tree.
    private func candidates(for path: String) -> [URL] {
        var candidates: [URL] = []
        let env = ProcessInfo.processInfo.environment
        if let root = env["TEST_SRCDIR"], let ws = env["TEST_WORKSPACE"] {
            candidates.append(URL(fileURLWithPath: root).appendingPathComponent(ws).appendingPathComponent(path))
        }
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<10 {
            candidates.append(dir.appendingPathComponent(path))
            dir.deleteLastPathComponent()
        }
        return candidates
    }

    private func plist(named path: String) throws -> [String: Any] {
        let dictionary = candidates(for: path).lazy.compactMap { NSDictionary(contentsOf: $0) as? [String: Any] }.first
        return try XCTUnwrap(dictionary, "\(path) not found")
    }
}
