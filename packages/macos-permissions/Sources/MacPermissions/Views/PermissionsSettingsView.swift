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

import SwiftUI

/// The rows for an app's Settings window, with a diagnostics footer: which app
/// macOS asks on behalf of (for a helper's rows, the helper), and when the
/// statuses were last checked.
public struct PermissionsSettingsView: View {
    @ObservedObject private var center: PermissionCenter

    public init(center: PermissionCenter) {
        self.center = center
    }

    public var body: some View {
        Form {
            Section {
                PermissionsList(center: center)
            } footer: {
                let lines = Self.diagnostics(
                    responsiblePath: center.responsiblePath, helperResponsiblePath: center.helperResponsiblePath,
                    helperRowTitles: helperRowTitles, hasLocalRows: hasLocalRows,
                    lastRefreshed: center.lastRefreshed, now: Date())
                if !lines.isEmpty {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(lines, id: \.self) { Text($0) }
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
        }
        .formStyle(.grouped)
    }

    private var hasLocalRows: Bool {
        center.requirements.contains { if case .local = $0.origin { true } else { false } }
    }

    /// The helper's rows by name, each permission once, in the app's order.
    private var helperRowTitles: [String] {
        var titles: [String] = []
        for requirement in center.requirements {
            guard case .helper = requirement.origin, !titles.contains(requirement.permission.title) else { continue }
            titles.append(requirement.permission.title)
        }
        return titles
    }

    /// The footer's lines, each only when known. The app's own line only when
    /// it has rows of its own; the helper's line names the helper's rows when
    /// both kinds are listed.
    static func diagnostics(
        responsiblePath: String?, helperResponsiblePath: String?, helperRowTitles: [String], hasLocalRows: Bool,
        lastRefreshed: Date?, now: Date
    ) -> [String] {
        var lines: [String] = []
        if hasLocalRows, let responsiblePath {
            lines.append("macOS asks on behalf of: \(appName(forResponsiblePath: responsiblePath))")
        }
        if !helperRowTitles.isEmpty, let helperResponsiblePath {
            let helper = appName(forResponsiblePath: helperResponsiblePath)
            lines.append(
                hasLocalRows
                    ? "For \(joinedNames(helperRowTitles)), macOS asks on behalf of: \(helper)"
                    : "macOS asks on behalf of: \(helper)")
        }
        if let lastRefreshed {
            let formatter = RelativeDateTimeFormatter()
            formatter.dateTimeStyle = .named
            formatter.unitsStyle = .full
            lines.append("Checked \(formatter.localizedString(for: lastRefreshed, relativeTo: now))")
        }
        return lines
    }

    /// The footer for an app whose rows are all its own.
    static func diagnostics(responsiblePath: String?, lastRefreshed: Date?, now: Date) -> [String] {
        diagnostics(
            responsiblePath: responsiblePath, helperResponsiblePath: nil, helperRowTitles: [], hasLocalRows: true,
            lastRefreshed: lastRefreshed, now: now)
    }

    /// The name of the innermost app bundle in the path, or the file's name
    /// when it isn't inside one (a bare command-line helper).
    static func appName(forResponsiblePath path: String) -> String {
        let components = URL(fileURLWithPath: path).pathComponents
        if let bundle = components.last(where: { $0.hasSuffix(".app") }) {
            return String(bundle.dropLast(".app".count))
        }
        return components.last ?? path
    }
}
