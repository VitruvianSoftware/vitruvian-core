// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import XCTest

/// Ends the suite, naming the test, when one test runs past `perTest` or the whole suite past `suite`.
///
/// CI's Mac job stops at 60 minutes, before Bazel's own 3,600 s timeout for this suite (BUILD). When it stops the
/// job, Bazel never writes test.log, so a hung or crawling test leaves no trace of which one it was. This prints
/// the running test and the slowest ones so far, then exits, so the run fails with a test.log that says.
///
/// The tests run in name order: "AHang…" sorts before every other class here ("A" then capital "H" before "Ar…"),
/// so its `setUp` installs the guard before any other test starts. An instance `setUp`, not the class one: Bazel's
/// runner (rules_swift's test collector) runs each test case on its own and never calls the class `setUp`.
final class AHangGuardTests: XCTestCase {
    override func setUp() {
        super.setUp()
        HangGuard.install()
    }

    func testTheGuardWatchesTheSuite() {
        XCTAssertTrue(HangGuard.shared.isWatching, "the guard was installed before the first test")
    }
}

final class HangGuard: NSObject, XCTestObservation, @unchecked Sendable {
    static let shared = HangGuard()
    /// Far past the slowest test (about 25 s here, a few times that on CI's slower Macs).
    static let perTest: TimeInterval = 300
    /// Past what the whole suite takes on CI (about 10 minutes on main), and inside what the 60-minute job leaves after its
    /// build (about 17 minutes).
    static let suite: TimeInterval = 30 * 60

    private let lock = NSLock()
    private var current: (name: String, started: TimeInterval)?
    private var finished: [(name: String, seconds: TimeInterval)] = []
    private var suiteStarted: TimeInterval = 0
    private var timer: DispatchSourceTimer?
    private static let installed: Void = {
        XCTestObservationCenter.shared.addTestObserver(HangGuard.shared)
        HangGuard.shared.start()
    }()

    static func install() { _ = installed }
    var isWatching: Bool { lock.withLock { timer != nil } }

    private func start() {
        lock.withLock { suiteStarted = ProcessInfo.processInfo.systemUptime }
        let timer = DispatchSource.makeTimerSource(queue: .global(qos: .utility))
        timer.schedule(deadline: .now() + 5, repeating: 5)
        timer.setEventHandler { [weak self] in self?.check() }
        timer.resume()
        lock.withLock { self.timer = timer }
    }

    func testCaseWillStart(_ testCase: XCTestCase) {
        lock.withLock { current = (testCase.name, ProcessInfo.processInfo.systemUptime) }
    }

    func testCaseDidFinish(_ testCase: XCTestCase) {
        lock.withLock {
            if let current { finished.append((current.name, ProcessInfo.processInfo.systemUptime - current.started)) }
            current = nil
        }
    }

    private func check() {
        let now = ProcessInfo.processInfo.systemUptime
        let report: String? = lock.withLock {
            let running = current.map { "\($0.name), running \(Int(now - $0.started)) s" } ?? "no test running"
            if let current, now - current.started > Self.perTest {
                return "a test ran past \(Int(Self.perTest)) s: \(running)"
            }
            if now - suiteStarted > Self.suite {
                return "the suite ran past \(Int(Self.suite)) s; now \(running)"
            }
            return nil
        }
        guard let report else { return }
        let slowest = lock.withLock { finished.sorted { $0.seconds > $1.seconds }.prefix(20) }
        var lines = ["HANG GUARD: \(report)", "Slowest finished tests:"]
        lines += slowest.map { String(format: "  %7.1f s  %@", $0.seconds, $0.name) }
        FileHandle.standardError.write(Data((lines.joined(separator: "\n") + "\n").utf8))
        // exit, not _exit: it flushes XCTest's buffered output to test.log first.
        exit(EXIT_FAILURE)
    }
}
