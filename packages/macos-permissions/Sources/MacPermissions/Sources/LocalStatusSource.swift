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

/// Reads statuses in this process, through `PermissionChecks` only, so reading
/// can never make macOS ask. For an app whose own process is the one macOS
/// asks about.
///
/// A row whose usage string is missing from the app's Info.plist gets a note
/// naming the key: macOS kills an app that asks without one, so
/// `LivePermissionAsker` opens Settings for that row instead of asking.
///
/// Inside an app bundle macOS caches the plain reads (`MacPermission.hasPlainCheck`)
/// for the life of the process, so a permission switched on later never shows.
/// Pass `freshReads: .thisApp` to read those rows in a short-lived child instead.
public struct LocalStatusSource: PermissionStatusSource {
    /// Set once this app has made macOS ask about Local Network. Until then
    /// the status reads "not asked" without browsing, because a browse would ask.
    public static let localNetworkAskedKey = "MacPermissions.localNetworkAsked"

    /// Records that this app has asked about Local Network. `PermissionAsker`
    /// calls it; an app whose own feature already browses the network calls it
    /// when that feature runs, so people who used it see a live status.
    public static func markLocalNetworkAsked(in defaults: UserDefaults) {
        defaults.set(true, forKey: localNetworkAskedKey)
    }

    /// Each Automation answer is kept under this prefix plus the target's
    /// bundle ID, so a target that isn't running shows its last answer.
    static let automationAnswerKeyPrefix = "MacPermissions.automation."

    /// The last Automation answer seen for one target app, and when.
    struct AutomationAnswer: Equatable, Sendable {
        let status: PermissionStatus
        let date: Date

        init(status: PermissionStatus, date: Date) {
            self.status = status
            self.date = date
        }
    }

    /// Remembers `status` as the Automation answer for the app with
    /// `bundleID`, in `defaults` under `MacPermissions.automation.<bundleID>`.
    /// Unknown is no answer, so it leaves the record alone.
    /// `LocalStatusSource` calls it on each check of a running target and
    /// `LivePermissionAsker` after each ask. An app whose own feature sends
    /// Apple Events calls it with what that feature learned: `.denied` when
    /// an event fails with -1743 (`errAEEventNotPermitted`), so a remembered
    /// "allowed" doesn't outlive the person switching it off.
    public static func recordAutomationAnswer(
        _ status: PermissionStatus, for bundleID: String, at date: Date = Date(), in defaults: UserDefaults
    ) {
        guard status != .unknown else { return }
        defaults.set(
            [answerStatusKey: status.rawValue, answerDateKey: date], forKey: automationAnswerKeyPrefix + bundleID)
    }

    /// The last answer recorded for the app with `bundleID`, if any.
    static func lastAutomationAnswer(for bundleID: String, in defaults: UserDefaults) -> AutomationAnswer? {
        guard let record = defaults.dictionary(forKey: automationAnswerKeyPrefix + bundleID),
            let raw = record[answerStatusKey] as? String, let status = PermissionStatus(rawValue: raw),
            status != .unknown, let date = record[answerDateKey] as? Date
        else { return nil }
        return AutomationAnswer(status: status, date: date)
    }

    // The fields of one recorded answer.
    private static let answerStatusKey = "status"
    private static let answerDateKey = "date"

    private let checks: any PermissionChecks
    // UserDefaults is documented as thread-safe but isn't marked Sendable.
    nonisolated(unsafe) let defaults: UserDefaults
    // Read only; an Info.plist dictionary is never changed after loading.
    nonisolated(unsafe) private let infoDictionary: [String: Any]?
    private let now: @Sendable () -> Date
    /// Reads the plain rows in a child; nil reads them here. Internal so tests
    /// can see what `freshReads` built.
    let childReader: ChildProcessReader?

    /// `infoDictionary` is the app's Info.plist: where the usage strings and
    /// the declared Bonjour types are looked up. `freshReads` says where the
    /// plain rows are read; a child reads through the live checks, not `checks`,
    /// and a row it can't answer is read here.
    public init(
        checks: any PermissionChecks = LivePermissionChecks(), defaults: UserDefaults = .standard,
        infoDictionary: [String: Any]? = Bundle.main.infoDictionary, freshReads: FreshReads = .inProcess
    ) {
        let childReader: ChildProcessReader? =
            switch freshReads {
            case .inProcess: nil
            case .childProcess(let executableURL): ChildProcessReader(executableURL: executableURL)
            }
        self.init(
            checks: checks, defaults: defaults, infoDictionary: infoDictionary, childReader: childReader,
            now: { Date() })
    }

