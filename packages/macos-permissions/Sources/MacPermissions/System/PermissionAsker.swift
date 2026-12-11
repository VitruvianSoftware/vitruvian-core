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

/// Makes macOS ask for a permission. The only code in the package that can
/// show a permission dialog, so call it only when the person clicks.
public protocol PermissionAsker: Sendable {
    /// Asks for `requirement`'s permission. Returns once macOS has answered, or
    /// once the ask has handed the person to System Settings.
    func ask(_ requirement: PermissionRequirement) async
    /// Opens the System Settings pane where the person can switch `permission` on.
    func openSettings(_ permission: MacPermission)
    /// Asks the helper that holds `requirement`'s permission to show its dialog.
    /// Returns true when the helper took the ask, false when it could not (the
    /// caller then opens System Settings). The default is false: only an asker
    /// that can reach a helper overrides it.
    func askHelper(_ requirement: PermissionRequirement) async -> Bool
}

extension PermissionAsker {
    public func askHelper(_ requirement: PermissionRequirement) async -> Bool { false }
}

/// Asks through the real macOS APIs.
public struct LivePermissionAsker: PermissionAsker {
    private let checks: any PermissionChecks
    // UserDefaults is documented as thread-safe but isn't marked Sendable.
    nonisolated(unsafe) let defaults: UserDefaults
    // Read only; an Info.plist dictionary is never changed after loading.
    nonisolated(unsafe) private let infoDictionary: [String: Any]?
    private let openURL: @Sendable (URL) -> Void
    private let askAppleEvents: @Sendable (String) -> PermissionStatus

    /// `checks` tells which Automation targets still need asking. `defaults`
    /// keeps the Local Network asked flag: pass the store `LocalStatusSource` reads.
    /// `infoDictionary` is the app's Info.plist: a permission whose usage
    /// string it lacks is never asked for (macOS would kill the app); its
    /// Settings pane opens instead.
    public init(
        checks: any PermissionChecks = LivePermissionChecks(), defaults: UserDefaults = .standard,
        infoDictionary: [String: Any]? = Bundle.main.infoDictionary
    ) {
        self.init(
            checks: checks, defaults: defaults, infoDictionary: infoDictionary,
            openURL: { NSWorkspace.shared.open($0) })
    }

    /// Tests pass `openURL` so nothing really opens, and `askAppleEvents` so
    /// no Automation dialog really shows.
    init(
        checks: any PermissionChecks, defaults: UserDefaults, infoDictionary: [String: Any]?,
        openURL: @escaping @Sendable (URL) -> Void,
        askAppleEvents: @escaping @Sendable (String) -> PermissionStatus = {
            AppleEventsPermission.status(bundleID: $0, askUserIfNeeded: true)
        }
    ) {
        self.checks = checks
        self.defaults = defaults
        self.infoDictionary = infoDictionary
        self.openURL = openURL
        self.askAppleEvents = askAppleEvents
    }

