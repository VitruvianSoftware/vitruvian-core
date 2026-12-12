// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import MacPermissions

/// When Courier asks macOS for notification permission at launch. The permissions step has a Notifications row of
/// its own, so asking while the step is on screen, or before it, would put two dialogs for the same thing in front of
/// a person.
///
/// The rule: if the step has not been shown yet (the list holds a permission it has not shown), the ask waits for the
/// step to close, however long that takes. On a fresh install the step opens only once a network is linked, so the
/// ask comes then. If the step has been shown already, the ask is made at launch as it always was; macOS shows a
/// dialog only to someone who never answered, so a returning person sees nothing.
public enum LaunchNotificationAsk: Equatable, Sendable {
    /// Ask at launch.
    case now
    /// Ask when the permissions step's window closes.
    case whenTheStepCloses

    public static func decide(stepPending: Bool) -> Self {
        stepPending ? .whenTheStepCloses : .now
    }

    /// Reads the same record the step does, so the answer matches whether `presentIfNeeded` will show the window.
    public static func decide(requirements: [PermissionRequirement], defaults: UserDefaults) -> Self {
        decide(stepPending: PermissionsOnboarding.shouldShow(requirements, defaults: defaults))
    }
}

/// Makes the launch-time ask once: at `launch()` when the step is not pending, otherwise at the first `stepClosed()`.
@MainActor
public final class LaunchNotificationAsker {
    private var pending: Bool
    private let ask: () -> Void

    public init(decision: LaunchNotificationAsk, ask: @escaping () -> Void) {
        pending = true
        self.ask = ask
        self.decision = decision
    }

    private let decision: LaunchNotificationAsk

    /// Call once at launch.
    public func launch() {
        if decision == .now { fire() }
    }

    /// Call when the permissions step's window closes.
    public func stepClosed() {
        if decision == .whenTheStepCloses { fire() }
    }

    private func fire() {
        guard pending else { return }
        pending = false
        ask()
    }
}
