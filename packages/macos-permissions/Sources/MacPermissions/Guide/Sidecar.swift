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
import CoreGraphics
import Foundation

/// The window the panel docks beside.
enum SidecarTarget: Sendable, Equatable {
    /// System Settings' main window.
    case settings
    /// The Open panel System Settings' "+" button shows (macOS 27.3 and later).
    case openPanel
}

/// How the panel gets to a new frame.
enum DockMove: Sendable, Equatable {
    /// Moving in beside a window just joined: 0.35 s, ease in and out.
    case dockIn
    /// Keeping up with a window that moved: 0.25 s, ease out.
    case follow
    /// No animation: while the mouse button is down, and when coming back from hidden.
    case jump

    var duration: TimeInterval {
        switch self {
        case .dockIn: 0.35
        case .follow: 0.25
        case .jump: 0
        }
    }
}

/// What the sidecar asks of the panel.
enum SidecarAction: Sendable, Equatable {
    case move(CGRect, DockMove)
    /// Take it off screen (System Settings is covered, or gone).
    case hide
    /// Put it back on screen without taking focus.
    case show
}

/// Waits for a window to finish opening: the same window with the same frame
/// on two polls in a row. Gives up after `timeout`.
struct SettleDetector: Sendable, Equatable {
    static let pollInterval: TimeInterval = 0.1
    static let timeout: TimeInterval = 6

    enum Result: Sendable, Equatable {
        case waiting
        case settled(WindowInfo)
        case gaveUp
    }

    let startedAt: TimeInterval
    private var last: WindowInfo?

    init(startedAt: TimeInterval) {
        self.startedAt = startedAt
    }

    /// One poll: the target as found now (nil if it isn't there).
    mutating func observe(_ window: WindowInfo?, at now: TimeInterval) -> Result {
        if let window, let last, last.number == window.number, last.bounds == window.bounds {
            return .settled(window)
        }
        last = window
        return now - startedAt >= Self.timeout ? .gaveUp : .waiting
    }
}

/// Join, follow, hide and leave, as a pure state machine: each poll goes in
/// with the window list, the screens, the panel's frame and the time, and the
/// moves come out. No AppKit, no timers, so all of it is tested with fakes.
struct SidecarEngine: Sendable {
    /// How often to poll while following.
    static let followInterval: TimeInterval = 1.0 / 30
    /// After each of our own moves, how long the panel's frame isn't taken as
    /// the person's doing (our animations are still running).
    static let grace: TimeInterval = 2
    /// Frames this close count as the same: window frames land on whole pixels.
    static let tolerance: CGFloat = 1

    /// One poll's view of the world.
    struct Inputs: Sendable {
        /// On-screen windows, front to back, Quartz coordinates.
        var windows: [WindowInfo]
        var settingsPIDs: Set<pid_t>
        /// This app's process, whose windows never count as covering System Settings.
        var ownPID: pid_t
        /// The primary screen first, Cocoa coordinates.
        var screens: [ScreenGeometry]
        var panelFrame: CGRect
        var panelVisible: Bool
        var mouseDown: Bool
        var now: TimeInterval
    }

    enum Phase: Sendable, Equatable {
        case idle
        case joining(SidecarTarget, SettleDetector)
        case following(SidecarTarget, windowNumber: Int)
    }

    /// The Open panel's window layer.
    let openPanelLayer: Int
    /// Whether to look for the Open panel at all (macOS 27.3 and later).
    let openPanelSupported: Bool

    private(set) var phase: Phase = .idle
    /// True while the panel is off screen because System Settings is covered.
    private(set) var isHiddenByCover = false
    /// The target's frame in Cocoa coordinates, while following.
    private(set) var targetFrame: CGRect?
    /// The last frame we gave the panel, and when.
    private var placed: (frame: CGRect, at: TimeInterval)?
    private var preferRight = true

    init(openPanelLayer: Int, openPanelSupported: Bool) {
        self.openPanelLayer = openPanelLayer
        self.openPanelSupported = openPanelSupported
    }

    /// Joining or following.
    var isEngaged: Bool { phase != .idle }

