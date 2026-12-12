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

import MacPermissions

/// The permissions Vitruvian Code shows up front and in Settings → Permissions.
///
/// Code starts AI agents as its own child processes (`AgentProcess`), so macOS
/// holds Code responsible for anything an agent touches and asks on Code's
/// behalf. These rows are what agents most often need; granting them ahead of
/// time means a task doesn't stop at a dialog, or fail because nobody was
/// there to answer one.
public enum CodePermissions {
    /// The rows, in the order the step shows them. Reading their status never
    /// asks: only a click on a row's button does.
    public static func requirements() -> [PermissionRequirement] {
        [
            PermissionRequirement(
                .fullDiskAccess,
                reason: "Lets agents open files anywhere on your Mac without macOS asking each time.",
                isOptional: true),
            PermissionRequirement(
                .desktopFolder,
                reason: "Lets agents read and write files you keep in your Desktop folder."),
            PermissionRequirement(
                .documentsFolder,
                reason: "Lets agents read and write files you keep in your Documents folder."),
            PermissionRequirement(
                .downloadsFolder,
                reason: "Lets agents read and write files you keep in your Downloads folder."),
            PermissionRequirement(
                .automation,
                reason: "Lets agents control other apps with AppleScript when a task asks for it.",
                automationTargets: [
                    AutomationTarget(bundleID: "com.apple.systemevents", name: "System Events"),
                    AutomationTarget(bundleID: "com.apple.finder", name: "Finder"),
                ]),
            PermissionRequirement(
                .notifications,
                reason: "Tells you when an agent finishes or needs you."),
            PermissionRequirement(
                .screenRecording,
                reason: "Lets agents take screenshots when a task asks for it.",
                isOptional: true),
            // Code offers no Bonjour service, so this row reads "can't check
            // from here": the package only browses to check when it knows a
            // service type, and a browse is what makes macOS ask.
            PermissionRequirement(
                .localNetwork,
                reason: "Lets agents reach dev servers and devices on your network.",
                isOptional: true),
        ]
    }
}
