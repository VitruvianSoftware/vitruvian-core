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

import AppKit
import Foundation
import MacPermissions

/// Reaches the agent for the rows that can only be asked from there, and opens
/// System Settings for the rest.
///
/// The setup app never makes macOS ask for anything itself, so `ask` does
/// nothing: every row is the agent's.
public struct VrelayAsker: PermissionAsker {
    /// `vrelay permissions --ask` exits 64 for a key it can't ask.
    public static let cannotAskStatus: Int32 = 64
    /// How long `stopAsking` waits for a stopped ask to end. `vrelay` checks
    /// for SIGTERM about once a second, then takes its request back, so this
    /// leaves it room to do both.
    public static let stopWait: TimeInterval = 2

    private let bridge: VrelayBridge
    private let openURL: @Sendable (URL) -> Void
    private let inFlight = InFlightAsks()

    public init(
        bridge: VrelayBridge,
        openURL: @escaping @Sendable (URL) -> Void = { NSWorkspace.shared.open($0) }
    ) {
        self.bridge = bridge
        self.openURL = openURL
    }

    public func ask(_ requirement: PermissionRequirement) async {}

    public func openSettings(_ permission: MacPermission) {
        openURL(permission.settingsURL)
    }

    /// True when the row should simply be read again: every answer but "this
    /// can't be asked" (64). Opening System Settings would be wrong while a
    /// dialog is up, another ask is waiting, or the person cancelled, and for
    /// folders and AppleScript it can't grant anything anyway. That includes
    /// `vrelay` not starting: the row's status read fails the same way and the
    /// package shows "The helper isn't running" on it.
    ///
    /// A permission with no ask key is not one the agent asks, so the package
    /// never gets here for it (its row isn't `helperCanAsk`); it reads as handled.
    public func askHelper(_ requirement: PermissionRequirement) async -> Bool {
        guard let key = VrelayRequirements.askKey(for: requirement.permission) else { return true }
        let status = await inFlight.run { [bridge] in await bridge.ask(key: key) }
        guard let status else { return true }
        return status != Self.cannotAskStatus
    }

    /// Stops any ask in flight, so `vrelay` takes its request back (it does on
    /// SIGTERM), and waits up to `seconds` for it to be gone. Call it when the
    /// window closes and when the app quits: without it the request stays for
    /// up to 10 minutes, and the next open meets "another request is waiting"
    /// or a dialog with no window. Returns whether nothing is left running.
    @discardableResult
    public func stopAsking(waitingUpTo seconds: TimeInterval = VrelayAsker.stopWait) -> Bool {
        inFlight.cancelAll(waitingUpTo: seconds)
    }
}

/// The asks running now, so they can be cancelled from outside.
final class InFlightAsks: @unchecked Sendable {
    private let condition = NSCondition()
    private var tasks: [UUID: Task<Int32?, Never>] = [:]

    /// Runs `work` as a task of its own that `cancelAll` can reach, and
    /// cancels it too if the caller is cancelled.
    func run(_ work: @escaping @Sendable () async -> Int32?) async -> Int32? {
        let task = start(work)
        return await withTaskCancellationHandler { await task.value } onCancel: { task.cancel() }
    }

    /// Registers the task before it can finish: it takes the lock to deregister,
    /// and the lock is held until it is registered.
    private func start(_ work: @escaping @Sendable () async -> Int32?) -> Task<Int32?, Never> {
        condition.lock()
        defer { condition.unlock() }
        let id = UUID()
        let task = Task { [self] in
            let status = await work()
            finish(id)
            return status
        }
        tasks[id] = task
        return task
    }

    private func finish(_ id: UUID) {
        condition.lock()
        tasks[id] = nil
        condition.broadcast()
        condition.unlock()
    }

    /// Cancels every task and waits up to `seconds` until all have ended.
    func cancelAll(waitingUpTo seconds: TimeInterval) -> Bool {
        condition.lock()
        defer { condition.unlock() }
        tasks.values.forEach { $0.cancel() }
        let deadline = Date(timeIntervalSinceNow: seconds)
        while !tasks.isEmpty, condition.wait(until: deadline) {}
        return tasks.isEmpty
    }
}
