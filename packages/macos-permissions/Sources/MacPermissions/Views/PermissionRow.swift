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

import SwiftUI

/// One permission: its icon, name and the app's reason, a live status pill, and
/// at most one button. While the row's ask runs, a spinner shows beside the
/// button and the button is disabled.
public struct PermissionRow: View {
    static let dragHint =
        "Click + below the list in System Settings, then drag the icon above into the window that opens."

    /// The hint under a row's icon on `osVersion`, for the app at `appURL`:
    /// "+" opens a window to drag into only from macOS 27.3; before, the icon
    /// goes straight into the list, or "+" adds the app. Either way the app may
    /// be listed already, switched off: a `denied` status doesn't say whether
    /// it is, so the hint covers both.
    static func dragHint(for osVersion: OperatingSystemVersion, appURL: URL) -> String {
        let name = Instructions.appName(appURL)
        guard GuideConstants.usesOpenPanel(osVersion) else { return Instructions.dragOrPlus(appName: name) }
        return dragHint + " " + Instructions.alreadyListed(appName: name)
    }

    private let requirement: PermissionRequirement
    private let status: RequirementStatus?
    private let isAsking: Bool
    private let isAnyAsking: Bool
    private let onAllow: () -> Void
    private let onOpenSettings: () -> Void
    /// The row the docked panel's drag section is for: that row leaves the icon to the section.
    @Environment(\.dragSectionRowID) private var dragSectionRowID
    @Environment(\.macOSVersion) private var osVersion

