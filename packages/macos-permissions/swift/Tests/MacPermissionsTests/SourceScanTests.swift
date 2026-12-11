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
import XCTest

/// The code that reads status must not call anything that makes macOS ask.
/// This scans that code itself, so a later edit can't slip an ask in.
final class SourceScanTests: XCTestCase {
    /// The files every status read goes through.
    private static let statusFiles = [
        "Sources/MacPermissions/System/PermissionChecks.swift",
        "Sources/MacPermissions/Sources/LocalStatusSource.swift",
    ]

    /// Calls that can only ask, and the asker types. The Apple Events call is
    /// listed whole: the checks reach it through `AppleEventsPermission` with
    /// `askUserIfNeeded: false`. "PermissionAsker" also matches `LivePermissionAsker`.
    private static let askingAPIs = [
        "requestAccess",
        "requestAuthorization",
        "requestFullAccess",
        "CGRequestScreenCaptureAccess",
        "AXIsProcessTrustedWithOptions",
        "IOHIDRequestAccess",
        "CBCentralManager(",
        "contentsOfDirectory",
        "askUserIfNeeded: true",
        "AEDeterminePermissionToAutomateTarget",
        // Holding an asker is a way to ask, too.
        "PermissionAsker",
    ]

    func testStatusCodeCallsNoAskingAPI() throws {
        for path in Self.statusFiles {
            for hit in Self.askingCalls(in: try Self.source(path)) {
                XCTFail("\(path):\(hit.line) calls \(hit.api), which can make macOS ask")
            }
        }
    }

    /// The scan finds asks where they belong, so a clean result above means
    /// the code was read and checked, not skipped.
    func testScanFindsTheAskersCalls() throws {
        let found = Set(Self.askingCalls(in: try Self.source("Sources/MacPermissions/System/PermissionAsker.swift"))
            .map(\.api))
        for api in ["requestAccess", "askUserIfNeeded: true", "contentsOfDirectory", "CBCentralManager(", "PermissionAsker"] {
            XCTAssertTrue(found.contains(api), "the scan missed \(api) in PermissionAsker.swift")
        }
    }

    /// Asks that wait on the person hold their thread while the dialog is up,
    /// so they run on the asker's own queue, not Swift's small shared pool.
    func testInputMonitoringAskRunsOnTheWaitingQueue() throws {
        let code = try Self.source("Sources/MacPermissions/System/PermissionAsker.swift")
        let calls = code.split(separator: "\n").filter {
            !$0.trimmingCharacters(in: .whitespaces).hasPrefix("//") && $0.contains("IOHIDRequestAccess(")
        }
        XCTAssertFalse(calls.isEmpty, "the scan found no Input Monitoring ask")
        for call in calls {
            XCTAssertTrue(call.contains("waitingOnPerson"), "runs on the shared pool: \(call)")
        }
    }

    /// Asking calls in code lines, skipping comment lines.
    private static func askingCalls(in code: String) -> [(line: Int, api: String)] {
        var hits: [(line: Int, api: String)] = []
        for (index, line) in code.split(separator: "\n", omittingEmptySubsequences: false).enumerated() {
            guard !line.trimmingCharacters(in: .whitespaces).hasPrefix("//") else { continue }
            for api in askingAPIs where line.contains(api) {
                hits.append((index + 1, api))
            }
        }
        return hits
    }

    private struct SourceNotFound: LocalizedError {
        let path: String
        let tried: [String]
        var errorDescription: String? { "couldn't read \(path); tried \(tried)" }
    }

    /// A package file's text: from Bazel's runfiles (the test's `data`), else
    /// beside this file, as under SwiftPM. Throws, failing the test, if neither.
    private static func source(_ path: String, file: String = #filePath) throws -> String {
        var candidates: [String] = []
        let environment = ProcessInfo.processInfo.environment
        if let runfiles = environment["TEST_SRCDIR"] {
            for workspace in [environment["TEST_WORKSPACE"], "_main"].compactMap({ $0 }) {
                candidates.append("\(runfiles)/\(workspace)/packages/macos-permissions/swift/\(path)")
            }
        }
        var package = URL(fileURLWithPath: file)
        for _ in 0..<3 { package.deleteLastPathComponent() }
        candidates.append(package.appendingPathComponent(path).path)
        for candidate in candidates {
            if let text = try? String(contentsOfFile: candidate, encoding: .utf8) { return text }
        }
        throw SourceNotFound(path: path, tried: candidates)
    }
}
