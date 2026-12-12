// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import ApplicationServices
import AVFoundation
import Combine
import CoreBluetooth
import CoreGraphics
import EventKit
#if canImport(MacPermissions)
// The shared package's Local Network check (packages/macos-permissions).
// Bazel only, as SentryLite is: the mirror's Package.swift does not list it.
import MacPermissions
#endif
import UserNotifications
import VitruvianAtriumCore
import VitruvianAtriumDesign

/// Central place to check, request and watch the TCC permissions the app uses.
/// Accessibility powers the scroll inverter and the switcher's event tap;
/// Screen Recording powers window titles and thumbnails in the switcher.
@MainActor
package final class Permissions: ObservableObject {
    package static let shared = Permissions()

    @Published package private(set) var accessibility = false {
        didSet { Self.grantLock.withLock { Self.grantedAccessibility = accessibility } }
    }
    @Published package private(set) var screenRecording = false {
        didSet { Self.grantLock.withLock { Self.grantedScreenRecording = screenRecording } }
    }

    /// The window activator, the preview provider and the window capture read
    /// these two grants from their own threads, so each is mirrored here as
    /// it is published.
    nonisolated private static let grantLock = NSLock()
    // The two below are guarded by grantLock.
    nonisolated(unsafe) private static var grantedAccessibility = false
    nonisolated(unsafe) private static var grantedScreenRecording = false
    /// Accessibility as last published, from any thread.
    nonisolated package static var accessibilityGranted: Bool {
        grantLock.withLock { grantedAccessibility }
    }
    /// Screen Recording as last published, from any thread.
    nonisolated package static var screenRecordingGranted: Bool {
        grantLock.withLock { grantedScreenRecording }
    }
    /// Optional — only used to make the uninstaller's scan more thorough by
    /// reaching protected locations. There is no API prompt for it; the user
    /// grants it in System Settings.
    @Published package private(set) var fullDiskAccess = false
    /// Refreshed inside refresh() only (launch and activation); notifications
    /// have no cheap poll and the portal calls refresh() when it appears.
    @Published package private(set) var notifications: NotificationPermissionState = .unknown
    /// Camera access for the preview mirror. The status read is free, so it
    /// rides the same refresh() moments as the rest.
    @Published package private(set) var camera: CameraPermissionState = .unknown
    @Published package private(set) var calendarAccess = EKEventStore.authorizationStatus(for: .event)
    @Published package private(set) var requestingCalendar = false
    @Published package private(set) var calendarRequestFailed = false
    private var calendarPermissionResolution: TimeInterval?

    package var keepsCalendarPrompt: Bool {
        NotchSupport.keepsPermissionSurface(requesting: requestingCalendar,
                                            resolvedAt: calendarPermissionResolution,
                                            now: ProcessInfo.processInfo.systemUptime)
    }
    /// Optional microphone access, used only while a recording that asked for
    /// it is active.
    @Published package private(set) var microphone: MicrophonePermissionState = .unknown

    package enum NotificationPermissionState {
        case granted, denied, undetermined, unknown
    }

    package enum CameraPermissionState {
        case granted, denied, undetermined, unknown
    }

    package enum MicrophonePermissionState {
        case granted, denied, undetermined, unknown
    }

    // MARK: What extensions and tools use

    /// Bluetooth, which the Power monitor reads peripheral batteries over.
    /// `CBManager.authorization` never asks, so it rides refresh() like the camera.
    @Published package private(set) var bluetooth: BluetoothPermissionState = .unknown
    /// Local Network, which Vitruvian Speaker, Hub, TV and Remote use. Read
    /// when a permissions surface shows, never at launch: once Atrium has
    /// asked, reading it browses the network for a couple of seconds.
    @Published package private(set) var localNetwork: LocalNetworkPermissionState = .unknown
    /// Automation of System Events, which Vitruvian Remote's agent uses. Read
    /// when a permissions surface shows. macOS only answers while System
    /// Events is running, which is most of the time not, so the last definite
    /// answer is kept in `defaults` and shown then (`readSystemEvents`).
    /// Not determinable only before any answer was ever seen.
    @Published package private(set) var systemEventsAutomation: AutomationStatus = .notDeterminable
    /// Whether `systemEventsAutomation` is the last answer seen, not a live one.
    @Published package private(set) var systemEventsRemembered = false
    private var checkingLocalNetwork = false
    private var askingLocalNetwork = false
    private var askingBluetooth: CBCentralManager?
    private var askingSystemEvents = false
    /// Bumped when a request starts and when it finishes, so a read that began
    /// before either is known to be older than the request's answer.
    private var systemEventsGeneration = 0

    package enum BluetoothPermissionState: Equatable {
        case granted, denied, undetermined, unknown

        package init(_ authorization: CBManagerAuthorization) {
            switch authorization {
            case .allowedAlways: self = .granted
            case .denied, .restricted: self = .denied
            case .notDetermined: self = .undetermined
            @unknown default: self = .unknown
            }
        }
    }

    package enum LocalNetworkPermissionState: Equatable, Sendable {
        case granted, denied
        /// Atrium has not asked, so it has not looked: a look browses the
        /// network, and a browse would make macOS ask. Not the same as not
        /// asked: a tool's own browse may have made macOS ask on Atrium's
        /// behalf already, and macOS remembers that answer.
        case notChecked
        /// Atrium has just asked and is waiting for the answer.
        case checking
        case unknown
    }

    // `nonisolated(unsafe)`: `deinit` reads them too, once nothing else holds the object.
    nonisolated(unsafe) private var activePermissionTimer: Timer?
    nonisolated(unsafe) private var activationObserver: NSObjectProtocol?
    nonisolated(unsafe) private var defaultsObserver: NSObjectProtocol?
    private var permissionSurfaceDemands: Set<UUID> = []
    private var currentPollInterval: TimeInterval?

    private init() {
        refresh()
        // Watch Accessibility and Screen Recording only while a running
        // feature or visible permission surface can use the result. One-shot
        // tools refresh when invoked, so their mere availability must not keep
        // a timer alive in the background.
        // Full Disk Access is deliberately NOT polled here: it can only change
        // across a relaunch (a running process never gains or is meant to lose
        // it mid-session), and probing it touches protected paths, so polling it
        // would just be repeated denied accesses for no gain.
        scheduleActivePermissionPolling()
        // Re-check everything the instant the user returns from System Settings
        // (e.g. after relaunching for Full Disk Access), so the state reflects
        // immediately instead of waiting for the next poll.
        activationObserver = NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification,
                                                                    object: nil, queue: .main) { [weak self] _ in
            // Delivered on the main queue.
            MainActor.assumeIsolated {
                self?.refresh()
                self?.scheduleActivePermissionPolling()
            }
        }
        defaultsObserver = NotificationCenter.default.addObserver(forName: UserDefaults.didChangeNotification,
                                                                  object: nil, queue: .main) { [weak self] _ in
            // Delivered on the main queue.
            MainActor.assumeIsolated { self?.scheduleActivePermissionPolling() }
        }
    }

    deinit {
        activePermissionTimer?.invalidate()
        if let activationObserver { NotificationCenter.default.removeObserver(activationObserver) }
        if let defaultsObserver { NotificationCenter.default.removeObserver(defaultsObserver) }
    }

    private var desiredPollInterval: TimeInterval? {
        let accessibilityIsNeeded = AppFeature.activeFeatures(using: .accessibility)
            .contains { $0.monitorsPermissionChanges }
        let screenRecordingIsNeeded = AppFeature.activeFeatures(using: .screenRecording)
            .contains { $0.monitorsPermissionChanges }
        return PermissionPollingSupport.interval(
            visibleSurfaceCount: permissionSurfaceDemands.count,
            accessibilityIsNeeded: accessibilityIsNeeded,
            screenRecordingIsNeeded: screenRecordingIsNeeded,
            accessibilityIsGranted: accessibility,
            screenRecordingIsGranted: screenRecording)
    }

    private func scheduleActivePermissionPolling() {
        let interval = desiredPollInterval
        guard interval != currentPollInterval else { return }
        currentPollInterval = interval
        activePermissionTimer?.invalidate()
        activePermissionTimer = nil
        guard let interval else { return }
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            // Added to the main run loop below, so it fires on the main thread.
            MainActor.assumeIsolated { self?.refreshActivePermissions() }
        }
        timer.tolerance = interval * 0.4
        RunLoop.main.add(timer, forMode: .common)
        activePermissionTimer = timer
    }

    /// Visible permission UI owns a stable demand identifier so repeated
    /// SwiftUI appearances cannot accidentally leave an unbalanced timer.
    package func setActivePermissionSurface(_ id: UUID, visible: Bool) {
        if visible {
            permissionSurfaceDemands.insert(id)
            refreshActivePermissions()
        } else {
            permissionSurfaceDemands.remove(id)
        }
        scheduleActivePermissionPolling()
    }

    /// Full refresh including Full Disk Access. Runs at launch and on activation.
    package func refresh() {
        refreshActivePermissions()
        refreshNotificationPermission()
        refreshCameraPermission()
        calendarAccess = EKEventStore.authorizationStatus(for: .event)
        refreshMicrophonePermission()
        refreshBluetoothPermission()
        // Checking Full Disk Access means asking the system about protected
        // folders, and every refused answer costs time. Doing that where the
        // app is starting up holds back the menu bar icon, so it moves off
        // and reports back.
        DispatchQueue.global(qos: .utility).async {
            let granted = Self.probeFullDiskAccess()
            DispatchQueue.main.async {
                if self.fullDiskAccess != granted { self.fullDiskAccess = granted }
            }
        }
    }

    private func refreshCameraPermission() {
        let state: CameraPermissionState
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized: state = .granted
        case .denied, .restricted: state = .denied
        case .notDetermined: state = .undetermined
        @unknown default: state = .unknown
        }
        DispatchQueue.main.async {
            if self.camera != state { self.camera = state }
        }
    }

    private func refreshMicrophonePermission() {
        let state: MicrophonePermissionState
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: state = .granted
        case .denied, .restricted: state = .denied
        case .notDetermined: state = .undetermined
        @unknown default: state = .unknown
        }
        DispatchQueue.main.async {
            if self.microphone != state { self.microphone = state }
        }
    }

    private func refreshBluetoothPermission() {
        let state = BluetoothPermissionState(CBManager.authorization)
        if bluetooth != state { bluetooth = state }
    }

    private func refreshNotificationPermission() {
        // Asking the system for the notification centre ends the process
        // outright when it cannot resolve this app, which is what happens
        // when the bundle is replaced or moved out from under a running copy.
        // An update does exactly that, so reporting nothing beats dying.
        guard Bundle.main.bundleIdentifier != nil,
              FileManager.default.fileExists(atPath: Bundle.main.bundlePath) else {
            if notifications != .unknown { notifications = .unknown }
            return
        }
        UNUserNotificationCenter.current().getNotificationSettings { [weak self] settings in
            let state: NotificationPermissionState
            switch settings.authorizationStatus {
            case .authorized, .provisional: state = .granted
            case .denied: state = .denied
            case .notDetermined: state = .undetermined
            @unknown default: state = .unknown
            }
            DispatchQueue.main.async {
                if self?.notifications != state { self?.notifications = state }
            }
        }
    }

    /// Accessibility and Screen Recording only — free, side-effect-free checks
    /// suitable for frequent polling.
    private func refreshActivePermissions() {
        let ax = AXIsProcessTrusted()
        let sr = CGPreflightScreenCaptureAccess()
        DispatchQueue.main.async {
            if self.accessibility != ax { self.accessibility = ax }
            if self.screenRecording != sr { self.screenRecording = sr }
            // A flip can change which cadence applies (e.g. the last grant
            // landed while the app was in the background).
            self.scheduleActivePermissionPolling()
        }
    }

    /// Protected directories safe to use both as access probes and as
    /// registration attempts. Request-only paths stay separate because every
    /// entry here must remain a reliable signal that access was granted.
    nonisolated private static let fdaGatedDirectories = [
        "Library/Safari",
        "Library/Mail",
        "Library/Messages",
        "Library/Cookies",
        "Library/Suggestions",
        "Library/Application Support/MobileSync",
    ]

    /// Detects Full Disk Access without a prompt. Reading the TCC database is the
    /// classic signal, but that file is absent on some macOS versions (so a
    /// missing file would read as "no access" forever, even once granted). The
    /// dependable fallback is to list a protected directory that exists: that
    /// listing is denied without Full Disk Access and succeeds with it.
    nonisolated private static func probeFullDiskAccess() -> Bool {
        let home = NSHomeDirectory()
        let fm = FileManager.default

        // Preferred when present: the TCC database is readable only with access.
        let tccDB = (home as NSString)
            .appendingPathComponent("Library/Application Support/com.apple.TCC/TCC.db")
        if let handle = FileHandle(forReadingAtPath: tccDB) {
            let ok = (try? handle.read(upToCount: 1)) != nil
            try? handle.close()
            if ok { return true }
        }

        // Works on every version: each of these is gated by Full Disk Access, so
        // a successful listing (even of an empty directory) means it is granted.
        let gatedDirs = fdaGatedDirectories.map { (home as NSString).appendingPathComponent($0) }
        return gatedDirs.contains { (try? fm.contentsOfDirectory(atPath: $0)) != nil }
    }

    /// Shows the system Accessibility prompt (once per TCC reset) and floats
    /// the little guide card for the System Settings round trip.
    package func requestAccessibility() {
        // `kAXTrustedCheckOptionPrompt`'s value: Swift 6 refuses to read the
        // imported constant, which comes in as a mutable C global.
        let options = ["AXTrustedCheckOptionPrompt": true] as CFDictionary
        AXIsProcessTrustedWithOptions(options)
        refreshActivePermissions()
        if !accessibility {
            MainActor.assumeIsolated { appShell()?.showPermissionGuide(for: .accessibility) }
        }
    }

    /// Shows the system Screen Recording prompt (once per TCC reset) and
    /// floats the guide card, like the Accessibility path.
    package func requestScreenRecording() {
        CGRequestScreenCaptureAccess()
        refreshActivePermissions()
        if !screenRecording {
            MainActor.assumeIsolated { appShell()?.showPermissionGuide(for: .screenRecording) }
        }
    }

    /// Drops this app's entry from the list and asks again. The entry macOS
    /// keeps is bound to the app's code signature, so a copy signed
    /// differently (a local build, an update signed another way) finds the
    /// switch on and the permission gone; nothing short of removing the entry
    /// makes the system ask afresh. `tccutil` does that for the calling
    /// user's own entries with no privilege, and is the command Apple
    /// documents for the purpose.
    package func startOver(_ kind: PermissionKind) {
        guard kind == .accessibility || kind == .screenRecording,
              let bundleID = Bundle.main.bundleIdentifier else { return }
        let service = kind == .accessibility ? "Accessibility" : "ScreenCapture"
        // Off the main thread through the bounded runner, like
        // `SelfUninstall.resetTCC`: a stuck tccutil must not hang the UI. The
        // hop back also lets the button's click finish before the card that
        // holds the button is rebuilt by the new request.
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            _ = Shell.run("/usr/bin/tccutil", ["reset", service, bundleID])
            DispatchQueue.main.async {
                guard let self else { return }
                self.refreshActivePermissions()
                if kind == .accessibility { self.requestAccessibility() } else { self.requestScreenRecording() }
            }
        }
    }

    package func openAccessibilitySettings() {
        open(pane: "Privacy_Accessibility")
    }

    package func openScreenRecordingSettings() {
        open(pane: "Privacy_ScreenCapture")
    }

    package func openFullDiskAccessSettings() {
        open(pane: "Privacy_AllFiles")
    }

    package func openFilesAndFoldersSettings() {
        open(pane: "Privacy_FilesAndFolders")
    }

    /// Full Disk Access has no prompt API, and an app only shows up (toggled
    /// off) in its System Settings list once it has attempted to read a
    /// protected location. Touch likely protected paths to register the app,
    /// then open the pane after a short delay so tccd has recorded the denial
    /// before System Settings reads the list. If it still does not appear, the
    /// user can add the app with the list's "+" button.
    package func requestFullDiskAccess() {
        DispatchQueue.global(qos: .userInitiated).async {
            let home = NSHomeDirectory()
            let fm = FileManager.default
            // The TCC database is the classic trigger when present. Some macOS
            // versions omit it, so the protected directories below are the
            // fallback registration attempts.
            let tccDB = (home as NSString)
                .appendingPathComponent("Library/Application Support/com.apple.TCC/TCC.db")
            _ = try? Data(contentsOf: URL(fileURLWithPath: tccDB), options: .mappedIfSafe)
            if let handle = FileHandle(forReadingAtPath: tccDB) {
                _ = try? handle.read(upToCount: 1)
                try? handle.close()
            }
            // Protected locations, harmless when absent. The TCC directory is
            // useful for registration but is not part of the access probe.
            let dirs = (["Library/Application Support/com.apple.TCC"] + Self.fdaGatedDirectories)
                .map { (home as NSString).appendingPathComponent($0) }
            for path in dirs { _ = try? fm.contentsOfDirectory(atPath: path) }

            // Let tccd persist the denial before the pane loads its list.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.9) {
                self.openFullDiskAccessSettings()
            }
        }
    }

    /// Reading calendar events requires full access even though the app never writes them.
    package func requestCalendar() {
        guard !requestingCalendar else { return }
        requestingCalendar = true
        calendarRequestFailed = false
        let store = EKEventStore()
        store.requestFullAccessToEvents { [weak self, store] _, error in
            _ = store
            DispatchQueue.main.async {
                self?.calendarPermissionResolution = ProcessInfo.processInfo.systemUptime
                self?.requestingCalendar = false
                let status = EKEventStore.authorizationStatus(for: .event)
                self?.calendarRequestFailed = NotchCalendarSupport.requestFailed(status: status, hasError: error != nil)
                self?.calendarAccess = status
            }
        }
    }

    package func openCalendarSettings() {
        open(pane: "Privacy_Calendars")
    }

    package func requestCamera() {
        AVCaptureDevice.requestAccess(for: .video) { [weak self] _ in
            DispatchQueue.main.async { self?.refresh() }
        }
    }

    package func requestMicrophone(completion: (@MainActor @Sendable (Bool) -> Void)? = nil) {
        AVCaptureDevice.requestAccess(for: .audio) { [weak self] granted in
            DispatchQueue.main.async {
                self?.microphone = granted ? .granted : .denied
                completion?(granted)
            }
        }
    }

    package func openCameraSettings() {
        open(pane: "Privacy_Camera")
    }

    package func openMicrophoneSettings() {
        open(pane: "Privacy_Microphone")
    }

    package func openBluetoothSettings() {
        open(pane: "Privacy_Bluetooth")
    }

    /// Creating a Bluetooth manager is what makes macOS ask. It is kept until
    /// the person answers, for up to a minute, then the status is read again.
    package func requestBluetooth() {
        guard askingBluetooth == nil else { return }
        guard BluetoothPermissionState(CBManager.authorization) == .undetermined else {
            refreshBluetoothPermission()
            return
        }
        askingBluetooth = CBCentralManager(delegate: nil,
                                           queue: DispatchQueue(label: "com.vitruviansoftware.vitruvian.bluetooth-ask"),
                                           options: [CBCentralManagerOptionShowPowerAlertKey: false])
        Task { @MainActor [weak self] in
            let deadline = ContinuousClock.now + .seconds(60)
            while CBManager.authorization == .notDetermined, ContinuousClock.now < deadline {
                try? await Task.sleep(for: .milliseconds(250))
            }
            self?.askingBluetooth = nil
            self?.refreshBluetoothPermission()
        }
    }

    // MARK: - Local Network

    /// The Bonjour service type Local Network is read with, which
    /// Info.plist declares in NSBonjourServices: macOS refuses a browse for a
    /// type the app does not declare, whatever the setting.
    nonisolated package static let localNetworkServiceType = "_googlecast._tcp"

    #if canImport(MacPermissions)
    private nonisolated static var localNetworkRequirement: PermissionRequirement {
        PermissionRequirement(.localNetwork,
                              reason: "Extensions and tools find devices on this network.",
                              isOptional: true,
                              bonjourServiceType: localNetworkServiceType)
    }
    #endif

    /// Local Network as `defaults` remembers it. macOS has no call that reads
    /// it, so it is read by browsing, and a browse would make macOS ask:
    /// until Atrium has asked (the package's flag in `defaults`), this reads
    /// not checked and browses nothing. Atrium cannot see a tool's own browse,
    /// so only its Request button sets the flag. Without the package, as in a
    /// SwiftPM build, it cannot be checked.
    package nonisolated static func readLocalNetwork(in defaults: UserDefaults) async -> LocalNetworkPermissionState {
        #if canImport(MacPermissions)
        let status = await LocalStatusSource(defaults: defaults).status(for: localNetworkRequirement)
        switch status.overall {
        case .granted: return .granted
        case .denied: return .denied
        case .notDetermined: return .notChecked
        case .unknown: return .unknown
        }
        #else
        return .unknown
        #endif
    }

    /// Local Network as the app's own defaults remember it.
    package nonisolated static func readLocalNetwork() async -> LocalNetworkPermissionState {
        await readLocalNetwork(in: .standard)
    }

    package func refreshLocalNetwork() {
        // While a request waits for its answer, its own reads decide.
        guard !checkingLocalNetwork, !askingLocalNetwork else { return }
        checkingLocalNetwork = true
        Task { @MainActor [weak self] in
            let read = await Self.readLocalNetwork()
            guard let self else { return }
            self.checkingLocalNetwork = false
            // A request may have started while this read was out.
            let state = Self.localNetworkAfterRefresh(read, current: self.localNetwork,
                                                      asking: self.askingLocalNetwork)
            if self.localNetwork != state { self.localNetwork = state }
        }
    }

    /// What a refresh's read leaves the row at. A read that comes back while
    /// a request is waiting for its answer is dropped: it was taken before
    /// the ask, so it would put back not checked over checking.
    nonisolated package static func localNetworkAfterRefresh(_ read: LocalNetworkPermissionState,
                                                              current: LocalNetworkPermissionState,
                                                              asking: Bool) -> LocalNetworkPermissionState {
        asking ? current : read
    }

    /// Browses once, which makes macOS ask if nobody asked before (a tool may
    /// have), and remembers that Atrium has asked so later reads are live.
    /// The dialog can outlast the browse, and while it is up a read looks
    /// refused, so the row reads checking and keeps reading
    /// (`localNetworkAnswer(after:waited:)`) until the answer is in.
    package func requestLocalNetwork() {
        #if canImport(MacPermissions)
        guard !askingLocalNetwork else { return }
        askingLocalNetwork = true
        localNetwork = .checking
        Task { @MainActor [weak self] in
            await LivePermissionAsker(defaults: .standard).ask(Self.localNetworkRequirement)
            let started = ContinuousClock.now
            var answer: LocalNetworkPermissionState?
            while answer == nil {
                let read = await Self.readLocalNetwork()
                answer = Self.localNetworkAnswer(after: read, waited: ContinuousClock.now - started)
                if answer == nil { try? await Task.sleep(for: .seconds(2)) }
            }
            guard let self else { return }
            self.askingLocalNetwork = false
            self.localNetwork = answer ?? .unknown
        }
        #else
        openLocalNetworkSettings()
        #endif
    }

    /// How long a request waits for the person to answer the macOS dialog.
    nonisolated package static let localNetworkAnswerWait: Duration = .seconds(30)

    /// What a read taken `waited` after asking says, or nil to read again.
    /// Allowed is the answer at once. Anything else may only mean the dialog
    /// is still up, so it counts once the wait is over.
    nonisolated package static func localNetworkAnswer(after read: LocalNetworkPermissionState,
                                                        waited: Duration) -> LocalNetworkPermissionState? {
        if read == .granted { return .granted }
        return waited >= localNetworkAnswerWait ? read : nil
    }

    /// macOS has no link that opens the Local Network page, so this opens
    /// Privacy & Security and the row says where to go from there.
    package func openLocalNetworkSettings() {
        let url = URL(string: "x-apple.systempreferences:com.apple.preference.security")!
        NSWorkspace.shared.open(url)
    }

    package func openNotificationSettings() {
        let url = URL(string: "x-apple.systempreferences:com.apple.Notifications-Settings.extension")!
        NSWorkspace.shared.open(url)
    }

    package func openAutomationSettings() {
        open(pane: "Privacy_Automation")
    }

    package func openAudioCaptureSettings() {
        open(pane: "Privacy_AudioCapture")
    }

    package func openAppManagementSettings() {
        let pane = URL(string:
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AppBundles")!
        if NSWorkspace.shared.open(pane) { return }

        // A general Privacy & Security page is still useful if a future macOS
        // version stops accepting the pane identifier.
        let fallback = URL(string: "x-apple.systempreferences:com.apple.preference.security")!
        NSWorkspace.shared.open(fallback)
    }

    private func open(pane: String) {
        let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!
        NSWorkspace.shared.open(url)
    }

    // MARK: - Automation (Apple Events)

    package enum AutomationTarget: String, CaseIterable {
        case finder = "com.apple.finder"
        /// Vitruvian Remote's agent scripts it to press keys and drive players.
        case systemEvents = "com.apple.systemevents"
    }

    package enum AutomationStatus {
        case granted, denied, undetermined, notDeterminable
    }

    /// Never prompts (askUserIfNeeded false). A target that is not running
    /// cannot be checked and reads as notDeterminable. Call off the main
    /// thread; the check can block briefly.
    nonisolated package static func automationStatus(for target: AutomationTarget) -> AutomationStatus {
        determineAutomation(target, askUserIfNeeded: false)
    }

    /// The same check, but undetermined shows the system prompt, attributed
    /// to this app, and the answer comes back. Blocks until the person
    /// answers: call off the main thread.
    nonisolated private static func askToAutomate(_ target: AutomationTarget) -> AutomationStatus {
        determineAutomation(target, askUserIfNeeded: true)
    }

    nonisolated private static func determineAutomation(_ target: AutomationTarget,
                                                        askUserIfNeeded: Bool) -> AutomationStatus {
        var descriptor = AEAddressDesc()
        let bundleID = target.rawValue
        let created = bundleID.withCString { pointer in
            AECreateDesc(typeApplicationBundleID, pointer, bundleID.utf8.count, &descriptor)
        }
        guard created == noErr else { return .notDeterminable }
        defer { AEDisposeDesc(&descriptor) }
        switch AEDeterminePermissionToAutomateTarget(&descriptor, typeWildCard, typeWildCard, askUserIfNeeded) {
        case noErr: return .granted
        case OSStatus(errAEEventNotPermitted): return .denied
        case OSStatus(errAEEventWouldRequireUserConsent): return .undetermined
        default: return .notDeterminable
        }
    }

    /// What the System Events row shows: the status, and whether it is the
    /// last answer macOS gave (`remembered`) and not a live one. Only a
    /// granted or denied answer is ever remembered; the package's record has
    /// no public date, so the row says "the last time Atrium could check".
    package struct SystemEventsReading: Equatable {
        package let status: AutomationStatus
        package let remembered: Bool

        package init(status: AutomationStatus, remembered: Bool = false) {
            self.status = status
            self.remembered = remembered
        }
    }

    #if canImport(MacPermissions)
    private nonisolated static var systemEventsRequirement: PermissionRequirement {
        PermissionRequirement(.automation,
                              reason: "Vitruvian Remote's agent presses keys and controls media players.",
                              isOptional: true,
                              automationTargets: [MacPermissions.AutomationTarget(
                                  bundleID: AutomationTarget.systemEvents.rawValue, name: "System Events")])
    }
    #endif

    /// System Events as it stands, without a dialog. While it runs, macOS
    /// answers and the answer is kept in `defaults` (under
    /// `MacPermissions.automation.<bundle id>`, the package's own record,
    /// which a granted or denied answer replaces). While it does not run,
    /// macOS cannot say, and the kept answer is shown instead, as remembered; a
    /// read that cannot tell never overwrites it. Without the package, as in
    /// a SwiftPM build, nothing is kept and a read that cannot tell stays so.
    /// Off the main thread: the check can block briefly.
    package nonisolated static func readSystemEvents(in defaults: UserDefaults) async -> SystemEventsReading {
        #if canImport(MacPermissions)
        return await readSystemEvents(in: defaults, checks: LivePermissionChecks())
        #else
        return SystemEventsReading(status: automationStatus(for: .systemEvents))
        #endif
    }

    #if canImport(MacPermissions)
    /// `readSystemEvents(in:)` with the macOS checks swapped, for tests.
    package nonisolated static func readSystemEvents(in defaults: UserDefaults,
                                                     checks: any PermissionChecks) async -> SystemEventsReading {
        let bundleID = AutomationTarget.systemEvents.rawValue
        // macOS answers only while System Events runs: a definite answer here
        // is live, and is kept. The check can block, so it runs detached.
        let live = await Task.detached {
            checks.isRunning(bundleID: bundleID) ? checks.automation(bundleID: bundleID) : PermissionStatus.unknown
        }.value
        switch live {
        case .granted:
            LocalStatusSource.recordAutomationAnswer(live, for: bundleID, in: defaults)
            return SystemEventsReading(status: .granted)
        case .denied:
            LocalStatusSource.recordAutomationAnswer(live, for: bundleID, in: defaults)
            return SystemEventsReading(status: .denied)
        case .notDetermined:
            LocalStatusSource.recordAutomationAnswer(live, for: bundleID, in: defaults)
            return SystemEventsReading(status: .undetermined)
        case .unknown:
            break
        }
        // Not running, so the package gives back the kept answer. Only a
        // granted or denied one is shown, and as remembered; not asked yet
        // and can't check both read can't check, as with no answer at all.
        let source = LocalStatusSource(checks: checks, defaults: defaults, infoDictionary: nil)
        switch await source.status(for: systemEventsRequirement).overall {
        case .granted: return SystemEventsReading(status: .granted, remembered: true)
        case .denied: return SystemEventsReading(status: .denied, remembered: true)
        case .notDetermined, .unknown: return SystemEventsReading(status: .notDeterminable)
        }
    }
    #endif

    /// Keeps what an ask learned, so the row still shows it once System
    /// Events has quit. Not determinable is no answer and changes nothing.
    package nonisolated static func rememberSystemEvents(_ status: AutomationStatus, in defaults: UserDefaults) {
        #if canImport(MacPermissions)
        let answer: PermissionStatus
        switch status {
        case .granted: answer = .granted
        case .denied: answer = .denied
        case .undetermined: answer = .notDetermined
        case .notDeterminable: return
        }
        LocalStatusSource.recordAutomationAnswer(answer, for: AutomationTarget.systemEvents.rawValue, in: defaults)
        #endif
    }

    package func refreshSystemEventsAutomation() {
        // While a request waits for its answer, its own result decides.
        guard !askingSystemEvents else { return }
        let started = systemEventsGeneration
        Task { @MainActor [weak self] in
            let reading = await Self.readSystemEvents(in: .standard)
            guard let self,
                  Self.systemEventsReadIsCurrent(startedAt: started, now: self.systemEventsGeneration,
                                                 asking: self.askingSystemEvents) else { return }
            self.show(reading)
        }
    }

    /// A read that began before a request started or finished is older than
    /// the request's answer and must not replace it.
    nonisolated package static func systemEventsReadIsCurrent(startedAt: Int, now: Int, asking: Bool) -> Bool {
        !asking && startedAt == now
    }

    private func show(_ reading: SystemEventsReading) {
        if systemEventsAutomation != reading.status { systemEventsAutomation = reading.status }
        if systemEventsRemembered != reading.remembered { systemEventsRemembered = reading.remembered }
    }

    /// Asks, keeps the answer in `defaults` so the row still shows it once
    /// System Events quits, and says what the row shows. An ask that got no
    /// answer (not determinable) leaves what was kept, and `reread` says it.
    package nonisolated static func askSystemEvents(
        in defaults: UserDefaults,
        ask: @escaping @Sendable () -> AutomationStatus,
        reread: @Sendable () async -> SystemEventsReading
    ) async -> SystemEventsReading {
        let status = await withCheckedContinuation { (answered: CheckedContinuation<AutomationStatus, Never>) in
            DispatchQueue.global(qos: .userInitiated).async { answered.resume(returning: ask()) }
        }
        rememberSystemEvents(status, in: defaults)
        return status == .notDeterminable ? await reread() : SystemEventsReading(status: status)
    }

    /// macOS can only ask about an app that is running, and System Events
    /// usually is not, so it is started first, hidden. It is a background
    /// app with no window, and it quits on its own when idle. The answer is
    /// kept, so the row still shows it after System Events quits.
    package func requestSystemEventsAutomation() {
        guard !askingSystemEvents else { return }
        askingSystemEvents = true
        systemEventsGeneration += 1
        Task { @MainActor [weak self] in
            await Self.startSystemEventsIfNeeded()
            let reading = await Self.askSystemEvents(
                in: .standard,
                ask: { Self.askToAutomate(.systemEvents) },
                reread: { await Self.readSystemEvents(in: .standard) })
            guard let self else { return }
            self.askingSystemEvents = false
            self.systemEventsGeneration += 1
            self.show(reading)
        }
    }

    /// Starts System Events without bringing anything forward, then waits up
    /// to five seconds for it to run. A background app never reports that it
    /// finished launching, so running for half a second counts as ready.
    private static func startSystemEventsIfNeeded() async {
        let bundleID = AutomationTarget.systemEvents.rawValue
        guard NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).isEmpty,
              let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else { return }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.hides = true
        guard (try? await NSWorkspace.shared.openApplication(at: url, configuration: configuration)) != nil else {
            return
        }
        let deadline = ContinuousClock.now + .seconds(5)
        var firstSeen: ContinuousClock.Instant?
        while ContinuousClock.now < deadline {
            if !NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).isEmpty {
                let seen = firstSeen ?? ContinuousClock.now
                firstSeen = seen
                if ContinuousClock.now - seen >= .milliseconds(500) { return }
            }
            try? await Task.sleep(for: .milliseconds(100))
        }
    }
}
