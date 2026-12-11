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

/// The permissions window's rows: the Mac helper's (the agent's) own
/// permissions, which the menu app reads from the agent's `GET /v1/permissions`.
/// The menu app itself needs none of these.
///
/// The agent holds these in its own name when launchd runs it inside
/// `Vitruvian Remote Agent.app`. When the menu app runs its own copy as a
/// child, macOS asks on the menu app's behalf; the agent's report says which
/// app that is, and `agentAppURL(forAgentBinary:)` points the rows at it.
public enum RemotePermissions {
    public static let systemEvents = AutomationTarget(bundleID: "com.apple.systemevents", name: "System Events")

    /// The rows, each read from the helper and pointing at `agentAppURL`: the
    /// app people drag into the Full Disk Access list and that macOS may
    /// reopen after Screen Recording. IDs carry an `agent.` prefix, so they
    /// never clash with rows the menu app may one day list for itself.
    public static func requirements(agentAppURL: URL?) -> [PermissionRequirement] {
        let helper = StatusOrigin.helper(appURL: agentAppURL)
        func row(
            _ permission: MacPermission, _ reason: String, optional: Bool = false,
            targets: [AutomationTarget] = []
        ) -> PermissionRequirement {
            PermissionRequirement(
                permission, reason: reason, isOptional: optional, automationTargets: targets,
                origin: helper, id: "agent.\(permission.rawValue)")
        }
        return [
            row(.screenRecording, "Lets your phone peek at this Mac's screen and take screenshots."),
            row(.accessibility, "Lets your phone move the pointer, type and press keys on this Mac."),
            row(
                .fullDiskAccess,
                "Lets commands your phone runs open files anywhere on this Mac without macOS asking each time.",
                optional: true),
            row(
                .automation,
                "Lets the Mac helper press keys for presenter mode and control media players through System Events. macOS asks the first time it does.",
                targets: [systemEvents]),
            row(
                .localNetwork,
                "Lets your phone reach the Mac helper on your local network. macOS asks the first time the helper uses it.",
                optional: true),
        ]
    }

    /// The app whose permissions the rows show for an agent binary: the `.app`
    /// around it when it sits in one's `Contents/MacOS` (the agent's own app,
    /// or the menu app whose child it is). Nil for a bare binary.
    public static func agentAppURL(forAgentBinary binary: URL) -> URL? {
        let macOS = binary.deletingLastPathComponent()
        let contents = macOS.deletingLastPathComponent()
        let app = contents.deletingLastPathComponent()
        guard macOS.lastPathComponent == "MacOS", contents.lastPathComponent == "Contents",
              app.pathExtension == "app"
        else { return nil }
        return app
    }

    /// Reads the agent's report. A down, refusing or too-old agent makes every
    /// row "can't check", never granted.
    public static func helperSource(client: AgentClient) -> HelperStatusSource {
        HelperStatusSource { try await client.permissionReport() }
    }
}
