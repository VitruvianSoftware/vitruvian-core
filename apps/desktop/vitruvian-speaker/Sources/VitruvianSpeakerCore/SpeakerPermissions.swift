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
                    + "Only used when \u{201C}Use selected voice on Home speakers\u{201D} is on.",
                isOptional: true,
                bonjourServiceType: BonjourCastDiscovery.serviceType),
        ]
    }
}
