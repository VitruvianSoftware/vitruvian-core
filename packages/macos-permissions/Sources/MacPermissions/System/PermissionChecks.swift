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

import AppKit
import ApplicationServices
import AVFoundation
import Contacts
import CoreBluetooth
import CoreGraphics
import EventKit
import Foundation
import IOKit.hid
import Photos
import Speech
import UserNotifications

/// Reads permission status without asking. Asking lives in `PermissionAsker`
/// alone, so code that holds only a `PermissionChecks` shows no dialog. The one
/// read to handle with care is `localNetworkProbe`, which asks if the app never
/// asked before; `LocalStatusSource` runs it only once the asked flag is set.
public protocol PermissionChecks: Sendable {
    func accessibility() -> PermissionStatus
    func screenRecording() -> PermissionStatus
    /// Through `TCCPreflight`; use only for the services `MacPermission.tccService` names.
    func tcc(_ service: String) -> PermissionStatus
    func notifications() async -> PermissionStatus
    func contacts() -> PermissionStatus
    func calendars() -> PermissionStatus
    func reminders() -> PermissionStatus
    func photos() -> PermissionStatus
    func microphone() -> PermissionStatus
    func camera() -> PermissionStatus
    func speechRecognition() -> PermissionStatus
    func bluetooth() -> PermissionStatus
    func inputMonitoring() -> PermissionStatus
    func isInstalled(bundleID: String) -> Bool
    func isRunning(bundleID: String) -> Bool
    /// Whether this app may send Apple Events to the app with `bundleID`.
    /// Unknown when that app isn't running. Can block: call it off the main actor.
    func automation(bundleID: String) -> PermissionStatus
    /// A short Bonjour browse for `serviceType`: granted, denied, or unknown
    /// after 2 seconds. macOS has no API that reads Local Network, and a
    /// browse makes it ask if this app was never asked, so run this only once
    /// the app has asked before (`LocalStatusSource` checks that flag).
    func localNetworkProbe(serviceType: String) async -> PermissionStatus
}

/// The real checks, through public macOS status APIs (and `TCCPreflight` for
/// the file-access permissions).
public struct LivePermissionChecks: PermissionChecks {
    public init() {}

    // Accessibility and Screen Recording only say yes or no: macOS can't tell
    // "switched off" from "never asked". No reads as not asked, so the row
    // offers "Allow…", whose ask also opens the pane.
    public func accessibility() -> PermissionStatus {
        AXIsProcessTrusted() ? .granted : .notDetermined
    }

    public func screenRecording() -> PermissionStatus {
        CGPreflightScreenCaptureAccess() ? .granted : .notDetermined
    }

    public func tcc(_ service: String) -> PermissionStatus {
        TCCPreflight.status(service: service)
    }

    public func notifications() async -> PermissionStatus {
        // UNUserNotificationCenter.current() kills a process whose bundle
        // can't be resolved, such as a bare executable or a moved app.
        guard Self.canAskNotificationCenter(
            bundleID: Bundle.main.bundleIdentifier, bundlePath: Bundle.main.bundlePath)
        else { return .unknown }
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        return PermissionStatus(settings.authorizationStatus)
    }

    /// Whether `UNUserNotificationCenter` is safe to touch: the process is an
    /// app or app extension (`.app`, `.appex`) with a bundle ID, still where it
    /// was launched from. A command-line tool with an embedded Info.plist has
    /// an ID too, but its "bundle" is just its folder, and it would be killed.
    public static func canAskNotificationCenter(bundleID: String?, bundlePath: String) -> Bool {
        guard let bundleID, !bundleID.isEmpty else { return false }
        let pathExtension = URL(fileURLWithPath: bundlePath).pathExtension.lowercased()
        guard pathExtension == "app" || pathExtension == "appex" else { return false }
        return FileManager.default.fileExists(atPath: bundlePath)
    }

    public func contacts() -> PermissionStatus {
        PermissionStatus(CNContactStore.authorizationStatus(for: .contacts))
    }