    /// A nil `status` means the first check hasn't finished yet. `isAsking` is
    /// true while the row's ask runs (`PermissionCenter.asking`). `isAnyAsking`
    /// is true while any row's ask runs (`PermissionCenter.isAnyAsking`); it
    /// disables every Allow button, since asks go one at a time.
    public init(
        requirement: PermissionRequirement,
        status: RequirementStatus?,
        isAsking: Bool = false,
        isAnyAsking: Bool = false,
        onAllow: @escaping () -> Void,
        onOpenSettings: @escaping () -> Void
    ) {
        self.requirement = requirement
        self.status = status
        self.isAsking = isAsking
        self.isAnyAsking = isAnyAsking
        self.onAllow = onAllow
        self.onOpenSettings = onOpenSettings
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: requirement.permission.symbolName)
                .font(.title2)
                .foregroundStyle(.secondary)
                .frame(width: 28, height: 28)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(requirement.permission.title).font(.headline)
                    statusView
                }
                Text(requirement.reason)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                ForEach(requirement.hints(for: status), id: \.self) { hint in
                    Text(hint).font(.caption).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                ForEach(Array(requirement.targetLines(for: status).enumerated()), id: \.offset) { _, line in
                    HStack(spacing: 6) {
                        Text(line.name).font(.callout)
                        PillView(pill: StatusPill(permission: requirement.permission, status: line.status))
                    }
                }
                .padding(.top, 2)
                if let note = status?.note {
                    Text(note).font(.caption).foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let appURL = requirement.draggableAppURL(for: status), dragSectionRowID != requirement.id {
                    VStack(alignment: .leading, spacing: 6) {
                        DraggableAppIcon(appURL: appURL)
                        Text(Self.dragHint(for: osVersion, appURL: appURL)).font(.caption).foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.top, 4)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: 8) {
                if isAsking {
                    ProgressView()
                        .controlSize(.small)
                        .accessibilityLabel("Asking for \(requirement.permission.title)")
                }
                if let action = RowAction(requirement: requirement, status: status) {
                    Button(action.title, action: action == .allow ? onAllow : onOpenSettings)
                        .fixedSize()
                        .disabled(Self.isDisabled(action: action, isAsking: isAsking, isAnyAsking: isAnyAsking))
                        .accessibilityLabel(action.accessibilityLabel(for: requirement.permission))
                }
            }
        }
        .padding(.vertical, 6)
    }

    /// A button is off while its own row asks. Every Allow button is also off
    /// while any row asks: asks go one at a time. Open Settings still works.
    static func isDisabled(action: RowAction, isAsking: Bool, isAnyAsking: Bool) -> Bool {
        isAsking || (action == .allow && isAnyAsking)
    }

    @ViewBuilder private var statusView: some View {
        if let status {
            PillView(pill: StatusPill(permission: requirement.permission, status: status.overall))
        } else {
            HStack(spacing: 4) {
                ProgressView().controlSize(.mini)
                Text("Checking…").font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

/// A small capsule with a coloured dot and the status in words.
private struct PillView: View {
    let pill: StatusPill

    var body: some View {
        HStack(spacing: 4) {
            Circle().fill(pill.tint.color).frame(width: 6, height: 6)
            Text(pill.text).font(.caption.weight(.medium))
        }
        .padding(.horizontal, 7)
        .padding(.vertical, 2)
        .background(pill.tint.color.opacity(0.15), in: Capsule())
        .accessibilityElement(children: .combine)
    }
}

// MARK: - What a row shows, worked out without drawing

/// Which row the drag section above the list is for (`dragSectionRowID`).
private struct DragSectionRowKey: EnvironmentKey {
    static let defaultValue: String? = nil
}

private struct MacOSVersionKey: EnvironmentKey {
    static let defaultValue = ProcessInfo.processInfo.operatingSystemVersion
}

extension EnvironmentValues {
    /// The ID of the row the drag section above the list is for, if one shows.
    var dragSectionRowID: String? {
        get { self[DragSectionRowKey.self] }
        set { self[DragSectionRowKey.self] = newValue }
    }

    /// The macOS version the rows word their hints for: the running one, unless a test sets another.
    var macOSVersion: OperatingSystemVersion {
        get { self[MacOSVersionKey.self] }
        set { self[MacOSVersionKey.self] = newValue }
    }
}

/// The words and colour on a status pill.
struct StatusPill: Equatable {
    enum Tint: Equatable {
        case green, orange, grey

        var color: Color {
            switch self {
            case .green: .green
            case .orange: .orange
            case .grey: .secondary
            }
        }
    }

    let text: String
    let tint: Tint

    init(text: String, tint: Tint) {
        self.text = text
        self.tint = tint
    }

    init(permission: MacPermission, status: PermissionStatus) {
        switch status {
        case .granted:
            self.init(text: "Allowed", tint: .green)
        case .denied:
            self.init(text: "Off", tint: .orange)
        case .notDetermined:
            // These two only answer yes or no, so "no" may mean the person switched it off.
            let yesOrNoOnly = permission == .accessibility || permission == .screenRecording
            self.init(text: yesOrNoOnly ? "Not allowed" : "Not asked yet", tint: .grey)
        case .unknown:
            self.init(text: "Can't check", tint: .grey)
        }
    }
}

/// The row's one button.
enum RowAction: Equatable {
    case allow
    case openSettings

    /// Nil when there is nothing to do: granted, or the first check is still
    /// running. A helper's permission can't be asked for from this app, so a
    /// helper's row opens Settings, unless the helper can ask (`helperCanAsk`)
    /// and the permission hasn't been asked yet. After a "No" or when the state
    /// is unknown it is Settings again: macOS never asks twice.
    init?(status: RequirementStatus?, origin: StatusOrigin, helperCanAsk: Bool = false) {
        switch status?.overall {
        case .notDetermined:
            if case .helper = origin {
                self = helperCanAsk ? .allow : .openSettings
            } else {
                self = .allow
            }
        case .denied, .unknown: self = .openSettings
        case .granted, nil: return nil
        }
    }

    /// The button for one row: the rule above, with two exceptions for rows
    /// this app asks about itself.
    ///
    /// - Automation: a target that isn't running can't be read, and the
    ///   Automation pane lists no app that never asked, so Settings would be a
    ///   dead end. "Allow…" (which launches each target hidden and asks) while
    ///   no installed target is switched off and at least one isn't known to be
    ///   on; "Open Settings" once one is off, since macOS won't ask again;
    ///   nothing when none is installed or all are on.
    /// - Full Disk Access: macOS never asks, so "Open Settings", where the
    ///   person drags the app in.
    init?(requirement: PermissionRequirement, status: RequirementStatus?) {
        guard case .local = requirement.origin, let status else {
            self.init(status: status, origin: requirement.origin, helperCanAsk: requirement.helperCanAsk)
            return
        }
        switch requirement.permission {
        case .automation:
            // `targets` holds the installed targets only.
            let installed = Array(status.targets.values)
            if installed.contains(.denied) {
                self = .openSettings
            } else if installed.contains(where: { $0 != .granted }) {
                self = .allow
            } else {
                return nil
            }
        case .fullDiskAccess:
            guard status.overall != .granted else { return nil }
            self = .openSettings
        default:
            self.init(status: status, origin: requirement.origin, helperCanAsk: requirement.helperCanAsk)
        }
    }

    var title: String {
        switch self {
        case .allow: "Allow…"
        case .openSettings: "Open Settings"
        }
    }

    /// What VoiceOver reads, naming the permission the button is for.
    func accessibilityLabel(for permission: MacPermission) -> String {
        switch self {
        case .allow: "Allow \(permission.title)"
        case .openSettings: "Open Settings for \(permission.title)"
        }
    }
}

/// One Automation target app and its own status.
struct TargetLine: Equatable {
    let name: String
    let status: PermissionStatus
}

extension MacPermission {
    /// Where to go once System Settings opens, for a permission its link can't
    /// reach: the Local Network link opens Privacy & Security, not Local Network.
    var settingsHint: String? {
        self == .localNetwork ? "In Privacy & Security, open Local Network." : nil
    }

    /// Whether this permission's list in System Settings has a + button, so an
    /// app can be added by dragging it in.
    var acceptsDraggedApps: Bool {
        switch self {
        case .accessibility, .screenRecording, .fullDiskAccess, .inputMonitoring: true
        default: false
        }
    }
}

extension PermissionRequirement {
    /// The extra lines under the reason. Shown only once a check says the
    /// permission is not on, so rows don't flicker while the first check runs.
    func hints(for status: RequirementStatus?) -> [String] {
        guard let status, status.overall != .granted else { return [] }
        return [permission.settingsHint, reopenHint].compactMap { $0 }
    }

    /// Screen Recording's caution until it is on. It names the helper when the
    /// permission is the helper's, since that is the app macOS asks to reopen.
    private var reopenHint: String? {
        guard permission == .screenRecording else { return nil }
        return "macOS may ask you to reopen \(helperAppName ?? "the app")."
    }

    /// The helper's name from its location, when the row is a helper's.
    var helperAppName: String? {
        guard case .helper(let appURL?) = origin else { return nil }
        return appURL.deletingPathExtension().lastPathComponent
    }

    /// The Automation targets the status reports, named, in the order the app listed them.
    func targetLines(for status: RequirementStatus?) -> [TargetLine] {
        guard let status else { return [] }
        return automationTargets.compactMap { target in
            status.targets[target.bundleID].map { TargetLine(name: target.name, status: $0) }
        }
    }

    /// The app to offer for dragging into System Settings, when the row should
    /// show it: a check that says the permission is not on, and either a helper
    /// with a known location whose list takes dragged apps, or this app's own
    /// Full Disk Access row (`localAppURL`), since macOS never asks for that one.
    /// Other local rows need no icon: their ask adds the app to the list.
    func draggableAppURL(for status: RequirementStatus?, localAppURL: URL = Bundle.main.bundleURL) -> URL? {
        guard let status, status.overall != .granted else { return nil }
        switch origin {
        case .helper(let appURL?) where permission.acceptsDraggedApps:
            return appURL
        case .local where permission == .fullDiskAccess:
            return localAppURL
        default:
            return nil
        }
    }
}
