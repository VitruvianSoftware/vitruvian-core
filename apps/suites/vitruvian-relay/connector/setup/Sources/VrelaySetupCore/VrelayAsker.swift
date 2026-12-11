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

    private let bridge: VrelayBridge
    private let openURL: @Sendable (URL) -> Void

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

    /// True when the row should simply be read again, which is every answer
    /// but "this can't be asked": opening System Settings would be wrong while
    /// a dialog is up, another ask is waiting, or the person cancelled. False
    /// for a permission the agent can't ask, and when `vrelay` can't be run,
    /// so the person lands in System Settings instead of on a dead button.
    public func askHelper(_ requirement: PermissionRequirement) async -> Bool {
        guard let key = VrelayRequirements.askKey(for: requirement.permission) else { return false }
        guard let status = await bridge.ask(key: key) else { return false }
        return status != Self.cannotAskStatus
    }
}
