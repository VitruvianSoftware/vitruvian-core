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

/// Whether a permission is on, without ever asking.
public enum PermissionStatus: String, Codable, Sendable {
    case granted
    case denied
    case notDetermined = "not_determined"
    case unknown

    /// Maps the value a TCC preflight call returns: 0 is granted, 1 denied,
    /// 2 not yet asked. Anything else is unknown.
    public init(preflightValue: Int32) {
        switch preflightValue {
        case 0: self = .granted
        case 1: self = .denied
        case 2: self = .notDetermined
        default: self = .unknown
        }
    }
}

/// The result of checking one requirement.
public struct RequirementStatus: Equatable, Sendable {
    /// The status the checklist shows.
    public var overall: PermissionStatus
    /// Per-app status, keyed by bundle ID. Filled for Automation only.
    public var targets: [String: PermissionStatus]
    /// A short note to show beside the row, such as why the status is unknown.
    public var note: String?

    public init(overall: PermissionStatus, targets: [String: PermissionStatus] = [:], note: String? = nil) {
        self.overall = overall
        self.targets = targets
        self.note = note
    }
}
