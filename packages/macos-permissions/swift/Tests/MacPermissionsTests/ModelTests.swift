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

import MacPermissions
import XCTest

/// The permission model: names, wire values, Settings panes, usage keys.
final class ModelTests: XCTestCase {
    func testPreflightMapping() {
        XCTAssertEqual(PermissionStatus(preflightValue: 0), .granted)
        XCTAssertEqual(PermissionStatus(preflightValue: 1), .denied)
        XCTAssertEqual(PermissionStatus(preflightValue: 2), .notDetermined)
        XCTAssertEqual(PermissionStatus(preflightValue: -1), .unknown)
        XCTAssertEqual(PermissionStatus(preflightValue: 7), .unknown)
    }

    func testEveryPermissionHasAPaneURL() {
        for permission in MacPermission.allCases {
            XCTAssertEqual(permission.settingsURL.scheme, "x-apple.systempreferences", "\(permission)")
        }
        XCTAssertEqual(
            MacPermission.notifications.settingsURL.absoluteString,
            "x-apple.systempreferences:com.apple.Notifications-Settings.extension")
        let suffixes: [MacPermission: String] = [
            .fullDiskAccess: "?Privacy_AllFiles",
            .screenRecording: "?Privacy_ScreenCapture",
            .localNetwork: "?Privacy_LocalNetwork",
            .inputMonitoring: "?Privacy_ListenEvent",
            .desktopFolder: "?Privacy_FilesAndFolders",
            .documentsFolder: "?Privacy_FilesAndFolders",
            .downloadsFolder: "?Privacy_FilesAndFolders",
        ]
        for (permission, suffix) in suffixes {
            XCTAssertTrue(permission.settingsURL.absoluteString.hasSuffix(suffix), "\(permission)")
        }
    }

    func testTCCServicesOnlyWhereReliable() {
        let expected: [MacPermission: String] = [
            .fullDiskAccess: "kTCCServiceSystemPolicyAllFiles",
            .desktopFolder: "kTCCServiceSystemPolicyDesktopFolder",
            .documentsFolder: "kTCCServiceSystemPolicyDocumentsFolder",
            .downloadsFolder: "kTCCServiceSystemPolicyDownloadsFolder",
        ]
        for permission in MacPermission.allCases {
            XCTAssertEqual(permission.tccService, expected[permission], "\(permission)")
        }
    }

    func testUsageKeys() {
        XCTAssertEqual(MacPermission.camera.usageDescriptionKeys, ["NSCameraUsageDescription"])
        XCTAssertEqual(MacPermission.calendars.usageDescriptionKeys, ["NSCalendarsFullAccessUsageDescription"])
        XCTAssertEqual(MacPermission.localNetwork.usageDescriptionKeys, ["NSLocalNetworkUsageDescription"])
        XCTAssertEqual(MacPermission.automation.usageDescriptionKeys, ["NSAppleEventsUsageDescription"])
        XCTAssertEqual(MacPermission.accessibility.usageDescriptionKeys, [])
        XCTAssertEqual(MacPermission.screenRecording.usageDescriptionKeys, [])
        XCTAssertEqual(MacPermission.fullDiskAccess.usageDescriptionKeys, [])
    }

    func testWireValuesAreSnakeCase() {
        XCTAssertEqual(MacPermission.screenRecording.rawValue, "screen_recording")
        XCTAssertEqual(PermissionStatus.notDetermined.rawValue, "not_determined")
    }

    func testRequirementIDDefaultsToPermission() {
        XCTAssertEqual(PermissionRequirement(.camera, reason: "x").id, "camera")
        XCTAssertEqual(PermissionRequirement(.camera, reason: "x", id: "camera-preview").id, "camera-preview")
    }
}
