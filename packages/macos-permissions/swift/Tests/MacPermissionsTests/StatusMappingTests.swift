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

    func testBrowserStatesBecomeProbeEvents() {
        typealias Event = LocalNetworkProbe.Event
        let policyDenied = DNSServiceErrorType(kDNSServiceErr_PolicyDenied)
        XCTAssertEqual(policyDenied, -65570)
        XCTAssertNil(Event(.setup))
        XCTAssertEqual(Event(.ready), .ready)
        XCTAssertEqual(Event(.waiting(.dns(policyDenied))), .policyDenied)
        XCTAssertEqual(Event(.failed(.dns(policyDenied))), .policyDenied)
        XCTAssertEqual(Event(.waiting(.dns(DNSServiceErrorType(kDNSServiceErr_NoAuth)))), .waiting)
        XCTAssertEqual(Event(.waiting(.posix(.ENETDOWN))), .waiting)
        XCTAssertEqual(Event(.failed(.posix(.ENETDOWN))), .stopped)
        XCTAssertEqual(Event(.cancelled), .stopped)
    }

    /// The first answer a run of probe events settles on, or nil if none yet.
    private func decide(_ events: [LocalNetworkProbe.Event]) -> PermissionStatus? {
        var decision = LocalNetworkProbe.Decision()
        for event in events {
            if let answer = decision.handle(event) { return answer }
        }
        return nil
    }

    func testReadyIsOnlyProvisional() {
        // A denied browser can report ready before the PolicyDenied error.
        XCTAssertEqual(decide([.ready, .policyDenied]), .denied)
        XCTAssertNil(decide([.ready]), "ready alone keeps waiting")
        XCTAssertEqual(decide([.ready, .timeout]), .granted)
        XCTAssertEqual(decide([.ready, .result]), .granted)
        XCTAssertEqual(decide([.result]), .granted)
        XCTAssertEqual(decide([.policyDenied]), .denied)
        XCTAssertEqual(decide([.timeout]), .unknown)
        XCTAssertEqual(decide([.waiting, .timeout]), .unknown)
        // Waiting for another reason (network gone, an undeclared type) undoes an earlier ready.
        XCTAssertEqual(decide([.ready, .waiting, .timeout]), .unknown)
        XCTAssertEqual(decide([.ready, .waiting, .ready, .timeout]), .granted)
        XCTAssertEqual(decide([.ready, .stopped]), .unknown)
    }

    func testProbeAnswersOnlyOnce() {
        var decision = LocalNetworkProbe.Decision()
        XCTAssertNil(decision.handle(.ready))
        XCTAssertEqual(decision.handle(.policyDenied), .denied)
        XCTAssertNil(decision.handle(.timeout))
        XCTAssertNil(decision.handle(.result))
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
