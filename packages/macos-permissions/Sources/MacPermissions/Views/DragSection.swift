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
import SwiftUI

/// What the drag section tells the person to do.
enum Instructions: Equatable {
    /// One line: before macOS 27.3, the list takes the icon directly.
    case text(String)
    /// The numbered steps through "+" and the Open panel (macOS 27.3 and later),
    /// and the line for an app that is in the list already.
    case steps([Step], alreadyListed: String)

    static let dragIntoList = "Drag the icon into the list in System Settings."
    static let clickPlus = "Click + below the list in System Settings."
    static let dragIntoPanel = "Drag the icon into the window that opens."
    static let clickAdd = "Click Add."

    /// The one line before macOS 27.3: drag the icon in, or use the list's "+"
    /// (some people don't know they can drag), or switch the app on if it is
    /// there already.
    static func dragOrPlus(appName: String) -> String {
        "Drag the icon into the list in System Settings, or click + below the list and choose \(appName). "
            + "If it's already there, switch it on."
    }

    /// The line under the 27.3 steps: the app may be in the list already, switched off.
    static func alreadyListed(appName: String) -> String {
        "If \(appName) is already there, switch it on."
    }

    /// The name people see for the app at `url`: its file name without ".app".
    static func appName(_ url: URL) -> String {
        url.deletingPathExtension().lastPathComponent
    }

    /// The instruction for a drag permission's row that isn't on. `status`
    /// doesn't change the words: `denied` is no proof the app is in the list.
    /// macOS answers "not allowed" for Full Disk Access whether it is listed or
    /// not, and keeps a denied Accessibility record for an app it doesn't show.
    /// So every row offers the icon, and says to switch the app on if it is
    /// there already. Before macOS 27.3 the icon goes straight into the list
    /// (or "+" adds it); from 27.3, "+" opens an Open panel, and the steps
    /// follow whether it is up (`openPanelVisible`) and whether the icon was
    /// dropped into it (`droppedIntoOpenPanel`).
    static func `for`(
        permission: MacPermission, status: PermissionStatus, osVersion: OperatingSystemVersion,
        openPanelVisible: Bool, droppedIntoOpenPanel: Bool = false, appName: String
    ) -> Instructions {
        guard GuideConstants.usesOpenPanel(osVersion) else { return .text(dragOrPlus(appName: appName)) }
        let texts = [clickPlus, dragIntoPanel, clickAdd]
        // "+" is done once its panel is up; dragging into it is then the step at
        // hand, and once the icon is in it, Add is.
        let current = !openPanelVisible ? 0 : droppedIntoOpenPanel ? 2 : 1
        return .steps(
            texts.enumerated().map { index, text in
                Step(
                    number: index + 1, text: text,
                    state: index < current ? .done : index == current ? .current : .upcoming)
            },
            alreadyListed: alreadyListed(appName: appName))
    }

    /// The line beside the icon: what to do with it now.
    var caption: String {
        switch self {
        case .text(let text):
            return text
        case .steps(let steps, _):
            switch steps.firstIndex(where: { $0.state == .current }) {
            case 1: return "Drag the icon into the window that's open, then click Add."
            case 2: return "Click Add in the window that's open."
            default: return "Click + below the list, then drag the icon into the window that opens."
            }
        }
    }

    /// Where the icon goes, for VoiceOver and the tooltip.
    var destination: String {
        switch self {
        case .text: "the list in System Settings"
        case .steps: "the window that opens when you click + in System Settings"
        }
    }

}

/// The row the drag section is for, and what it shows.
struct DragSectionState: Equatable {
    let rowID: String
    let permission: MacPermission
    let status: PermissionStatus
    /// The app to drag in: the helper's, or this app's for its own rows.
    let appURL: URL
}

/// Shown in the docked panel while a drag permission's pane is open and its
/// row isn't on: the app's icon to drag into System Settings, and what to do
/// with it.
struct DragSection: View {
    let permission: MacPermission
    let status: PermissionStatus
    let appURL: URL
    let openPanelVisible: Bool
    let droppedIntoOpenPanel: Bool
    let osVersion: OperatingSystemVersion
    let onDragBegan: () -> Void
    /// Says whether the icon was dropped somewhere that took it.
    let onDragEnded: (_ dropped: Bool) -> Void
    /// Told where the icon is, for the ghost drag; nil outside the docked panel.
    let anchor: GhostAnchor?

    init(
        permission: MacPermission, status: PermissionStatus, appURL: URL, openPanelVisible: Bool,
        droppedIntoOpenPanel: Bool = false,
        osVersion: OperatingSystemVersion = ProcessInfo.processInfo.operatingSystemVersion,
        onDragBegan: @escaping () -> Void = {}, onDragEnded: @escaping (_ dropped: Bool) -> Void = { _ in },
        anchor: GhostAnchor? = nil
    ) {
        self.permission = permission
        self.status = status
        self.appURL = appURL
        self.openPanelVisible = openPanelVisible
        self.droppedIntoOpenPanel = droppedIntoOpenPanel
        self.osVersion = osVersion
        self.onDragBegan = onDragBegan
        self.onDragEnded = onDragEnded
        self.anchor = anchor
    }

    /// Whether `permission`'s row gets the section: a drag permission, checked
    /// and not on. Not while the first check runs, so it doesn't flicker.
    static func shows(permission: MacPermission, status: PermissionStatus?) -> Bool {
        guard let status else { return false }
        return GuideConstants.dragPermissions.contains(permission) && status != .granted
    }

    /// The section for the row whose pane opened last, if it gets one and
    /// there is an app to drag: a helper's row needs its app's location.
    static func state(
        requirements: [PermissionRequirement], statuses: [String: RequirementStatus], lastOpened: String?,
        localAppURL: URL = Bundle.main.bundleURL
    ) -> DragSectionState? {
        guard let lastOpened, let row = requirements.first(where: { $0.id == lastOpened }),
            let status = statuses[row.id]?.overall, shows(permission: row.permission, status: status)
        else { return nil }
        let appURL: URL
        switch row.origin {
        case .local: appURL = localAppURL
        case .helper(let url?): appURL = url
        case .helper(nil): return nil
        }
        return DragSectionState(rowID: row.id, permission: row.permission, status: status, appURL: appURL)
    }

    /// "Add <app> to <permission>".
    static func title(app: URL, permission: MacPermission) -> String {
        "Add \(Instructions.appName(app)) to \(permission.title)"
    }

    var instructions: Instructions {
        .for(
            permission: permission, status: status, osVersion: osVersion, openPanelVisible: openPanelVisible,
            droppedIntoOpenPanel: droppedIntoOpenPanel, appName: Instructions.appName(appURL))
    }

    var body: some View {
        let instructions = instructions
        VStack(alignment: .leading, spacing: 12) {
            Text(Self.title(app: appURL, permission: permission))
                .font(.headline)
            HStack(alignment: .center, spacing: 14) {
                DraggableAppIcon(
                    appURL: appURL, destination: instructions.destination, onDragBegan: onDragBegan,
                    onDragEnded: onDragEnded, anchor: anchor)
                Text(instructions.caption)
                    .font(.callout.weight(.semibold))
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            if case .steps(let steps, let alreadyListed) = instructions {
                PickerSteps(steps: steps)
                Text(alreadyListed)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 24)
        .padding(.vertical, 14)
    }
}