    var target: SidecarTarget? {
        switch phase {
        case .idle: nil
        case .joining(let target, _), .following(let target, _): target
        }
    }

    /// How long until the next poll; nil when idle.
    var pollInterval: TimeInterval? {
        switch phase {
        case .idle: nil
        case .joining: SettleDetector.pollInterval
        case .following: Self.followInterval
        }
    }

    /// Starts (or restarts) waiting for `target` to settle. The panel stays
    /// where it is until it does.
    mutating func join(_ target: SidecarTarget, now: TimeInterval) {
        phase = .joining(target, SettleDetector(startedAt: now))
        targetFrame = nil
    }

    /// Stops joining or following, and forgets everything. Leaves the panel as it is.
    mutating func stop() {
        phase = .idle
        isHiddenByCover = false
        targetFrame = nil
        placed = nil
    }

    /// One poll. Returns what to do with the panel, in order.
    mutating func update(_ inputs: Inputs) -> [SidecarAction] {
        switch phase {
        case .idle:
            return []
        case .joining(let target, var detector):
            let found = find(target, in: inputs, knownNumber: nil)
            switch detector.observe(found, at: inputs.now) {
            case .waiting:
                phase = .joining(target, detector)
                return []
            case .gaveUp:
                // Quietly: the panel stays where it is.
                stop()
                return []
            case .settled(let window):
                let frame = cocoa(window.bounds, inputs)
                // The first dock is on the right; docking to the Open panel
                // keeps the side the panel is already on.
                preferRight = target == .settings ? true : DockGeometry.isRight(panel: inputs.panelFrame, of: frame)
                guard let docked = place(inputs.panelFrame.size, beside: frame, inputs) else {
                    stop()
                    return []
                }
                phase = .following(target, windowNumber: window.number)
                isHiddenByCover = false
                targetFrame = frame
                placed = (docked, inputs.now)
                return [.move(docked, .dockIn), .show]
            }
        case .following(let target, let number):
            return follow(target, number: number, inputs)
        }
    }

    private mutating func follow(_ target: SidecarTarget, number: Int, _ inputs: Inputs) -> [SidecarAction] {
        if movedByPerson(inputs) {
            // Leave it where they put it.
            stop()
            return []
        }
        if target == .settings, openPanelSupported, find(.openPanel, in: inputs, knownNumber: nil) != nil {
            join(.openPanel, now: inputs.now)
            return []
        }
        guard let window = find(target, in: inputs, knownNumber: number) else {
            if target == .openPanel, find(.settings, in: inputs, knownNumber: nil) != nil {
                join(.settings, now: inputs.now)
                return []
            }
            stop()
            return [.hide]
        }
        let frame = cocoa(window.bounds, inputs)
        targetFrame = frame
        if target == .settings {
            let above = Coverage.windowsAbove(
                window, in: inputs.windows, ignoring: inputs.settingsPIDs.union([inputs.ownPID]))
            if Coverage.isHidden(Coverage.fraction(target: window.bounds, above: above)) {
                guard !isHiddenByCover else { return [] }
                isHiddenByCover = true
                return [.hide]
            }
        }
        guard let docked = place(inputs.panelFrame.size, beside: frame, inputs) else { return [] }
        if isHiddenByCover {
            isHiddenByCover = false
            placed = (docked, inputs.now)
            return [.move(docked, .jump), .show]
        }
        if let placed, Self.same(placed.frame, docked) { return [] }
        placed = (docked, inputs.now)
        return [.move(docked, inputs.mouseDown ? .jump : .follow)]
    }

    /// The person dragged the panel: past the grace after our last move, its
    /// origin isn't where we put it, at the same size. (A size change is the
    /// content growing, which re-docks rather than leaves.)
    private func movedByPerson(_ inputs: Inputs) -> Bool {
        guard inputs.panelVisible, !isHiddenByCover, let placed, inputs.now - placed.at >= Self.grace else {
            return false
        }
        let frame = inputs.panelFrame
        let sameSize =
            abs(frame.width - placed.frame.width) <= Self.tolerance
            && abs(frame.height - placed.frame.height) <= Self.tolerance
        let moved =
            abs(frame.minX - placed.frame.minX) > Self.tolerance
            || abs(frame.minY - placed.frame.minY) > Self.tolerance
        return sameSize && moved
    }