    public func ask(_ requirement: PermissionRequirement) async {
        // Without its usage string macOS kills the app the moment it asks.
        // LocalStatusSource's note names the missing key for the developer.
        guard missingUsageDescriptionKeys(for: [requirement], infoDictionary: infoDictionary).isEmpty else {
            openSettings(requirement.permission)
            return
        }
        switch requirement.permission {
        case .accessibility:
            // The value of kAXTrustedCheckOptionPrompt; Swift 6 won't read the C global.
            _ = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary)
            openSettings(.accessibility)
        case .screenRecording:
            _ = CGRequestScreenCaptureAccess()
            openSettings(.screenRecording)
        case .fullDiskAccess:
            // macOS never asks for Full Disk Access: the person adds the app in Settings.
            openSettings(.fullDiskAccess)
        case .desktopFolder:
            await Self.listFolder(.desktopDirectory)
        case .documentsFolder:
            await Self.listFolder(.documentDirectory)
        case .downloadsFolder:
            await Self.listFolder(.downloadsDirectory)
        case .automation:
            await askAutomation(requirement.automationTargets)
        case .notifications:
            // The same guard as the check: an unresolvable bundle would be killed.
            guard LivePermissionChecks.canAskNotificationCenter(
                bundleID: Bundle.main.bundleIdentifier, bundlePath: Bundle.main.bundlePath)
            else { return }
            _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .badge, .sound])
        case .contacts:
            _ = try? await CNContactStore().requestAccess(for: .contacts)
        case .calendars:
            _ = try? await EKEventStore().requestFullAccessToEvents()
        case .reminders:
            _ = try? await EKEventStore().requestFullAccessToReminders()
        case .photos:
            _ = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        case .microphone:
            _ = await AVCaptureDevice.requestAccess(for: .audio)
        case .camera:
            _ = await AVCaptureDevice.requestAccess(for: .video)
        case .speechRecognition:
            await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
                SFSpeechRecognizer.requestAuthorization { _ in continuation.resume() }
            }
        case .bluetooth:
            await Self.askBluetooth()
        case .inputMonitoring:
            _ = await Self.waitingOnPerson { IOHIDRequestAccess(kIOHIDRequestTypeListenEvent) }
        case .localNetwork:
            // With no Bonjour type the app may browse for, a browse can't make
            // macOS ask, so there is nothing to do (and the row reads unknown).
            guard let serviceType = resolvedBonjourServiceType(requirement: requirement, infoDictionary: infoDictionary)
            else { return }
            _ = await checks.localNetworkProbe(serviceType: serviceType)
            LocalStatusSource.markLocalNetworkAsked(in: defaults)
        }
    }

    public func openSettings(_ permission: MacPermission) {
        openURL(permission.settingsURL)
    }

    /// Asks that wait on the person (an Apple Events ask, a folder listing, the
    /// Input Monitoring ask) hold their thread for as long as the dialog is up.
    /// They run here rather than on Swift's small shared pool of concurrency threads.
    private static let waitingQueue = DispatchQueue(
        label: "MacPermissions.LivePermissionAsker", qos: .userInitiated, attributes: .concurrent)

    private static func waitingOnPerson<T: Sendable>(_ work: @escaping @Sendable () -> T) async -> T {
        await withCheckedContinuation { continuation in
            waitingQueue.async { continuation.resume(returning: work()) }
        }
    }

    /// Listing a protected folder is what makes macOS ask.
    private static func listFolder(_ directory: FileManager.SearchPathDirectory) async {
        await waitingOnPerson {
            guard let url = FileManager.default.urls(for: directory, in: .userDomainMask).first else { return }
            _ = try? FileManager.default.contentsOfDirectory(atPath: url.path)
        }
    }

    /// Asks for each installed target not known to be granted: by a check
    /// now, or, for a target that isn't running, by its last recorded answer.
    /// macOS can only ask about a running app, so one that isn't running is
    /// launched hidden first and quit afterwards, unless the person has picked
    /// it up by then (see `shouldQuit`). A copy running before the ask is
    /// never quit. Every answer is recorded, so the row can show it once the
    /// target has quit again (`LocalStatusSource.recordAutomationAnswer`).
    private func askAutomation(_ targets: [AutomationTarget]) async {
        let checks = checks
        let askAppleEvents = askAppleEvents
        for target in targets where checks.isInstalled(bundleID: target.bundleID) {
            let bundleID = target.bundleID
            // Unknown unless the target is running.
            let current = await Task.detached { checks.automation(bundleID: bundleID) }.value
            LocalStatusSource.recordAutomationAnswer(current, for: bundleID, in: defaults)
            let known = current != .unknown
                ? current : LocalStatusSource.lastAutomationAnswer(for: bundleID, in: defaults)?.status
            guard known != .granted else { continue }
            let alreadyRunning = Self.runningIDs(bundleID: bundleID)
            if alreadyRunning.isEmpty { await Self.launchHidden(bundleID: bundleID) }
            // Ask even if the launch wait ran out: if the app really isn't
            // running, the call says so (procNotFound) and nothing is shown.
            let answer = await Self.waitingOnPerson { askAppleEvents(bundleID) }
            LocalStatusSource.recordAutomationAnswer(answer, for: bundleID, in: defaults)
            guard alreadyRunning.isEmpty else { continue }
            // Looked up after the ask, so a copy that started late is quit too.
            for app in NSRunningApplication.runningApplications(withBundleIdentifier: bundleID)
            where Self.shouldQuit(
                isActive: app.isActive, isHidden: app.isHidden, isRegularApp: app.activationPolicy == .regular,
                wasInSnapshot: alreadyRunning.contains(app.processIdentifier))
            {
                app.terminate()
            }
        }
    }

    /// Whether to quit a copy of an Automation target after asking. Only one
    /// this ask launched (not running before it) and the person hasn't picked
    /// up: not active, and, for a regular app, still hidden. A background app
    /// (accessory or prohibited, such as System Events) has no window to bring
    /// forward and reads not hidden even when launched hidden, so only being
    /// active counts for it. Still possible: a copy the person opens in the
    /// moment before the launch, which macOS then hides, looks like ours.
    static func shouldQuit(isActive: Bool, isHidden: Bool, isRegularApp: Bool, wasInSnapshot: Bool) -> Bool {
        guard !wasInSnapshot, !isActive else { return false }
        return isRegularApp ? isHidden : true
    }

    /// Whether a copy just launched is ready to be asked about: it finished
    /// launching, or it is a background app, which never reports that, and has
    /// been running for half a second.
    static func isReadyToAsk(isFinishedLaunching: Bool, isRegularApp: Bool, runningFor: Duration) -> Bool {
        isFinishedLaunching || (!isRegularApp && runningFor >= .milliseconds(500))
    }

    private static func runningIDs(bundleID: String) -> Set<pid_t> {
        Set(NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).map(\.processIdentifier))
    }

    /// Launches the app without bringing it forward, then waits up to 5
    /// seconds for a copy to be ready to ask about (`isReadyToAsk`). Returns
    /// at once if the launch failed and nothing started.
    private static func launchHidden(bundleID: String) async {
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else { return }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.hides = true
        let opened = (try? await NSWorkspace.shared.openApplication(at: url, configuration: configuration)) != nil
        let deadline = ContinuousClock.now + .seconds(5)
        var firstSeen: ContinuousClock.Instant?
        while ContinuousClock.now < deadline {
            let now = ContinuousClock.now
            let running = NSRunningApplication.runningApplications(withBundleIdentifier: bundleID)
            if running.isEmpty {
                if !opened { return }
            } else {
                let since = firstSeen ?? now
                firstSeen = since
                let ready = running.contains {
                    isReadyToAsk(
                        isFinishedLaunching: $0.isFinishedLaunching, isRegularApp: $0.activationPolicy == .regular,
                        runningFor: now - since)
                }
                if ready { return }
            }
            do { try await Task.sleep(for: .milliseconds(100)) } catch { return }
        }
    }

    /// Creating a Bluetooth manager is what makes macOS ask. It is kept
    /// alive until the person answers, for up to 10 seconds.
    private static func askBluetooth() async {
        let manager = CBCentralManager(delegate: nil, queue: DispatchQueue(label: "MacPermissions.Bluetooth"))
        let deadline = ContinuousClock.now + .seconds(10)
        while CBManager.authorization == .notDetermined, ContinuousClock.now < deadline {
            do { try await Task.sleep(for: .milliseconds(250)) } catch { break }
        }
        withExtendedLifetime(manager) {}
    }
}
