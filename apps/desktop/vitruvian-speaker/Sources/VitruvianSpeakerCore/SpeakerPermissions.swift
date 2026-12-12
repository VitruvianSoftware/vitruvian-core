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

/// The macOS permissions Vitruvian Speaker may need, for the shared
/// permissions step (`MacPermissions`). Both are optional: each backs one
/// setting, so the step never blocks first run and the rows stay listed in
/// Settings > Permissions for when the setting is turned on.
public enum SpeakerPermissions {
    public static func requirements() -> [PermissionRequirement] {
        [
            PermissionRequirement(
                .automation,
                reason: "Pauses what's playing while your speaker talks, then resumes it. "
                    + "Only used when \u{201C}Pause media while announcing\u{201D} is on.",
                isOptional: true,
                // The same players `MediaPause` can pause, in its order.
                automationTargets: MediaPlayer.allCases.map {
                    AutomationTarget(bundleID: $0.bundleID, name: $0.rawValue)
                }),
            PermissionRequirement(
                .localNetwork,
                reason: "Finds your Google Home and Nest speakers on this network. "
                    + "Only used when \u{201C}Use selected voice on Home speakers (Cast)\u{201D} is on.",
                isOptional: true,
                bonjourServiceType: BonjourCastDiscovery.serviceType),
        ]
    }
}

/// Records what this app learns about its permissions while it works, for the
/// permissions step (`MacPermissions`).
public enum SpeakerPermissionRecorder {
    /// True only in the menu bar app's own process. The command line and the
    /// Stop hook run the very same binary, and a hook can browse for Cast
    /// speakers long before the app ever has, so they must not mark Local
    /// Network as asked: the Permissions tab would then check it live and
    /// could show a system dialog the person never asked for.
    private static let isMenuBarApp = Locked<Bool>(false)

    /// Called once by the menu bar app when it launches, after the command
    /// line paths have exited.
    public static func thisProcessIsTheMenuBarApp() {
        isMenuBarApp.value = true
    }

    /// Cast discovery is starting, which is what asks macOS for Local
    /// Network access. Marks it as asked, but only for the menu bar app.
    static func castDiscoveryStarted(
        in defaults: UserDefaults = .standard, isMenuBarApp: Bool = SpeakerPermissionRecorder.isMenuBarApp.value
    ) {
        guard isMenuBarApp else { return }
        LocalStatusSource.markLocalNetworkAsked(in: defaults)
    }

    /// A pause that failed with "not authorised" (-1743) means the person
    /// switched Automation off for that player: remember it, so the row
    /// stops saying "allowed". Only the menu bar app records it: the command
    /// line and the Stop hook run the same code, but their Automation
    /// permission belongs to the app that launched them, not to Speaker.
    static func mediaPauseFailed(
        _ why: String, player: MediaPlayer, in defaults: UserDefaults = .standard,
        isMenuBarApp: Bool = SpeakerPermissionRecorder.isMenuBarApp.value
    ) {
        guard isMenuBarApp else { return }
        guard why.contains("-1743") || why.localizedCaseInsensitiveContains("not authorized") else { return }
        LocalStatusSource.recordAutomationAnswer(.denied, for: player.bundleID, in: defaults)
    }
}