    private func find(_ target: SidecarTarget, in inputs: Inputs, knownNumber: Int?) -> WindowInfo? {
        let layer = target == .settings ? SettingsWindowLocator.mainLayer : openPanelLayer
        return SettingsWindowLocator.find(
            in: inputs.windows, pids: inputs.settingsPIDs, layer: layer, knownNumber: knownNumber)
    }

    private func cocoa(_ quartz: CGRect, _ inputs: Inputs) -> CGRect {
        SettingsWindowLocator.cocoaFrame(quartz, primaryHeight: inputs.screens.first?.frame.height ?? 0)
    }

    private func place(_ size: CGSize, beside target: CGRect, _ inputs: Inputs) -> CGRect? {
        guard let screen = DockGeometry.screen(for: target, in: inputs.screens) else { return nil }
        return DockGeometry.frame(panel: size, target: target, visible: screen.visibleFrame, preferRight: preferRight)
    }

    private static func same(_ a: CGRect, _ b: CGRect) -> Bool {
        abs(a.minX - b.minX) <= tolerance && abs(a.minY - b.minY) <= tolerance
            && abs(a.width - b.width) <= tolerance && abs(a.height - b.height) <= tolerance
    }
}

/// The window the sidecar moves. `PermissionsPanel` in the app; a fake in tests.
@MainActor
protocol DockablePanel: AnyObject {
    var frame: NSRect { get }
    var isVisible: Bool { get }
    func sidecarMove(to frame: CGRect, by move: DockMove)
    func sidecarHide()
    func sidecarShow()
    /// A display link on the panel's screen, for following once per frame
    /// while the mouse button is down. Nil where there is none.
    func sidecarDisplayLink(target: Any, selector: Selector) -> CADisplayLink?
}

/// Everything the sidecar reads from the system. Tests replace it.
struct SidecarEnvironment {
    var windows: any WindowListSource = LiveWindowListSource()
    var settingsPIDs: @MainActor () -> Set<pid_t> = { SettingsWindowLocator.runningSettingsPIDs() }
    var ownPID: pid_t = ProcessInfo.processInfo.processIdentifier
    var screens: @MainActor () -> [ScreenGeometry] = {
        NSScreen.screens.map { ScreenGeometry(frame: $0.frame, visibleFrame: $0.visibleFrame) }
    }
    /// Reading the mouse button needs no permission.
    var isMouseDown: @MainActor () -> Bool = { CGEventSource.buttonState(.hidSystemState, button: .left) }
    var now: @MainActor () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }
    var openPanelLayer: Int = SettingsWindowLocator.openPanelLayer
    /// System Settings' "+" opens a file panel only from macOS 27.3; before,
    /// the person drags straight into the list.
    var openPanelSupported: Bool = {
        if #available(macOS 27.3, *) { return true }
        return false
    }()
    /// Whether the sidecar runs its own timers. Tests turn it off and feed
    /// `Sidecar.apply(snapshot:)` by hand.
    var schedulesPolls = true

    static var live: SidecarEnvironment { SidecarEnvironment() }
}

/// Docks the permissions panel beside System Settings and keeps it there, so
/// a person can drag the app's icon into System Settings with the panel in
/// view. The decisions are `SidecarEngine`'s; this runs the timers, reads the
/// window list off the main thread and moves the panel.
@MainActor
final class Sidecar: NSObject, ObservableObject {
    /// True from `join` until the sidecar stops: it gave up, the person moved
    /// the panel, the target went away, or `stop`.
    @Published private(set) var isFollowing = false
    /// What it is joining or following.
    @Published private(set) var target: SidecarTarget?
    /// The target's frame in Cocoa coordinates, once joined.
    @Published private(set) var targetFrame: CGRect?

