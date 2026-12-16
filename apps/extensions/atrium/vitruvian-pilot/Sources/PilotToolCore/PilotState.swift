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

/// The two macOS permissions Pilot needs. A tool started by Vitruvian Atrium
/// has exactly Atrium's permissions, so these read Atrium's grants.
public struct Readiness: Equatable, Sendable {
    /// Screen Recording: Pilot sees the screen.
    public var screenRecording: Bool
    /// Accessibility: Pilot reads apps and moves the pointer.
    public var accessibility: Bool

    public init(screenRecording: Bool, accessibility: Bool) {
        self.screenRecording = screenRecording
        self.accessibility = accessibility
    }

    public var ready: Bool { screenRecording && accessibility }

    /// The permissions still missing, in the order System Settings lists them.
    public var missing: [String] {
        var names: [String] = []
        if !accessibility { names.append("Accessibility") }
        if !screenRecording { names.append("Screen Recording") }
        return names
    }
}

/// The outcome of one check Pilot runs on this Mac.
public enum CheckResult: Equatable, Sendable {
    case notRun
    case running
    case passed(String)
    case failed(String)

    /// What the island says about it.
    public var summary: String {
        switch self {
        case .notRun: return "Not run yet"
        case .running: return "Running…"
        case .passed(let detail): return "Passed: \(detail)"
        case .failed(let reason): return "Failed: \(reason)"
        }
    }

    public var icon: String {
        switch self {
        case .notRun: return "circle.dashed"
        case .running: return "hourglass"
        case .passed: return "checkmark.circle"
        case .failed: return "xmark.octagon"
        }
    }
}

/// The checks that prove an Atrium extension can do what Pilot needs:
/// capture the screen through Atrium's Screen Recording grant, and draw
/// upstream's companion overlay over every app.
public struct CheckState: Equatable, Sendable {
    public var screen: CheckResult = .notRun
    public var overlay: CheckResult = .notRun

    public init() {}
}

/// What runs the checks. The live one uses upstream's Swift client; tests
/// and conformance runs use a stand-in that never touches the screen.
public protocol PilotChecks: AnyObject {
    func readiness() -> Readiness
    /// Captures one frame. `done` may be called on any thread.
    func checkScreen(_ done: @escaping @Sendable (CheckResult) -> Void)
    /// Draws the overlay for a moment. `done` may be called on any thread.
    func checkOverlay(_ done: @escaping @Sendable (CheckResult) -> Void)
}

/// Pilot's state. One thread (the toolkit's) owns it: results that arrive
/// on other threads are handed back to that thread before they land here.
public final class PilotTool {
    public static let islandPanel = "pilot"

    public private(set) var readiness: Readiness
    public private(set) var checks = CheckState()
    private let runner: PilotChecks

    public init(runner: PilotChecks) {
        self.runner = runner
        self.readiness = runner.readiness()
    }

    /// Reads the permissions again: the person may have changed them.
    public func refresh() {
        readiness = runner.readiness()
    }

    /// Starts the screen check unless one is running. False when it was
    /// already running. `report` gets the result on any thread; pass it to
    /// `finishScreen(_:)` on the toolkit's thread.
    @discardableResult
    public func startScreen(report: @escaping @Sendable (CheckResult) -> Void) -> Bool {
        guard checks.screen != .running else { return false }
        refresh()
        guard readiness.screenRecording else {
            checks.screen = .failed("Vitruvian Atrium does not have Screen Recording")
            return true
        }
        checks.screen = .running
        runner.checkScreen(report)
        return true
    }

    public func finishScreen(_ result: CheckResult) {
        checks.screen = result
    }

    /// Starts the overlay check unless one is running. False when it was
    /// already running.
    @discardableResult
    public func startOverlay(report: @escaping @Sendable (CheckResult) -> Void) -> Bool {
        guard checks.overlay != .running else { return false }
        checks.overlay = .running
        runner.checkOverlay(report)
        return true
    }

    public func finishOverlay(_ result: CheckResult) {
        checks.overlay = result
    }
}
