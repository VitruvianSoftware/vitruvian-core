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

/// An app that Automation permission is asked for.
public struct AutomationTarget: Hashable, Sendable {
    public let bundleID: String
    public let name: String

    public init(bundleID: String, name: String) {
        self.bundleID = bundleID
        self.name = name
    }
}

/// Where a permission's status is read from.
public enum StatusOrigin: Sendable {
    /// From this process.
    case local
    /// From a helper app that holds the permission, at `appURL` when known.
    case helper(appURL: URL?)
}

/// One permission an app needs, with the reason to show the person.
public struct PermissionRequirement: Identifiable, Sendable {
    public let id: String
    public let permission: MacPermission
    public let reason: String
    public let isOptional: Bool
    public let automationTargets: [AutomationTarget]
    public let bonjourServiceType: String?
    public let origin: StatusOrigin
    /// For a helper's row: whether the helper can show the permission's dialog
    /// itself (`PermissionAsker.askHelper`). When true, a row that hasn't been
    /// asked yet offers "Allow…" instead of only "Open Settings". Ignored for
    /// this app's own rows.
    public let helperCanAsk: Bool

    /// `id` defaults to the permission's wire name. Pass one when an app lists
    /// the same permission twice for different reasons.
    public init(
        _ permission: MacPermission,
        reason: String,
        isOptional: Bool = false,
        automationTargets: [AutomationTarget] = [],
        bonjourServiceType: String? = nil,
        origin: StatusOrigin = .local,
        helperCanAsk: Bool = false,
        id: String? = nil
    ) {
        self.id = id ?? permission.rawValue
        self.permission = permission
        self.reason = reason
        self.isOptional = isOptional
        self.automationTargets = automationTargets
        self.bonjourServiceType = bonjourServiceType
        self.origin = origin
        self.helperCanAsk = helperCanAsk
    }
}
