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
@testable import MacPermissions
import XCTest

/// The sidecar's animated moves on the real `PermissionsPanel`, not a fake.
/// The live check on macOS 27.2.1 crashed about a second after "Open
/// Settings for Full Disk Access": the dock-in animation called the panel's
/// own `setFrame(_:display:)` with the animator proxy as `self`, and reading
/// the panel's height limit there read past the proxy (EXC_BAD_ACCESS in
/// `swift_retain`). `SidecarTests` only ever moved a `FakePanel`, so nothing
/// ran that path before.
@MainActor
final class PanelAnimationTests: XCTestCase {
    private let settingsPID: pid_t = 100
    /// Small enough to sit inside any Mac's main screen, so the window server
    /// leaves the panel where it is put.
    private let screen = ScreenGeometry(
        frame: CGRect(x: 0, y: 0, width: 1280, height: 800), visibleFrame: CGRect(x: 0, y: 0, width: 1280, height: 775))
    private let start = CGRect(x: 40, y: 40, width: 400, height: 300)

    /// System Settings at Quartz (100, 100, 600 × 400): Cocoa (100, 300).
    private func settings(x: CGFloat = 100) -> WindowInfo {
        WindowInfo(number: 7, pid: settingsPID, bounds: CGRect(x: x, y: 100, width: 600, height: 400))
    }

    /// Where the sidecar docks a `start`-sized panel beside `settings(x:)`.
    private func docked(beside x: CGFloat = 100) -> CGRect {
        DockGeometry.frame(
            panel: start.size, target: CGRect(x: x, y: 300, width: 600, height: 400), visible: screen.visibleFrame,
            preferRight: true)
    }

    /// A real panel on screen but invisible, so it never covers anything or
    /// takes focus from the person at the Mac. The test closes it.
    private func shownPanel() -> PermissionsPanel {
        let panel = PermissionsPanel(width: start.width)
        panel.alphaValue = 0
        panel.setFrame(start, display: false)
        panel.orderFront(nil)
        return panel
    }

    private func sidecar(for panel: PermissionsPanel, clock: FakeClock) -> Sidecar {
        let pid = settingsPID
        let screen = screen
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [pid] }
        environment.ownPID = 1
        environment.screens = { [screen] }
        environment.isMouseDown = { false }
        environment.now = { clock.now }
        environment.openPanelSupported = false
        environment.schedulesPolls = false
        return Sidecar(panel: panel, environment: environment)
    }

    /// Runs the main run loop until the panel is at `frame`, so the animation plays out.
    private func waitForFrame(of panel: NSWindow, _ frame: CGRect) async throws {
        try await waitUntil({ panel.frame == frame }, deadline: .seconds(3))
        XCTAssertEqual(panel.frame, frame)
    }

    /// The crash's own path: a row opens System Settings, it settles, and the
    /// sidecar docks the real panel beside it with the 0.35 s dock-in, then
    /// follows it with the 0.25 s follow when it moves.
    func testTheSidecarDocksAndFollowsWithTheRealPanel() async throws {
        let panel = shownPanel()
        defer { panel.close() }
        let clock = FakeClock()
        let sidecar = sidecar(for: panel, clock: clock)
        sidecar.join(target: .settings)
        sidecar.apply(snapshot: [settings()])
        clock.now = 0.1
        sidecar.apply(snapshot: [settings()])
        XCTAssertTrue(sidecar.isFollowing)
        XCTAssertNotEqual(panel.frame, docked(), "animates there rather than jumping")
        try await waitForFrame(of: panel, docked())

        clock.now = 1
        sidecar.apply(snapshot: [settings(x: 200)])
        try await waitForFrame(of: panel, docked(beside: 200))
        XCTAssertTrue(sidecar.isFollowing, "our own moves aren't taken for the person's")

        // Past the 2 s grace, the panel is still where we put it: still following.
        clock.now = 4
        sidecar.apply(snapshot: [settings(x: 200)])
        XCTAssertTrue(sidecar.isFollowing)
        sidecar.stop()
    }

    /// Every animated kind of move gets the panel to its frame, taking its
    /// own duration (0.35 s in and home, 0.25 s following), and a move that
    /// starts while another is still running ends at the newer frame.
    func testEveryAnimatedMoveEndsAtItsFrame() async throws {
        let panel = shownPanel()
        defer { panel.close() }
        for (move, frame) in [
            (DockMove.dockIn, docked()), (.follow, docked(beside: 200)), (.home, start),
        ] {
            let started = ContinuousClock.now
            panel.sidecarMove(to: frame, by: move)
            try await waitForFrame(of: panel, frame)
            // A lower bound only: a busy machine may take longer, never shorter.
            let took = ContinuousClock.now - started
            XCTAssertGreaterThanOrEqual(took, .seconds(move.duration * 0.8), "\(move) took \(took)")
        }
        panel.sidecarMove(to: docked(), by: .dockIn)
        panel.sidecarMove(to: docked(beside: 150), by: .follow)
        try await waitForFrame(of: panel, docked(beside: 150))
        panel.sidecarMove(to: start, by: .jump)
        XCTAssertEqual(panel.frame, start, "a jump is there at once")
    }

    /// An animated move to a frame taller than the screen allows still ends
    /// within the limit, keeping its top edge.
    func testAnAnimatedMoveKeepsTheHeightLimit() async throws {
        let panel = shownPanel()
        defer { panel.close() }
        panel.maximumHeight = { _ in 250 }
        let tall = CGRect(x: 60, y: 60, width: 400, height: 300)
        panel.sidecarMove(to: tall, by: .dockIn)
        try await waitForFrame(of: panel, CGRect(x: 60, y: 110, width: 400, height: 250))
    }
}