    private weak var panel: (any DockablePanel)?
    private let environment: SidecarEnvironment
    private var engine: SidecarEngine
    private var timer: Timer?
    private var timerInterval: TimeInterval?
    private var displayLink: CADisplayLink?
    /// A window-list read is running on `lookups`; ticks meanwhile are skipped
    /// so reads never queue up.
    private var lookupInFlight = false
    private let lookups = DispatchQueue(label: "MacPermissions.Sidecar", qos: .userInteractive)
    // Only read in deinit, to remove the observer.
    nonisolated(unsafe) private var screenObserver: (any NSObjectProtocol)?

    init(panel: any DockablePanel, environment: SidecarEnvironment = .live) {
        self.panel = panel
        self.environment = environment
        engine = SidecarEngine(
            openPanelLayer: environment.openPanelLayer, openPanelSupported: environment.openPanelSupported)
        super.init()
    }

    deinit {
        if let screenObserver { NotificationCenter.default.removeObserver(screenObserver) }
    }

    /// Waits for `target` to finish opening, then docks beside it and follows it.
    func join(target: SidecarTarget) {
        engine.join(target, now: environment.now())
        synchronize()
        tick()
    }

    /// Stops following and tears down the timers. Leaves the panel where it is.
    func stop() {
        engine.stop()
        synchronize()
    }

    /// One poll with `snapshot`, the window list read just now. The timers
    /// call it; tests call it directly.
    func apply(snapshot: [WindowInfo]) {
        guard let panel else {
            stop()
            return
        }
        let mouseDown = environment.isMouseDown()
        let inputs = SidecarEngine.Inputs(
            windows: snapshot, settingsPIDs: environment.settingsPIDs(), ownPID: environment.ownPID,
            screens: environment.screens(), panelFrame: panel.frame, panelVisible: panel.isVisible,
            mouseDown: mouseDown, now: environment.now())
        for action in engine.update(inputs) {
            switch action {
            case .move(let frame, let move): panel.sidecarMove(to: frame, by: move)
            case .hide: panel.sidecarHide()
            case .show: panel.sidecarShow()
            }
        }
        synchronize(mouseDown: mouseDown)
    }

    /// Reads the window list off the main thread, then applies it here.
    private func tick() {
        guard environment.schedulesPolls, engine.isEngaged, !lookupInFlight else { return }
        lookupInFlight = true
        let source = environment.windows
        lookups.async { [weak self] in
            let snapshot = source.snapshot()
            Task { @MainActor [weak self] in
                guard let self else { return }
                lookupInFlight = false
                apply(snapshot: snapshot)
            }
        }
    }

    /// Publishes the engine's state and sets the timers to match it.
    private func synchronize(mouseDown: Bool = false) {
        if isFollowing != engine.isEngaged { isFollowing = engine.isEngaged }
        if target != engine.target { target = engine.target }
        if targetFrame != engine.targetFrame { targetFrame = engine.targetFrame }
        guard environment.schedulesPolls else { return }
        schedule(every: engine.pollInterval)
        // While the button is down the person may be dragging System
        // Settings: follow on every screen refresh too, not just 30 times a second.
        let wantsDisplayLink = mouseDown && engine.phase != .idle && engine.pollInterval == SidecarEngine.followInterval
        if wantsDisplayLink, displayLink == nil, let link = panel?.sidecarDisplayLink(
            target: self, selector: #selector(displayLinkFired(_:)))
        {
            link.add(to: .main, forMode: .common)
            displayLink = link
        } else if !wantsDisplayLink, let link = displayLink {
            link.invalidate()
            displayLink = nil
        }
        observeScreens(engine.isEngaged)
    }

    private func schedule(every interval: TimeInterval?) {
        guard interval != timerInterval else { return }
        timer?.invalidate()
        timer = nil
        timerInterval = interval
        guard let interval else { return }
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in self?.tick() }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    /// Screens added, removed or rearranged: place the panel again now.
    private func observeScreens(_ on: Bool) {
        if on, screenObserver == nil {
            screenObserver = NotificationCenter.default.addObserver(
                forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main
            ) { [weak self] _ in
                Task { @MainActor [weak self] in self?.tick() }
            }
        } else if !on, let observer = screenObserver {
            NotificationCenter.default.removeObserver(observer)
            screenObserver = nil
        }
    }

    @objc private func displayLinkFired(_ link: CADisplayLink) {
        tick()
    }
}
