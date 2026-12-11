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
import XCTest

import MacPermissions
import VitruvianCodePermissions

/// Code starts AI agents as its own child processes, so macOS asks on Code's
/// behalf for anything an agent touches. These tests hold the rows the step
/// shows, and the usage strings and entitlements without which macOS refuses
/// an agent silently.
final class CodePermissionsTests: XCTestCase {
    func testRequirements() {
        let rows = CodePermissions.requirements()
        XCTAssertEqual(rows.map(\.permission), [
            .fullDiskAccess, .desktopFolder, .documentsFolder, .downloadsFolder,
            .automation, .notifications, .screenRecording, .localNetwork,
        ])
        XCTAssertEqual(rows.filter(\.isOptional).map(\.permission), [.fullDiskAccess, .screenRecording, .localNetwork])
        let automation = rows.first { $0.permission == .automation }
        XCTAssertEqual(automation?.automationTargets, [
            AutomationTarget(bundleID: "com.apple.systemevents", name: "System Events"),
            AutomationTarget(bundleID: "com.apple.finder", name: "Finder"),
        ])
        for row in rows {
            XCTAssertFalse(row.reason.isEmpty, "\(row.permission) has a reason")
            XCTAssertTrue(row.automationTargets.isEmpty || row.permission == .automation,
                          "\(row.permission) names no Automation targets")
        }
        // Code declares no Bonjour service, so the Local Network row reads
        // "can't check from here" rather than browsing to find out.
        XCTAssertNil(rows.first { $0.permission == .localNetwork }?.bonjourServiceType)
    }

    func testInfoPlistDeclaresEveryChildResource() throws {
        let plist = try resource("Info.plist")
        let childKeys = [
            "NSDesktopFolderUsageDescription",
            "NSDocumentsFolderUsageDescription",
            "NSDownloadsFolderUsageDescription",
            "NSNetworkVolumesUsageDescription",
            "NSRemovableVolumesUsageDescription",
            "NSCameraUsageDescription",
            "NSMicrophoneUsageDescription",
            "NSContactsUsageDescription",
            "NSCalendarsUsageDescription",
            "NSCalendarsFullAccessUsageDescription",
            "NSCalendarsWriteOnlyAccessUsageDescription",
            "NSRemindersUsageDescription",
            "NSRemindersFullAccessUsageDescription",
            "NSPhotoLibraryUsageDescription",
            "NSLocationUsageDescription",
            "NSBluetoothAlwaysUsageDescription",
            "NSAudioCaptureUsageDescription",
            "NSSpeechRecognitionUsageDescription",
            "NSAppleEventsUsageDescription",
        ]
        for key in childKeys {
            let value = plist[key] as? String
            XCTAssertNotNil(value, "Info.plist declares \(key)")
            XCTAssertTrue(value?.contains("Vitruvian Code does not") == true,
                          "\(key) says Vitruvian Code itself does not use it: \(value ?? "missing")")
        }
        // Code itself reaches dev servers too, so this one names both.
        let localNetwork = plist["NSLocalNetworkUsageDescription"] as? String
        XCTAssertNotNil(localNetwork, "Info.plist declares NSLocalNetworkUsageDescription")
        XCTAssertTrue(localNetwork?.contains("AI agents") == true, localNetwork ?? "missing")
        // No Bonjour type: declaring one only to make the row checkable would
        // claim a service Code doesn't offer.
        XCTAssertNil(plist["NSBonjourServices"])
    }

    /// Every row's ask works: macOS needs the row's usage key before it asks.
    func testInfoPlistDeclaresTheKeysEveryRowNeeds() throws {
        let plist = try resource("Info.plist")
        for row in CodePermissions.requirements() {
            for key in row.permission.usageDescriptionKeys {
                XCTAssertNotNil(plist[key] as? String, "\(row.permission) needs \(key)")
            }
        }
    }

    func testEntitlements() throws {
        let entitlements = try resource("VitruvianCode.entitlements")
        for key in [
            "com.apple.security.device.camera",
            "com.apple.security.device.audio-input",
            "com.apple.security.personal-information.addressbook",
            "com.apple.security.personal-information.calendars",
            "com.apple.security.personal-information.location",
            "com.apple.security.personal-information.photos-library",
            "com.apple.security.automation.apple-events",
        ] {
            XCTAssertEqual(entitlements[key] as? Bool, true, "\(key) is on")
        }
    }

    /// A file of `Resources/`, from the test's runfiles under Bazel or beside
    /// the tests under SwiftPM (the mirror lays Resources/ out beside Tests/).
    private func resource(_ name: String, filePath: String = #filePath) throws -> [String: Any] {
        let relative = "apps/desktop/vitruvian-code/macos/Resources/\(name)"
        var candidates: [String] = []
        let environment = ProcessInfo.processInfo.environment
        if let runfiles = environment["TEST_SRCDIR"] {
            for workspace in [environment["TEST_WORKSPACE"], "_main"].compactMap({ $0 }) {
                candidates.append("\(runfiles)/\(workspace)/\(relative)")
            }
        }
        let tests = (filePath as NSString).deletingLastPathComponent
        candidates.append((tests as NSString).deletingLastPathComponent + "/Resources/\(name)")
        let path = try XCTUnwrap(candidates.first { FileManager.default.fileExists(atPath: $0) },
                                 "could not find Resources/\(name) in \(candidates)")
        let data = try Data(contentsOf: URL(fileURLWithPath: path))
        let plist = try PropertyListSerialization.propertyList(from: data, format: nil)
        return try XCTUnwrap(plist as? [String: Any], "Resources/\(name) is a dictionary")
    }
}