    /// Tests pass `now` to fix the clock the "as of" notes count from, and
    /// `childReader` to stand in for the child.
    init(
        checks: any PermissionChecks, defaults: UserDefaults, infoDictionary: [String: Any]?,
        childReader: ChildProcessReader? = nil, now: @escaping @Sendable () -> Date
    ) {
        self.checks = checks
        self.defaults = defaults
        self.infoDictionary = infoDictionary
        self.childReader = childReader
        self.now = now
    }

    /// A plain row is read in a child when `freshReads` says so.
    public nonisolated func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        if requirement.permission.hasPlainCheck {
            return await plainStatuses(for: [requirement])[requirement.id] ?? RequirementStatus(overall: .unknown)
        }
        return noted(await checkedStatus(for: requirement), requirement)
    }

    /// True with `freshReads: .childProcess`, where one read of every plain
    /// row costs one child and a read per row would cost one each.
    public var readsPlainRowsTogether: Bool { childReader != nil }

    /// Every plain row from one read (one child, with `freshReads: .childProcess`),
    /// the other rows each as `status(for:)` reads them, all at once, then the path.
    public func statuses(for requirements: [PermissionRequirement]) async -> StatusReport {
        var statuses: [String: RequirementStatus] = [:]
        await withTaskGroup(of: [String: RequirementStatus].self) { group in
            let plain = requirements.filter(\.permission.hasPlainCheck)
            if !plain.isEmpty { group.addTask { await self.plainStatuses(for: plain) } }
            for requirement in requirements where !requirement.permission.hasPlainCheck {
                group.addTask { [requirement.id: await self.status(for: requirement)] }
            }
            for await part in group { statuses.merge(part) { first, _ in first } }
        }
        return StatusReport(statuses: statuses, responsiblePath: await responsiblePath())
    }

    /// The plain rows' statuses: from one child read if there is a child
    /// reader, else (and for any row the child didn't answer) read here.
    private func plainStatuses(for requirements: [PermissionRequirement]) async -> [String: RequirementStatus] {
        var fromChild: [MacPermission: PermissionStatus] = [:]
        if let childReader {
            var permissions: [MacPermission] = []
            for requirement in requirements where !permissions.contains(requirement.permission) {
                permissions.append(requirement.permission)
            }
            fromChild = await childReader.read(permissions) ?? [:]
        }
        var statuses: [String: RequirementStatus] = [:]
        for requirement in requirements where statuses[requirement.id] == nil {
            let overall = fromChild[requirement.permission]
                ?? Self.plainStatus(requirement.permission, checks: checks) ?? .unknown
            statuses[requirement.id] = noted(RequirementStatus(overall: overall), requirement)
        }
        return statuses
    }

    /// `status` with a note naming any usage key the app's Info.plist lacks.
    private func noted(_ status: RequirementStatus, _ requirement: PermissionRequirement) -> RequirementStatus {
        let missing = missingUsageDescriptionKeys(for: [requirement], infoDictionary: infoDictionary)
        guard !missing.isEmpty else { return status }
        var status = status
        let note = "This app's Info.plist is missing \(joinedNames(missing))"
        status.note = [note, status.note].compactMap { $0 }.joined(separator: "\n")
        return status
    }

    /// A plain permission's status through `checks`; nil when it has no plain
    /// check. The one mapping both this source and `PermissionProbe` use.
    static func plainStatus(_ permission: MacPermission, checks: any PermissionChecks) -> PermissionStatus? {
        switch permission {
        case .automation, .localNetwork, .notifications: return nil
        case .fullDiskAccess:
            return permission.tccService.map(checks.tcc) ?? .unknown
        case .desktopFolder, .documentsFolder, .downloadsFolder:
            guard let service = permission.tccService else { return .unknown }
            let direct = checks.tcc(service)
            if direct == .granted { return .granted }
            if let allFiles = MacPermission.fullDiskAccess.tccService, checks.tcc(allFiles) == .granted {
                return .granted
            }
            return direct
        case .accessibility: return checks.accessibility()
        case .screenRecording: return checks.screenRecording()
        case .contacts: return checks.contacts()
        case .calendars: return checks.calendars()
        case .reminders: return checks.reminders()
        case .photos: return checks.photos()
        case .microphone: return checks.microphone()
        case .camera: return checks.camera()
        case .speechRecognition: return checks.speechRecognition()
        case .bluetooth: return checks.bluetooth()
        case .inputMonitoring: return checks.inputMonitoring()
        }
    }

    /// The rows without a plain check; a plain one reads through `plainStatus`.
    private func checkedStatus(for requirement: PermissionRequirement) async -> RequirementStatus {
        switch requirement.permission {
        case .automation: return await automationStatus(for: requirement.automationTargets)
        case .localNetwork: return await localNetworkStatus(for: requirement)
        case .notifications: return RequirementStatus(overall: await checks.notifications())
        default: return RequirementStatus(overall: Self.plainStatus(requirement.permission, checks: checks) ?? .unknown)
        }
    }

    public func responsiblePath() async -> String? {
        TCCPreflight.responsibleProcessPath()
    }

    /// Only installed targets count. A running target is checked, and its
    /// answer recorded. One that isn't running can't be checked, nor can a
    /// running one whose check fails: it shows the last recorded answer, with
    /// how old it is, or else reads unknown and the note says to open it.
    private func automationStatus(for targets: [AutomationTarget]) async -> RequirementStatus {
        let checks = checks
        let installed = targets.filter { checks.isInstalled(bundleID: $0.bundleID) }
        guard !installed.isEmpty else {
            return RequirementStatus(overall: .unknown, note: "None of these apps are installed")
        }
        let now = now()
        var statuses: [String: PermissionStatus] = [:]
        var toOpen: [String] = []
        var remembered: [String] = []
        for target in installed {
            let bundleID = target.bundleID
            var status = PermissionStatus.unknown
            if checks.isRunning(bundleID: bundleID) {
                // The Apple Events check can block, so it never runs on the caller's actor.
                status = await Task.detached { checks.automation(bundleID: bundleID) }.value
                Self.recordAutomationAnswer(status, for: bundleID, at: now, in: defaults)
            }
            // Not running, or running but the check couldn't answer.
            if status == .unknown, let answer = Self.lastAutomationAnswer(for: bundleID, in: defaults) {
                status = answer.status
                let age = timeAgo(answer.date, now: now)
                remembered.append("\(target.name): \(answer.status.rememberedWords) as of \(age)")
            }
            statuses[bundleID] = status
            if status == .unknown { toOpen.append(target.name) }
        }
        let lines = (toOpen.isEmpty ? [] : ["Open \(joinedNames(toOpen)) to check"]) + remembered
        let note = lines.isEmpty ? nil : lines.joined(separator: "\n")
        return RequirementStatus(overall: Self.combined(Array(statuses.values)), targets: statuses, note: note)
    }

    /// Without a Bonjour type to browse for there is no way to tell, asked or
    /// not. Never asked: not determined, without browsing, since a browse would ask.
    private func localNetworkStatus(for requirement: PermissionRequirement) async -> RequirementStatus {
        guard let serviceType = resolvedBonjourServiceType(requirement: requirement, infoDictionary: infoDictionary)
        else { return RequirementStatus(overall: .unknown, note: "Can't check from here") }
        guard defaults.bool(forKey: Self.localNetworkAskedKey) else { return RequirementStatus(overall: .notDetermined) }
        return RequirementStatus(overall: await checks.localNetworkProbe(serviceType: serviceType))
    }

    /// One status for several targets: any denied wins, then any not asked,
    /// then all granted; anything else is unknown.
    private static func combined(_ statuses: [PermissionStatus]) -> PermissionStatus {
        if statuses.contains(.denied) { return .denied }
        if statuses.contains(.notDetermined) { return .notDetermined }
        if !statuses.isEmpty, statuses.allSatisfy({ $0 == .granted }) { return .granted }
        return .unknown
    }
}

