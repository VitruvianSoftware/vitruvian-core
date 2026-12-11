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

    private let checks: any PermissionChecks
    // UserDefaults is documented as thread-safe but isn't marked Sendable.
    nonisolated(unsafe) let defaults: UserDefaults
    // Read only; an Info.plist dictionary is never changed after loading.
    nonisolated(unsafe) private let infoDictionary: [String: Any]?

    /// `infoDictionary` is the app's Info.plist: where the usage strings and
    /// the declared Bonjour types are looked up.
    public init(
        checks: any PermissionChecks = LivePermissionChecks(), defaults: UserDefaults = .standard,
        infoDictionary: [String: Any]? = Bundle.main.infoDictionary
    ) {
        self.checks = checks
        self.defaults = defaults
        self.infoDictionary = infoDictionary
    }

    public nonisolated func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        var status = await checkedStatus(for: requirement)
        let missing = missingUsageDescriptionKeys(for: [requirement], infoDictionary: infoDictionary)
        if !missing.isEmpty {
            let note = "This app's Info.plist is missing \(joinedNames(missing))"
            status.note = [note, status.note].compactMap { $0 }.joined(separator: "\n")
        }
        return status
    }

    private func checkedStatus(for requirement: PermissionRequirement) async -> RequirementStatus {
        let overall: PermissionStatus
        switch requirement.permission {
        case .automation:
            return await automationStatus(for: requirement.automationTargets)
        case .localNetwork:
            return await localNetworkStatus(for: requirement)
        case .fullDiskAccess, .desktopFolder, .documentsFolder, .downloadsFolder:
            overall = requirement.permission.tccService.map(checks.tcc) ?? .unknown
        case .accessibility: overall = checks.accessibility()
        case .screenRecording: overall = checks.screenRecording()
        case .notifications: overall = await checks.notifications()
        case .contacts: overall = checks.contacts()
        case .calendars: overall = checks.calendars()
        case .reminders: overall = checks.reminders()
        case .photos: overall = checks.photos()
        case .microphone: overall = checks.microphone()
        case .camera: overall = checks.camera()
        case .speechRecognition: overall = checks.speechRecognition()
        case .bluetooth: overall = checks.bluetooth()
        case .inputMonitoring: overall = checks.inputMonitoring()
        }
        return RequirementStatus(overall: overall)
    }

    public func responsiblePath() async -> String? {
        TCCPreflight.responsibleProcessPath()
    }

    /// Only installed targets count. A target that isn't running can't be
    /// checked, so it reads unknown and the note says to open it.
    private func automationStatus(for targets: [AutomationTarget]) async -> RequirementStatus {
        let checks = checks
        let installed = targets.filter { checks.isInstalled(bundleID: $0.bundleID) }
        guard !installed.isEmpty else {
            return RequirementStatus(overall: .unknown, note: "None of these apps are installed")
        }
        var statuses: [String: PermissionStatus] = [:]
        var toOpen: [String] = []
        for target in installed {
            var status = PermissionStatus.unknown
            if checks.isRunning(bundleID: target.bundleID) {
                let bundleID = target.bundleID
                // The Apple Events check can block, so it never runs on the caller's actor.
                status = await Task.detached { checks.automation(bundleID: bundleID) }.value
            }
            statuses[target.bundleID] = status
            if status == .unknown { toOpen.append(target.name) }
        }
        let note = toOpen.isEmpty ? nil : "Open \(joinedNames(toOpen)) to check"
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

/// "A", "A and B", "A, B and C".
func joinedNames(_ names: [String]) -> String {
    guard names.count > 1, let last = names.last else { return names.first ?? "" }
    return names.dropLast().joined(separator: ", ") + " and " + last
}
