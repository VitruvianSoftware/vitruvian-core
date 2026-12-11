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

import AVFoundation
import Contacts
import CoreBluetooth
import EventKit
import IOKit.hid
import Network
import Photos
import Speech
import XCTest

@testable import MacPermissions

/// How system answers map to `PermissionStatus`. Pure values only: nothing
/// here calls a system API, so nothing can prompt.
final class StatusMappingTests: XCTestCase {
    func testAppleEventResults() {
        XCTAssertEqual(PermissionStatus(appleEventResult: OSStatus(noErr)), .granted)
        XCTAssertEqual(PermissionStatus(appleEventResult: OSStatus(errAEEventNotPermitted)), .denied)
        XCTAssertEqual(PermissionStatus(appleEventResult: OSStatus(errAEEventWouldRequireUserConsent)), .notDetermined)
        XCTAssertEqual(PermissionStatus(appleEventResult: OSStatus(procNotFound)), .unknown)
        XCTAssertEqual(PermissionStatus(appleEventResult: -1), .unknown)
    }

    func testLocalNetworkBrowserStates() {
        let policyDenied = DNSServiceErrorType(kDNSServiceErr_PolicyDenied)
        XCTAssertEqual(policyDenied, -65570)
        XCTAssertNil(LocalNetworkProbe.status(for: .setup), "setup keeps waiting")
        XCTAssertEqual(LocalNetworkProbe.status(for: .ready), .granted)
        XCTAssertEqual(LocalNetworkProbe.status(for: .waiting(.dns(policyDenied))), .denied)
        XCTAssertEqual(LocalNetworkProbe.status(for: .waiting(.dns(DNSServiceErrorType(kDNSServiceErr_NoAuth)))), .unknown)
        XCTAssertEqual(LocalNetworkProbe.status(for: .waiting(.posix(.ENETDOWN))), .unknown)
        XCTAssertEqual(LocalNetworkProbe.status(for: .failed(.dns(policyDenied))), .unknown)
        XCTAssertEqual(LocalNetworkProbe.status(for: .cancelled), .unknown)
    }

    func testFrameworkStatuses() {
        XCTAssertEqual(PermissionStatus(AVAuthorizationStatus.authorized), .granted)
        XCTAssertEqual(PermissionStatus(AVAuthorizationStatus.restricted), .denied)
        XCTAssertEqual(PermissionStatus(AVAuthorizationStatus.notDetermined), .notDetermined)
        XCTAssertEqual(PermissionStatus(CNAuthorizationStatus.authorized), .granted)
        XCTAssertEqual(PermissionStatus(CNAuthorizationStatus.restricted), .denied)
        XCTAssertEqual(PermissionStatus(EKAuthorizationStatus.fullAccess), .granted)
        // Write-only can't read events or reminders, which is what the
        // full-access usage key asks for, so it counts as not given.
        XCTAssertEqual(PermissionStatus(EKAuthorizationStatus.writeOnly), .denied)
        XCTAssertEqual(PermissionStatus(EKAuthorizationStatus.notDetermined), .notDetermined)
        XCTAssertEqual(PermissionStatus(PHAuthorizationStatus.limited), .granted)
        XCTAssertEqual(PermissionStatus(PHAuthorizationStatus.restricted), .denied)
        XCTAssertEqual(PermissionStatus(SFSpeechRecognizerAuthorizationStatus.authorized), .granted)
        XCTAssertEqual(PermissionStatus(SFSpeechRecognizerAuthorizationStatus.denied), .denied)
        XCTAssertEqual(PermissionStatus(CBManagerAuthorization.allowedAlways), .granted)
        XCTAssertEqual(PermissionStatus(CBManagerAuthorization.restricted), .denied)
        XCTAssertEqual(PermissionStatus(kIOHIDAccessTypeGranted), .granted)
        XCTAssertEqual(PermissionStatus(kIOHIDAccessTypeDenied), .denied)
        XCTAssertEqual(PermissionStatus(kIOHIDAccessTypeUnknown), .notDetermined)
    }
}