    public func calendars() -> PermissionStatus {
        PermissionStatus(EKEventStore.authorizationStatus(for: .event))
    }

    public func reminders() -> PermissionStatus {
        PermissionStatus(EKEventStore.authorizationStatus(for: .reminder))
    }

    public func photos() -> PermissionStatus {
        PermissionStatus(PHPhotoLibrary.authorizationStatus(for: .readWrite))
    }

    public func microphone() -> PermissionStatus {
        PermissionStatus(AVCaptureDevice.authorizationStatus(for: .audio))
    }

    public func camera() -> PermissionStatus {
        PermissionStatus(AVCaptureDevice.authorizationStatus(for: .video))
    }

    public func speechRecognition() -> PermissionStatus {
        PermissionStatus(SFSpeechRecognizer.authorizationStatus())
    }

    public func bluetooth() -> PermissionStatus {
        PermissionStatus(CBManager.authorization)
    }

    public func inputMonitoring() -> PermissionStatus {
        PermissionStatus(IOHIDCheckAccess(kIOHIDRequestTypeListenEvent))
    }

    public func isInstalled(bundleID: String) -> Bool {
        NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) != nil
    }

    public func isRunning(bundleID: String) -> Bool {
        !NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).isEmpty
    }

    public func automation(bundleID: String) -> PermissionStatus {
        AppleEventsPermission.status(bundleID: bundleID, askUserIfNeeded: false)
    }

    public func localNetworkProbe(serviceType: String) async -> PermissionStatus {
        await LocalNetworkProbe.run(serviceType: serviceType)
    }
}

// How each framework's answer maps. `.restricted` (blocked by a profile or
// parental controls) reads as denied everywhere: the person can't turn it on.
extension PermissionStatus {
    init(_ status: UNAuthorizationStatus) {
        switch status {
        case .authorized, .provisional: self = .granted
        case .denied: self = .denied
        case .notDetermined: self = .notDetermined
        @unknown default: self = .unknown
        }
    }

    init(_ status: CNAuthorizationStatus) {
        switch status {
        case .authorized: self = .granted
        case .denied, .restricted: self = .denied
        case .notDetermined: self = .notDetermined
        @unknown default: self = .unknown
        }
    }

    /// Only full access counts. Write-only access can't read events or
    /// reminders, and the full-access usage key is what apps declare, so it
    /// reads as denied (the person changes it in System Settings).
    init(_ status: EKAuthorizationStatus) {
        switch status {
        case .fullAccess: self = .granted
        case .writeOnly, .denied, .restricted: self = .denied
        case .notDetermined: self = .notDetermined
        @unknown default: self = .unknown
        }
    }

    init(_ status: PHAuthorizationStatus) {
        switch status {
        case .authorized, .limited: self = .granted
        case .denied, .restricted: self = .denied
        case .notDetermined: self = .notDetermined
        @unknown default: self = .unknown
        }
    }

    init(_ status: AVAuthorizationStatus) {
        switch status {
        case .authorized: self = .granted
        case .denied, .restricted: self = .denied
        case .notDetermined: self = .notDetermined
        @unknown default: self = .unknown
        }
    }

    init(_ status: SFSpeechRecognizerAuthorizationStatus) {
        switch status {
        case .authorized: self = .granted
        case .denied, .restricted: self = .denied
        case .notDetermined: self = .notDetermined
        @unknown default: self = .unknown
        }
    }

    init(_ status: CBManagerAuthorization) {
        switch status {
        case .allowedAlways: self = .granted
        case .denied, .restricted: self = .denied
        case .notDetermined: self = .notDetermined
        @unknown default: self = .unknown
        }
    }

    init(_ access: IOHIDAccessType) {
        switch access {
        case kIOHIDAccessTypeGranted: self = .granted
        case kIOHIDAccessTypeDenied: self = .denied
        case kIOHIDAccessTypeUnknown: self = .notDetermined
        default: self = .unknown
        }
    }
}
