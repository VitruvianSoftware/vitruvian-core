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

import AppKit
import Foundation

/// Starts System Events in the background when the setup window opens, so
/// vrelay's next AppleScript read gets a real answer.
///
/// macOS can only say whether an app may control another while the other one
/// runs. With System Events not running and vrelay's remembered answer lost
/// to a restart, the AppleScript row read "Can't check" on macOS 27.2.1 though
/// AppleScript through vrelay worked. Started hidden and not brought forward,
/// as vrelay's own AppleScript ask does (`open -g -j -b com.apple.systemevents`),
/// and left running when the setup app quits: other apps may use it.
public struct SystemEventsStarter: Sendable {
    public static let bundleID = "com.apple.systemevents"

    /// Whether a copy of the app with this bundle ID is running.
    let isRunning: @Sendable (String) -> Bool
    /// Starts the app with this bundle ID hidden, without bringing it forward,
    /// and calls back once it has started (or failed to).
    let launchHidden: @Sendable (String, @escaping @Sendable (Bool) -> Void) -> Void

    public init(
        isRunning: @escaping @Sendable (String) -> Bool = { bundleID in
            !NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).isEmpty
        },
        launchHidden: @escaping @Sendable (String, @escaping @Sendable (Bool) -> Void) -> Void = Self.openHidden
    ) {
        self.isRunning = isRunning
        self.launchHidden = launchHidden
    }

    /// Starts System Events unless it is running already. `onStarted` runs
    /// once a launch this call made has finished, with whether it worked, so
    /// the rows can be read again; it doesn't run when nothing was launched.
    /// Returns whether a launch was started.
    @discardableResult
    public func startIfNeeded(onStarted: @escaping @Sendable (Bool) -> Void = { _ in }) -> Bool {
        guard !isRunning(Self.bundleID) else { return false }
        launchHidden(Self.bundleID, onStarted)
        return true
    }

    /// The real launch: hidden, not activated, not added to Recent Items.
    public static let openHidden: @Sendable (String, @escaping @Sendable (Bool) -> Void) -> Void = {
        bundleID, done in
        guard let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) else {
            done(false)
            return
        }
        NSWorkspace.shared.openApplication(at: url, configuration: openConfiguration()) { app, _ in
            done(app != nil)
        }
    }

    /// The settings the real launch uses, for tests.
    static func openConfiguration() -> NSWorkspace.OpenConfiguration {
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.hides = true
        configuration.addsToRecentItems = false
        return configuration
    }
}
