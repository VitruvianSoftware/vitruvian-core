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

    func testEveryPermissionHasTheExactPaneURL() {
        let security = "x-apple.systempreferences:com.apple.preference.security"
        let expected: [MacPermission: String] = [
            .accessibility: "\(security)?Privacy_Accessibility",
            .screenRecording: "\(security)?Privacy_ScreenCapture",
            .fullDiskAccess: "\(security)?Privacy_AllFiles",
            .desktopFolder: "\(security)?Privacy_FilesAndFolders",
            .documentsFolder: "\(security)?Privacy_FilesAndFolders",
            .downloadsFolder: "\(security)?Privacy_FilesAndFolders",
            .automation: "\(security)?Privacy_Automation",
            .notifications: "x-apple.systempreferences:com.apple.Notifications-Settings.extension",
            .contacts: "\(security)?Privacy_Contacts",
            .calendars: "\(security)?Privacy_Calendars",
            .reminders: "\(security)?Privacy_Reminders",
            .photos: "\(security)?Privacy_Photos",
            .microphone: "\(security)?Privacy_Microphone",
            .camera: "\(security)?Privacy_Camera",
            .speechRecognition: "\(security)?Privacy_SpeechRecognition",
            .bluetooth: "\(security)?Privacy_Bluetooth",
            .localNetwork: "\(security)?Privacy_LocalNetwork",
            .inputMonitoring: "\(security)?Privacy_ListenEvent",
        ]
        XCTAssertEqual(Set(expected.keys), Set(MacPermission.allCases), "table must cover every case")
        for permission in MacPermission.allCases {
            XCTAssertEqual(permission.settingsURL.absoluteString, expected[permission], "\(permission)")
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
        let expected: [MacPermission: [String]] = [
            .accessibility: [],
            .screenRecording: [],
            .fullDiskAccess: [],
            .desktopFolder: ["NSDesktopFolderUsageDescription"],
            .documentsFolder: ["NSDocumentsFolderUsageDescription"],
            .downloadsFolder: ["NSDownloadsFolderUsageDescription"],
            .automation: ["NSAppleEventsUsageDescription"],
            .notifications: [],
            .contacts: ["NSContactsUsageDescription"],
            .calendars: ["NSCalendarsFullAccessUsageDescription"],
            .reminders: ["NSRemindersFullAccessUsageDescription"],
            .photos: ["NSPhotoLibraryUsageDescription"],
            .microphone: ["NSMicrophoneUsageDescription"],
            .camera: ["NSCameraUsageDescription"],
            .speechRecognition: ["NSSpeechRecognitionUsageDescription"],
            .bluetooth: ["NSBluetoothAlwaysUsageDescription"],
            .localNetwork: ["NSLocalNetworkUsageDescription"],
            .inputMonitoring: [],
        ]
        XCTAssertEqual(Set(expected.keys), Set(MacPermission.allCases), "table must cover every case")
        for permission in MacPermission.allCases {
            XCTAssertEqual(permission.usageDescriptionKeys, expected[permission], "\(permission)")
        }
    }

    /// What an app's own test calls to prove its Info.plist covers its rows.
    func testMissingUsageDescriptionKeys() {
        let rows = [
            PermissionRequirement(.camera, reason: "r"),
            PermissionRequirement(.microphone, reason: "r"),
            PermissionRequirement(.accessibility, reason: "r"),
            PermissionRequirement(.automation, reason: "r"),
            PermissionRequirement(.camera, reason: "other", id: "camera-2"),
        ]
        XCTAssertEqual(
            missingUsageDescriptionKeys(for: rows, infoDictionary: ["NSMicrophoneUsageDescription": "To hear you."]),
            ["NSCameraUsageDescription", "NSAppleEventsUsageDescription"],
            "in the rows' order, each key once; Accessibility needs none")
        XCTAssertEqual(
            missingUsageDescriptionKeys(for: rows, infoDictionary: nil),
            ["NSCameraUsageDescription", "NSMicrophoneUsageDescription", "NSAppleEventsUsageDescription"])
        XCTAssertEqual(
            missingUsageDescriptionKeys(
                for: [PermissionRequirement(.camera, reason: "r")], infoDictionary: ["NSCameraUsageDescription": ""]),
            ["NSCameraUsageDescription"], "an empty string is as good as missing")
        XCTAssertEqual(
            missingUsageDescriptionKeys(
                for: [PermissionRequirement(.camera, reason: "r")], infoDictionary: ["NSCameraUsageDescription": 1]),
            ["NSCameraUsageDescription"], "not a string")
        let every = MacPermission.allCases.map { PermissionRequirement($0, reason: "r") }
        var info: [String: Any] = [:]
        for key in MacPermission.allCases.flatMap(\.usageDescriptionKeys) { info[key] = "A reason." }
        XCTAssertEqual(missingUsageDescriptionKeys(for: every, infoDictionary: info), [])
        XCTAssertEqual(missingUsageDescriptionKeys(for: [], infoDictionary: nil), [])
    }

    /// An app signed with the hardened runtime needs an entitlement for each usage string.
    func testMissingHardenedRuntimeEntitlements() {
        let table: [(entitlement: String, keys: [String])] = [
            ("com.apple.security.automation.apple-events", ["NSAppleEventsUsageDescription"]),
            ("com.apple.security.device.camera", ["NSCameraUsageDescription"]),
            ("com.apple.security.device.audio-input", ["NSMicrophoneUsageDescription"]),
            ("com.apple.security.personal-information.addressbook", ["NSContactsUsageDescription"]),
            (
                "com.apple.security.personal-information.calendars",
                [
                    "NSCalendarsUsageDescription", "NSCalendarsFullAccessUsageDescription",
                    "NSCalendarsWriteOnlyAccessUsageDescription", "NSRemindersUsageDescription",
                    "NSRemindersFullAccessUsageDescription",
                ]
            ),
            (
                "com.apple.security.personal-information.location",
                [
                    "NSLocationUsageDescription", "NSLocationWhenInUseUsageDescription",
                    "NSLocationAlwaysAndWhenInUseUsageDescription", "NSLocationAlwaysUsageDescription",
                ]
            ),
            (
                "com.apple.security.personal-information.photos-library",
                ["NSPhotoLibraryUsageDescription", "NSPhotoLibraryAddUsageDescription"]
            ),
        ]
        var info: [String: Any] = [:]
        var granted: [String: Any] = [:]
        for row in table {
            granted[row.entitlement] = true
            for key in row.keys { info[key] = "A reason." }
        }
        XCTAssertEqual(missingHardenedRuntimeEntitlements(infoDictionary: info, entitlements: granted), [])
        XCTAssertEqual(
            missingHardenedRuntimeEntitlements(
                infoDictionary: ["NSAppleEventsUsageDescription": "To pause music."], entitlements: [:]),
            ["com.apple.security.automation.apple-events"])
        XCTAssertEqual(
            missingHardenedRuntimeEntitlements(
                infoDictionary: [
                    "NSCalendarsFullAccessUsageDescription": "A.", "NSRemindersUsageDescription": "B.",
                ], entitlements: [:]),
            ["com.apple.security.personal-information.calendars"], "two keys, one entitlement, reported once")
        XCTAssertEqual(
            missingHardenedRuntimeEntitlements(
                infoDictionary: ["NSCameraUsageDescription": "To see you."],
                entitlements: ["com.apple.security.device.camera": false]),
            ["com.apple.security.device.camera"], "false is not granted")
        XCTAssertEqual(
            missingHardenedRuntimeEntitlements(
                infoDictionary: ["NSMicrophoneUsageDescription": ""], entitlements: [:]),
            [], "an empty string is no usage string")
        XCTAssertEqual(
            missingHardenedRuntimeEntitlements(
                infoDictionary: [
                    "NSBluetoothAlwaysUsageDescription": "A.", "NSSpeechRecognitionUsageDescription": "B.",
                    "NSLocalNetworkUsageDescription": "C.", "NSDesktopFolderUsageDescription": "D.",
                ], entitlements: [:]),
            [], "these prompts need no entitlement")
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
