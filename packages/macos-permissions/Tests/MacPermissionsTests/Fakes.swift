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

/// A `PermissionChecks` whose answers the test sets. Every call is logged in
/// `calls` as `name` or `name(argument)`, so a test can see exactly which
/// checks ran.
final class FakeChecks: PermissionChecks, @unchecked Sendable {
    var accessibilityResult: PermissionStatus = .unknown
    var screenRecordingResult: PermissionStatus = .unknown
    var tccResults: [String: PermissionStatus] = [:]
    var notificationsResult: PermissionStatus = .unknown
    var contactsResult: PermissionStatus = .unknown
    var calendarsResult: PermissionStatus = .unknown
    var remindersResult: PermissionStatus = .unknown
    var photosResult: PermissionStatus = .unknown
    var microphoneResult: PermissionStatus = .unknown
    var cameraResult: PermissionStatus = .unknown
    var speechRecognitionResult: PermissionStatus = .unknown
    var bluetoothResult: PermissionStatus = .unknown
    var inputMonitoringResult: PermissionStatus = .unknown
    /// Bundle IDs that read as installed.
    var installed: Set<String> = []
    /// Bundle IDs that read as running.
    var running: Set<String> = []
    var automationResults: [String: PermissionStatus] = [:]
    var localNetworkResult: PermissionStatus = .unknown

    private let lock = NSLock()
    private var log: [String] = []

    /// Every check that ran, in order.
    var calls: [String] { lock.withLock { log } }

    private func record(_ call: String) {
        lock.withLock { log.append(call) }
    }

    func accessibility() -> PermissionStatus {
        record("accessibility")
        return accessibilityResult
    }

    func screenRecording() -> PermissionStatus {
        record("screenRecording")
        return screenRecordingResult
    }

    func tcc(_ service: String) -> PermissionStatus {
        record("tcc(\(service))")
        return tccResults[service] ?? .unknown
    }

    func notifications() async -> PermissionStatus {
        record("notifications")
        return notificationsResult
    }

    func contacts() -> PermissionStatus {
        record("contacts")
        return contactsResult
    }

    func calendars() -> PermissionStatus {
        record("calendars")
        return calendarsResult
    }

    func reminders() -> PermissionStatus {
        record("reminders")
        return remindersResult
    }

    func photos() -> PermissionStatus {
        record("photos")
        return photosResult
    }

    func microphone() -> PermissionStatus {
        record("microphone")
        return microphoneResult
    }

    func camera() -> PermissionStatus {
        record("camera")
        return cameraResult
    }

    func speechRecognition() -> PermissionStatus {
        record("speechRecognition")
        return speechRecognitionResult
    }

    func bluetooth() -> PermissionStatus {
        record("bluetooth")
        return bluetoothResult
    }

    func inputMonitoring() -> PermissionStatus {
        record("inputMonitoring")
        return inputMonitoringResult
    }

    func isInstalled(bundleID: String) -> Bool {
        record("isInstalled(\(bundleID))")
        return installed.contains(bundleID)
    }

    func isRunning(bundleID: String) -> Bool {
        record("isRunning(\(bundleID))")
        return running.contains(bundleID)
    }

    func automation(bundleID: String) -> PermissionStatus {
        record("automation(\(bundleID))")
        return automationResults[bundleID] ?? .unknown
    }

    func localNetworkProbe(serviceType: String) async -> PermissionStatus {
        record("localNetworkProbe(\(serviceType))")
        return localNetworkResult
    }
}

/// A `PermissionAsker` that only records what it was asked to do.
final class FakeAsker: PermissionAsker, @unchecked Sendable {
    private let lock = NSLock()
    private var askedIDs: [String] = []
    private var openedPermissions: [MacPermission] = []
    private var askedHelperIDs: [String] = []
    private var askHelperResult = false
    private var onAskHelper: (@Sendable () async -> Void)?

    /// The IDs of the requirements asked for, in order.
    var asked: [String] { lock.withLock { askedIDs } }
    /// The permissions whose Settings pane was opened, in order.
    var opened: [MacPermission] { lock.withLock { openedPermissions } }

    /// The IDs the helper was asked for, in order.
    var askedHelper: [String] { lock.withLock { askedHelperIDs } }

    /// What `askHelper` returns (false by default, like the protocol's default),
    /// and what runs while it waits, so a test can look at the center mid-ask.
    func answerHelper(_ result: Bool, during: (@Sendable () async -> Void)? = nil) {
        lock.withLock {
            askHelperResult = result
            onAskHelper = during
        }
    }