/// Where `LocalStatusSource` reads the plain rows (`MacPermission.hasPlainCheck`).
public enum FreshReads: Sendable {
    /// In this process. Inside an app bundle macOS answers from a cache after
    /// the first read, so a change made in System Settings doesn't show.
    case inProcess
    /// In a short-lived child: `executableURL` started with
    /// `PermissionProbe.argument`. Its `main` must call
    /// `PermissionProbe.runIfRequested()` first, before any UI. Once two
    /// child reads in a row fail (nothing usable printed, or past 5 seconds),
    /// this process starts no more and reads here, logging why once.
    case childProcess(executableURL: URL)

    /// This app's own executable; `.inProcess` when it can't be found, or
    /// when this process is itself a probe child. Pass it only once `main`
    /// calls `PermissionProbe.runIfRequested()` first: otherwise a refresh
    /// starts a second copy of the app (twice, then child reads turn off).
    public static var thisApp: FreshReads {
        thisApp(environment: ProcessInfo.processInfo.environment, executableURL: Bundle.main.executableURL)
    }

    static func thisApp(environment: [String: String], executableURL: URL?) -> FreshReads {
        guard !PermissionProbe.isProbeChild(environment: environment), let executableURL else { return .inProcess }
        return .childProcess(executableURL: executableURL)
    }
}

