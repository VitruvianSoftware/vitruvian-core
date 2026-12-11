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

/// Somewhere a permission's status can be read from.
public protocol PermissionStatusSource: Sendable {
    /// The status of one requirement. Never prompts.
    func status(for requirement: PermissionRequirement) async -> RequirementStatus
    /// The path of the app macOS holds responsible for the permissions, if known.
    func responsiblePath() async -> String?
    /// Several requirements' statuses and the responsible path, read together.
    /// A source that reads everything at once (a helper's report) answers from
    /// one read; the default reads each requirement, then the path.
    func statuses(for requirements: [PermissionRequirement]) async -> StatusReport
    /// Whether `PermissionCenter` should read this source's plain local rows
    /// (`MacPermission.hasPlainCheck`) with one `statuses(for:)` call per
    /// refresh instead of one `status(for:)` each. One call means those rows
    /// show together, so only a source where it is much cheaper says yes.
    /// False by default.
    var readsPlainRowsTogether: Bool { get }
}

/// What `PermissionStatusSource.statuses(for:)` returns.
public struct StatusReport: Equatable, Sendable {
    /// Each requirement's status, keyed by requirement ID.
    public var statuses: [String: RequirementStatus]
    public var responsiblePath: String?

    public init(statuses: [String: RequirementStatus] = [:], responsiblePath: String? = nil) {
        self.statuses = statuses
        self.responsiblePath = responsiblePath
    }
}

extension PermissionStatusSource {
    public var readsPlainRowsTogether: Bool { false }

    public func statuses(for requirements: [PermissionRequirement]) async -> StatusReport {
        var statuses: [String: RequirementStatus] = [:]
        await withTaskGroup(of: (String, RequirementStatus).self) { group in
            for requirement in requirements {
                group.addTask { (requirement.id, await self.status(for: requirement)) }
            }
            for await (id, status) in group { statuses[id] = status }
        }
        return StatusReport(statuses: statuses, responsiblePath: await responsiblePath())
    }
}
