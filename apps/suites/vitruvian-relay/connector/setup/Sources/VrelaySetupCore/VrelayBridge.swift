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
import MacPermissions
import os

/// Why a report couldn't be read.
public enum VrelayBridgeError: Error, Equatable, Sendable {
    /// `vrelay` ended with a non-zero code: 1 is "the agent isn't running".
    case failed(status: Int32)
    /// `vrelay` answered with something that isn't a report.
    case badReport
}

/// How the setup app talks to the `vrelay` it ships inside: it reads the
/// agent's permissions and asks the agent to raise a permission dialog.
///
/// The setup app lives at `Vitruvian Desktop Relay.app/Contents/Helpers/<setup>.app`,
/// so `vrelay` is `../../MacOS/vrelay` from it and the outer app is one more
/// level up. Running the one next to it keeps the two the same version.
public struct VrelayBridge: Sendable {
    /// `permissions --report` returns at once. The package gives up on a fetch
    /// after 2 s (`HelperStatusSource.defaultTimeLimit`) and cancels it, which
    /// stops the process; this is the same limit for a caller that isn't the package.
    public static let reportTimeLimit: TimeInterval = 2
    /// `permissions --ask` waits up to 600 s for an answer to a dialog left
    /// open; it gets 30 s on top before it is stopped from here.
    public static let askTimeLimit: TimeInterval = 630

    public let vrelayURL: URL
    public let appURL: URL
    private let runner: any CommandRunning

    /// `setupAppURL` is this app's bundle (`Bundle.main.bundleURL`).
    public init(setupAppURL: URL = Bundle.main.bundleURL, runner: any CommandRunning = ProcessRunner()) {
        let contents = setupAppURL.deletingLastPathComponent().deletingLastPathComponent()
        self.vrelayURL = contents.appending(path: "MacOS/vrelay", directoryHint: .notDirectory)
        self.appURL = contents.deletingLastPathComponent()
        self.runner = runner
    }

    /// A line for the log when `vrelay` isn't where it should be, because the
    /// setup app was run outside the relay's app bundle (from a build folder,
    /// say); nil when it is there. Every row then reads "The helper isn't
    /// running", which says nothing about why.
    public func missingVrelayNote(
        isExecutable: (String) -> Bool = { FileManager.default.isExecutableFile(atPath: $0) }
    ) -> String? {
        guard !isExecutable(vrelayURL.path) else { return nil }
        return "vrelay not found at \(vrelayURL.path): the setup app must run from inside "
            + "Vitruvian Desktop Relay.app/Contents/Helpers/, or no row can be read or asked."
    }

    /// Logs `missingVrelayNote`, if there is one. A developer aid: the window
    /// looks the same either way.
    public func logIfVrelayIsMissing() {
        guard let note = missingVrelayNote() else { return }
        Logger(subsystem: "dev.vitruvian.vrelay.setup", category: "bridge").error("\(note, privacy: .public)")
    }

    /// The agent's permissions, from `vrelay permissions --report`. Throws when
    /// the agent isn't running, `vrelay` can't be run, or its answer isn't a report.
    public func report() async throws -> HelperPermissionReport {
        let output = try await runner.run(
            vrelayURL, arguments: ["permissions", "--report"], timeLimit: Self.reportTimeLimit)
        guard output.status == 0 else { throw VrelayBridgeError.failed(status: output.status) }
        do {
            return try JSONDecoder().decode(HelperPermissionReport.self, from: output.standardOutput)
        } catch {
            throw VrelayBridgeError.badReport
        }
    }

    /// Runs `vrelay permissions --ask <key>` and returns its exit code, or nil
    /// when `vrelay` couldn't be run at all. Returns within `askTimeLimit` plus
    /// the kill grace.
    public func ask(key: String) async -> Int32? {
        do {
            return try await runner.run(
                vrelayURL, arguments: ["permissions", "--ask", key], timeLimit: Self.askTimeLimit
            ).status
        } catch {
            return nil
        }
    }
}