/// The usage keys `requirements` need that `infoDictionary` lacks or leaves
/// empty, each once, in the requirements' order.
///
/// macOS kills an app that asks for camera, microphone, contacts and the like
/// without the matching string, so an app's own test should assert this is
/// empty for its requirements and `Bundle.main.infoDictionary`.
public func missingUsageDescriptionKeys(
    for requirements: [PermissionRequirement], infoDictionary: [String: Any]?
) -> [String] {
    var missing: [String] = []
    for key in requirements.flatMap(\.permission.usageDescriptionKeys) where !missing.contains(key) {
        if let value = infoDictionary?[key] as? String, !value.isEmpty { continue }
        missing.append(key)
    }
    return missing
}

/// The hardened-runtime entitlements that the app's usage strings need and its
/// signature lacks, sorted, each once.
///
/// Under the hardened runtime, macOS refuses some prompts silently when the
/// signature has no matching entitlement. tccd logs "Prompting policy for
/// hardened runtime; service: kTCCServiceAppleEvents requires entitlement
/// com.apple.security.automation.apple-events but it is missing", then "Policy
/// disallows prompt". No dialog appears; the app just fails. This matters only
/// for apps signed with the hardened runtime. A usage string counts only when
/// it is a non-empty string; an entitlement counts only when it is `true`.
public func missingHardenedRuntimeEntitlements(
    infoDictionary: [String: Any],
    entitlements: [String: Any]
) -> [String] {
    let needed: [(entitlement: String, usageKeys: [String])] = [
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
    var missing: Set<String> = []
    for (entitlement, usageKeys) in needed {
        let used = usageKeys.contains { key in
            if let value = infoDictionary[key] as? String { return !value.isEmpty }
            return false
        }
        if used, (entitlements[entitlement] as? Bool) != true { missing.insert(entitlement) }
    }
    return missing.sorted()
}

/// The Bonjour service type to browse for Local Network: the requirement's
/// own, else the first one the app declares in `NSBonjourServices`. Nil if
/// neither names one: macOS only lets an app browse for types it declares, so
/// a browse for anything else would be refused whatever the setting.
public func resolvedBonjourServiceType(requirement: PermissionRequirement, infoDictionary: [String: Any]?) -> String? {
    if let declared = requirement.bonjourServiceType, !declared.isEmpty { return declared }
    if let services = infoDictionary?["NSBonjourServices"] as? [String], let first = services.first, !first.isEmpty {
        return first
    }
    return nil
}

/// How long ago `date` was, in a few words: "a moment ago", "5 minutes ago",
/// "1 hour ago", "2 days ago".
func timeAgo(_ date: Date, now: Date) -> String {
    func count(_ value: Int, _ unit: String) -> String { value == 1 ? "1 \(unit) ago" : "\(value) \(unit)s ago" }
    let seconds = Int(now.timeIntervalSince(date))
    switch seconds {
    case ..<60: return "a moment ago"
    case ..<3_600: return count(seconds / 60, "minute")
    case ..<86_400: return count(seconds / 3_600, "hour")
    default: return count(seconds / 86_400, "day")
    }
}

extension PermissionStatus {
    /// A remembered answer in the words of its pill, for the "as of" note.
    fileprivate var rememberedWords: String {
        switch self {
        case .granted: "allowed"
        case .denied: "off"
        case .notDetermined: "not asked yet"
        case .unknown: "can't check"
        }
    }
}

/// "A", "A and B", "A, B and C".
func joinedNames(_ names: [String]) -> String {
    guard names.count > 1, let last = names.last else { return names.first ?? "" }
    return names.dropLast().joined(separator: ", ") + " and " + last
}
