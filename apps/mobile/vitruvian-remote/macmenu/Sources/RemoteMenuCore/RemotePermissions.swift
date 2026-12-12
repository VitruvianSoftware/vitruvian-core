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
/// `Vitruvian Remote Agent.app`. When the menu app runs it as a child, macOS
/// asks on the menu app's behalf; the agent's report says which app that is
/// (`responsible_path`), and `dragInAppURL` points the rows at it.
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
                "Lets the Mac helper press keys for presenter mode through System Events. Music, Spotify, QuickTime, VLC, IINA, Safari, Chrome, Arc and Brave each ask once more the first time you use their media controls.",
                targets: [systemEvents]),
            row(
                .localNetwork,
                "Only needed if you turn on Allow local Wi-Fi / LAN connections, or use KDE Connect devices on your network. macOS asks the first time the helper uses it.",
                optional: true),
        ]
    }

    /// The rows' note for an agent from before `/v1/permissions`.
    public static let tooOldNote = "This Mac helper is too old to report its permissions — update it"

    /// The nearest `.app` folder that contains `path`, such as the app around
    /// a binary in its `Contents/MacOS`. Nil when there is none.
    public static func enclosingApp(ofPath path: String) -> URL? {
        var components = URL(fileURLWithPath: path).standardizedFileURL.pathComponents
        while components.count > 1 {
            if components.last?.lowercased().hasSuffix(".app") == true {
                return URL(fileURLWithPath: NSString.path(withComponents: components), isDirectory: true)
            }
            components.removeLast()
        }
        return nil
    }

    /// The app the rows point at: the one macOS holds responsible for the
    /// agent, from its report's `responsible_path` (the agent's own app under
    /// launchd, this menu app when the agent is its child), else the
    /// installer's agent app when it is there. Nil when neither is known.
    public static func dragInAppURL(
        responsiblePath: String?, agentApp: URL = AgentPaths().agentApp,
        fileExists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }
    ) -> URL? {
        if let responsiblePath, let app = enclosingApp(ofPath: responsiblePath) { return app }
        return fileExists(agentApp.path) ? agentApp : nil
    }

    /// Reads the agent's report. A down, refusing or too-old agent makes every
    /// row "can't check", never granted.
    public static func helperSource(client: AgentClient) -> RemoteHelperSource {
        RemoteHelperSource { try await client.permissionReport() }
    }
}

/// The package's `HelperStatusSource`, with one more thing to say: when the
/// agent answers 404 it is running but too old to report, so its rows say
/// that instead of "the helper isn't running".
public struct RemoteHelperSource: PermissionStatusSource {
    private let fetch: @Sendable () async throws -> HelperPermissionReport
    private let timeLimit: Duration

    public init(
        timeLimit: Duration = HelperStatusSource.defaultTimeLimit,
        fetch: @escaping @Sendable () async throws -> HelperPermissionReport
    ) {
        self.fetch = fetch
        self.timeLimit = timeLimit
    }

    public func statuses(for requirements: [PermissionRequirement]) async -> StatusReport {
        let tooOld = Flag()
        let fetch = fetch
        let source = HelperStatusSource(timeLimit: timeLimit) {
            do {
                return try await fetch()
            } catch {
                if AgentClient.permissionFetch(for: error) == .tooOld { tooOld.set() }
                throw error
            }
        }
        var report = await source.statuses(for: requirements)
        if tooOld.isSet {
            for requirement in requirements {
                report.statuses[requirement.id] = RequirementStatus(overall: .unknown, note: RemotePermissions.tooOldNote)
            }
        }
        return report
    }

    public func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        await statuses(for: [requirement]).statuses[requirement.id] ?? RequirementStatus(overall: .unknown)
    }

    public func responsiblePath() async -> String? {
        await statuses(for: []).responsiblePath
    }

    private final class Flag: @unchecked Sendable {
        private let lock = NSLock()
        private var value = false

        func set() {
            lock.lock()
            value = true
            lock.unlock()
        }

        var isSet: Bool {
            lock.lock()
            defer { lock.unlock() }
            return value
        }
    }
}

/// The menu app's permissions state across polls: which app the rows point
/// at, and whether the first-run window may open yet.
@MainActor
public final class RemotePermissionsModel {
    /// The rows' center. Replaced when the app they point at changes, since a
    /// row's app is fixed when it is made.
    public private(set) var center: PermissionCenter
    public private(set) var appURL: URL?
    public private(set) var offeredFirstRun = false

    private let source: any PermissionStatusSource
    private let agentApp: URL
    private let fileExists: (String) -> Bool
    private let defaults: UserDefaults

    public init(
        source: any PermissionStatusSource,
        agentApp: URL = AgentPaths().agentApp,
        fileExists: @escaping (String) -> Bool = { FileManager.default.fileExists(atPath: $0) },
        defaults: UserDefaults = .standard
    ) {
        self.source = source
        self.agentApp = agentApp
        self.fileExists = fileExists
        self.defaults = defaults
        let url = RemotePermissions.dragInAppURL(responsiblePath: nil, agentApp: agentApp, fileExists: fileExists)
        appURL = url
        center = Self.makeCenter(appURL: url, source: source, defaults: defaults)
    }

    /// After a poll's read of `/v1/permissions`. A report points the rows at
    /// the app macOS holds responsible. Returns true once, the first time the
    /// agent answers with a report: the moment for the first-run window. An
    /// agent that is down or too old leaves both as they were, so the window
    /// isn't used up on rows that can't be checked.
    public func update(with fetch: AgentClient.PermissionFetch) -> Bool {
        guard case .report(let report) = fetch else { return false }
        let url = RemotePermissions.dragInAppURL(
            responsiblePath: report.responsiblePath, agentApp: agentApp, fileExists: fileExists)
        if url?.standardizedFileURL.path != appURL?.standardizedFileURL.path {
            appURL = url
            center = Self.makeCenter(appURL: url, source: source, defaults: defaults)
        }
        guard !offeredFirstRun else { return false }
        offeredFirstRun = true
        return true
    }

    private static func makeCenter(
        appURL: URL?, source: any PermissionStatusSource, defaults: UserDefaults
    ) -> PermissionCenter {
        PermissionCenter(
            requirements: RemotePermissions.requirements(agentAppURL: appURL), helper: source, defaults: defaults)
    }
}
