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

/// Reads statuses from a helper process's report.
///
/// Every call fetches a fresh report: `status(for:)` once per requirement and
/// `responsiblePath()` once more. Nothing is cached, so callers that check many
/// requirements make that many fetches.
public struct HelperStatusSource: PermissionStatusSource {
    private let fetch: @Sendable () async throws -> HelperPermissionReport

    /// `fetch` asks the helper for its report and throws if it can't be reached.
    public init(fetch: @escaping @Sendable () async throws -> HelperPermissionReport) {
        self.fetch = fetch
    }

    public func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        guard let report = try? await fetch() else {
            return RequirementStatus(overall: .unknown, targets: [:], note: "The helper isn't running")
        }
        return RequirementStatus(overall: report.status(for: requirement.permission), targets: [:], note: nil)
    }

    public func responsiblePath() async -> String? {
        try? await fetch().responsiblePath
    }
}
