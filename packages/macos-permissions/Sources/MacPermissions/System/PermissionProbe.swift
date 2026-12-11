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

/// The child side of `FreshReads.childProcess`: this app's own executable,
/// started with `argument` and the plain permissions to read, prints their
/// statuses as one line of JSON and exits.
///
/// Inside an app bundle macOS answers the plain reads from a cache the process
/// keeps after the first one, so a permission switched on in System Settings
/// never shows. A new process has no cache, and macOS still holds this app
/// responsible for it, so it reads this app's current answers.
public enum PermissionProbe {
    /// The first argument that starts a probe.
    public static let argument = "--macpermissions-probe"

    /// Set to "1" in a probe child's environment, for code that runs in
    /// `main` before `runIfRequested` and wants to know. A process that has
    /// it never starts a probe child of its own (`FreshReads.thisApp` is
    /// `.inProcess` there), so a missing `runIfRequested` can't make copies
    /// of the app start copies.
    public static let environmentVariable = "MACPERMISSIONS_PROBE"

    /// Whether `environment` is a probe child's.
    static func isProbeChild(environment: [String: String] = ProcessInfo.processInfo.environment) -> Bool {
        environment[environmentVariable] == "1"
    }

    /// The permissions a probe launch asks for: nil unless `argument` is the
    /// first argument after the executable's path; otherwise the later
    /// arguments that name a permission with a plain check, in order. Any
    /// other argument is skipped.
    public static func requestedPermissions(arguments: [String]) -> [MacPermission]? {
        guard arguments.count >= 2, arguments[1] == argument else { return nil }
        return arguments.dropFirst(2).compactMap { MacPermission(rawValue: $0) }.filter(\.hasPlainCheck)
    }

    /// Each permission's wire name mapped to its status's wire name. A
    /// permission without a plain check is left out.
    static func report(for permissions: [MacPermission], checks: any PermissionChecks) -> [String: String] {
        var report: [String: String] = [:]
        for permission in permissions {
            guard let status = LocalStatusSource.plainStatus(permission, checks: checks) else { continue }
            report[permission.rawValue] = status.rawValue
        }
        return report
    }

    /// The line a probe prints: the report as JSON, keys sorted.
    static func outputLine(for permissions: [MacPermission], checks: any PermissionChecks) -> String {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        // A dictionary of strings always encodes.
        let data = (try? encoder.encode(report(for: permissions, checks: checks))) ?? Data("{}".utf8)
        return String(decoding: data, as: UTF8.self)
    }

    /// In a probe launch, prints the report, flushes and exits 0; otherwise
    /// returns at once. Touches no AppKit.
    ///
    /// Call it first thing in `main`, before any UI, and only then pass
    /// `FreshReads.thisApp` to `LocalStatusSource`: without it every refresh
    /// would start a second copy of the app.
    public static func runIfRequested(arguments: [String] = CommandLine.arguments) {
        guard let permissions = requestedPermissions(arguments: arguments) else { return }
        print(outputLine(for: permissions, checks: LivePermissionChecks()))
        fflush(nil)
        exit(0)
    }
}