    func ask(_ requirement: PermissionRequirement) async {
        lock.withLock { askedIDs.append(requirement.id) }
    }

    func askHelper(_ requirement: PermissionRequirement) async -> Bool {
        let (result, during) = lock.withLock { () -> (Bool, (@Sendable () async -> Void)?) in
            askedHelperIDs.append(requirement.id)
            return (askHelperResult, onAskHelper)
        }
        await during?()
        return result
    }

    func openSettings(_ permission: MacPermission) {
        lock.withLock { openedPermissions.append(permission) }
    }
}

/// A `PermissionStatusSource` that returns canned statuses by requirement ID and
/// records which IDs it was asked about.
final class FakeSource: PermissionStatusSource, @unchecked Sendable {
    private let canned: [String: RequirementStatus]
    private let path: String?
    private let lock = NSLock()
    private var log: [String] = []

    init(_ canned: [String: RequirementStatus] = [:], responsiblePath: String? = nil) {
        self.canned = canned
        self.path = responsiblePath
    }

    /// The requirement IDs asked about, in order.
    var calls: [String] { lock.withLock { log } }

    func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        lock.withLock { log.append(requirement.id) }
        return canned[requirement.id] ?? RequirementStatus(overall: .unknown, targets: [:], note: nil)
    }

    func responsiblePath() async -> String? { path }
}

/// An Info.plist with every usage key the package knows, so a status read
/// adds no "missing key" note.
func infoWithEveryUsageKey() -> [String: Any] {
    var info: [String: Any] = [:]
    for key in MacPermission.allCases.flatMap(\.usageDescriptionKeys) { info[key] = "A test reason." }
    return info
}

/// A helper fetch that never answers on its own and ignores cancellation, like
/// a helper stuck mid-reply. `releaseAll` (or the safety valve, so a broken
/// build fails a test instead of hanging it) makes every waiting fetch throw.
final class StuckFetch: @unchecked Sendable {
    private let lock = NSLock()
    private var waiting: [CheckedContinuation<HelperPermissionReport, any Error>] = []
    private var released = false
    private var count = 0

    init(giveUpAfter: Duration = .seconds(3)) {
        Task { [weak self] in
            try? await Task.sleep(for: giveUpAfter)
            self?.releaseAll()
        }
    }

    /// How many fetches have started.
    var started: Int { lock.withLock { count } }

    func fetch() async throws -> HelperPermissionReport {
        try await withCheckedThrowingContinuation { continuation in
            let isReleased = lock.withLock { () -> Bool in
                count += 1
                if !released { waiting.append(continuation) }
                return released
            }
            if isReleased { continuation.resume(throwing: CancellationError()) }
        }
    }

    func releaseAll() {
        let all = lock.withLock { () -> [CheckedContinuation<HelperPermissionReport, any Error>] in
            released = true
            defer { waiting = [] }
            return waiting
        }
        for continuation in all { continuation.resume(throwing: CancellationError()) }
    }
}

/// Counts calls from any thread.
final class CallCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var value = 0

    var count: Int { lock.withLock { value } }

    func increment() { lock.withLock { value += 1 } }
}

/// Records the URLs an asker opens instead of opening them.
final class URLRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var opened: [URL] = []

    var urls: [URL] { lock.withLock { opened } }

    func open(_ url: URL) { lock.withLock { opened.append(url) } }
}

/// Waits, and notes the moment it is cancelled. Stands in for a helper fetch
/// that stops when cancelled, or for the time limit's own timer.
final class CancellationWatch: @unchecked Sendable {
    private let lock = NSLock()
    private var cancelledAt: ContinuousClock.Instant?

    /// When the wait was cancelled; nil if it wasn't (yet).
    var cancelled: ContinuousClock.Instant? { lock.withLock { cancelledAt } }

    func wait(_ duration: Duration) async throws {
        do {
            try await Task.sleep(for: duration)
        } catch {
            lock.withLock { cancelledAt = ContinuousClock.now }
            throw error
        }
    }
}

/// Records strings from any thread, in order.
final class StringLog: @unchecked Sendable {
    private let lock = NSLock()
    private var entries: [String] = []

    var all: [String] { lock.withLock { entries } }

    func append(_ entry: String) { lock.withLock { entries.append(entry) } }
}
