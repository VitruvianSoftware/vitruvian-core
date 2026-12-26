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

/// The rows of the setup window: the permissions the Vitruvian Desktop Relay
/// agent holds. The setup app itself needs none of them and never asks macOS
/// for anything, so every row is read from the agent (`origin: .helper`) and
/// points at the agent's own app, which is what the draggable icon drags.
public enum VrelayRequirements {
    /// What `ids` are made of: `vrelay.<key>`.
    public static let idPrefix = "vrelay."

    public static let systemEvents = AutomationTarget(bundleID: "com.apple.systemevents", name: "System Events")

    /// The name `vrelay permissions --ask` knows `permission` by, for the
    /// permissions the agent can raise a dialog for: the name its report uses
    /// for it too. Nil for the rest: those open their System Settings pane
    /// instead. `ask-keys.list` lists them, and vrelay's own tests check that it
    /// takes each one.
    public static func askKey(for permission: MacPermission) -> String? {
        switch permission {
        case .desktopFolder, .documentsFolder, .downloadsFolder, .automation: permission.rawValue
        default: nil
        }
    }

    /// The seven rows, in the order they are shown. `appURL` is the outer
    /// `Vitruvian Desktop Relay.app`.
    public static func all(appURL: URL) -> [PermissionRequirement] {
        let origin = StatusOrigin.helper(appURL: appURL)
        func row(
            _ permission: MacPermission, key: String, _ reason: String, optional: Bool = false,
            canAsk: Bool = false, targets: [AutomationTarget] = []
        ) -> PermissionRequirement {
            PermissionRequirement(
                permission, reason: reason, isOptional: optional, automationTargets: targets,
                origin: origin, helperCanAsk: canAsk, id: idPrefix + key)
        }
        return [
            row(.desktopFolder, key: "desktop", "So AI apps can read and save files on your Desktop.", canAsk: true),
            row(.documentsFolder, key: "documents", "So AI apps can read and save files in Documents.", canAsk: true),
            row(.downloadsFolder, key: "downloads", "So AI apps can read and save files in Downloads.", canAsk: true),
            row(
                .automation, key: "applescript", "Lets AI apps control other apps with AppleScript.", optional: true,
                canAsk: true, targets: [systemEvents]),
            // These three open their System Settings pane; the window docks
            // beside it with the drag guide. macOS can't be asked from here.
            row(
                .accessibility, key: "accessibility",
                "Lets AI apps press keys and click for you. This also lets them read what apps show.", optional: true),
            row(.screenRecording, key: "screen_recording", "Lets AI apps see your screen.", optional: true),
            row(
                .fullDiskAccess, key: "full_disk_access",
                "Reaches everything, including Mail, Messages and other apps' data. Most people should leave this off.",
                optional: true),
        ]
    }
}
