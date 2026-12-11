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
import Combine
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
    /// Going back to where it was before the first dock: 0.35 s, ease in and out.
    case home
    /// No animation: while the mouse button is down, and when coming back from hidden.
    case jump

    var duration: TimeInterval {
        switch self {
        case .dockIn, .home: GuideConstants.dockInDuration
        case .follow: GuideConstants.followDuration
        case .jump: 0
        }
    }

    /// The animation's curve.
    var timing: CAMediaTimingFunctionName {
        switch self {
        case .dockIn, .home: .easeInEaseOut
        case .follow: .easeOut
        case .jump: .linear
        }
    }
}

/// What the sidecar asks of the panel.
enum SidecarAction: Sendable, Equatable {
    case move(CGRect, DockMove)
    /// Take it off screen while other apps' windows cover System Settings.
    case hide
    /// Put it back on screen without taking focus.
    case show
}

/// Waits for a window to finish opening: the same window with the same frame
/// on two polls in a row. Gives up after `timeout`.
struct SettleDetector: Sendable, Equatable {
    static let pollInterval = GuideConstants.settlePollInterval
    static let timeout = GuideConstants.settleTimeout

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
///
/// The panel never ends up invisible: when System Settings closes, or a
/// re-join gives up, it goes back home (where it was before its first dock)
/// and stays on screen. While System Settings is minimised or on another
/// Space, the panel waits at home and docks again when it comes back.
struct SidecarEngine: Sendable {
    // The numbers are `GuideConstants`'.
    static let followInterval = GuideConstants.followInterval
    static let parkedInterval = GuideConstants.parkedInterval
    static let grace = GuideConstants.moveGrace
    static let tolerance = GuideConstants.frameTolerance

    /// One poll's view of the world.
    struct Inputs: Sendable {
        /// Windows front to back, Quartz coordinates. The on-screen ones, plus
        /// System Settings' off-screen ones (minimised, on another Space) when
        /// its main window isn't on screen.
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
        /// System Settings is open but off screen; the panel waits at home.
        case parked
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
    /// The panel's frame before its first dock, where it goes back to.
    private(set) var home: CGRect?
    /// The last frame we gave the panel, and when. Nil skips the check for
    /// the person moving the panel, and makes the next poll place it again.
    private var placed: (frame: CGRect, at: TimeInterval)?
    private var preferRight = true
    /// When the panel last went home to wait for System Settings to come back on screen.
    private var parkedSince: TimeInterval?
    /// The screens changed since the last poll.
    private var screensMoved = false
    /// System Settings went away (its process ended or its window closed, or a
    /// closed window never came back) since the last `takeSettingsEnded`.
    /// Minimised, covered or on another Space isn't that: the panel waits for those.
    private var settingsEnded = false

    init(openPanelLayer: Int, openPanelSupported: Bool) {
        self.openPanelLayer = openPanelLayer
        self.openPanelSupported = openPanelSupported
    }

    /// True once, after the poll that found System Settings gone for good.
    mutating func takeSettingsEnded() -> Bool {
        defer { settingsEnded = false }
        return settingsEnded
    }

    /// Joining, following, or waiting for System Settings to come back on screen.
    var isEngaged: Bool { phase != .idle }

    var target: SidecarTarget? {
        switch phase {
        case .idle, .parked: nil
        case .joining(let target, _), .following(let target, _): target
        }
    }

    /// How long until the next poll; nil when idle.
    var pollInterval: TimeInterval? {
        switch phase {
        case .idle: nil
        case .joining: SettleDetector.pollInterval
        case .following: Self.followInterval
        case .parked: Self.parkedInterval
        }
    }

    /// Starts (or restarts) waiting for `target` to settle. The panel stays
    /// where it is until it does. Home is kept across re-joins.
    mutating func join(_ target: SidecarTarget, now: TimeInterval) {
        settingsEnded = false
        phase = .joining(target, SettleDetector(startedAt: now))
        targetFrame = nil
    }

    /// Stops joining or following, and forgets everything. Leaves the panel as it is.
    mutating func stop() {
        phase = .idle
        isHiddenByCover = false
        targetFrame = nil
        placed = nil
        home = nil
        parkedSince = nil
        screensMoved = false
    }

    /// The screens changed: macOS may have moved the panel itself. That isn't
    /// the person moving it, so skip that check and place it again next poll.
    /// While parked, the next poll puts the panel back inside a screen's visible frame.
    mutating func screensChanged() {
        placed = nil
        screensMoved = true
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
                // Quietly. After an earlier dock the panel goes back home;
                // before one it never moved.
                return goHome(inputs, thenPark: false)
            case .settled(let window):
                return dock(target, beside: window, inputs)
            }
        case .following(let target, let number):
            if movedByPerson(inputs) { return leave() }
            return follow(target, number: number, inputs)
        case .parked:
            if movedByPerson(inputs) { return leave() }
            if find(.settings, in: inputs, knownNumber: nil) != nil {
                join(.settings, now: inputs.now)
                return []
            }
            // A closed window macOS keeps off screen while System Settings runs
            // looks the same as a minimised one: stop waiting after a while.
            if let parkedSince, inputs.now - parkedSince >= GuideConstants.parkedTimeout {
                stop()
                settingsEnded = true
                return []
            }
            if settingsIsOffScreen(inputs) { return reclampHome(inputs) }
            // Its process ended or the window closed: the panel is home already.
            stop()
            settingsEnded = true
            return []
        }
    }

    /// After a screen change while parked: home moved back inside the visible
    /// frame of the screen it overlaps most, if it isn't there already.
    private mutating func reclampHome(_ inputs: Inputs) -> [SidecarAction] {
        guard screensMoved else { return [] }
        screensMoved = false
        guard let home, let screen = DockGeometry.screen(for: home, in: inputs.screens) else { return [] }
        let frame = DockGeometry.clamp(
            CGRect(origin: home.origin, size: inputs.panelFrame.size), into: screen.visibleFrame)
        placed = (frame, inputs.now)
        return Self.same(frame, inputs.panelFrame) ? [] : [.move(frame, .home)]
    }

    private mutating func dock(
        _ target: SidecarTarget, beside window: WindowInfo, _ inputs: Inputs
    ) -> [SidecarAction] {
        let frame = cocoa(window.bounds, inputs)
        // The first dock is on the right; docking to the Open panel keeps the
        // side the panel is already on.
        preferRight = target == .settings ? true : DockGeometry.isRight(panel: inputs.panelFrame, of: frame)
        guard let docked = place(inputs.panelFrame.size, beside: frame, inputs) else {
            stop()
            return []
        }
        if home == nil { home = inputs.panelFrame }
        phase = .following(target, windowNumber: window.number)
        isHiddenByCover = false
        targetFrame = frame
        placed = (docked, inputs.now)
        return [.move(docked, .dockIn), .show]
    }

    private mutating func follow(_ target: SidecarTarget, number: Int, _ inputs: Inputs) -> [SidecarAction] {
        if target == .settings, openPanelSupported, find(.openPanel, in: inputs, knownNumber: nil) != nil {
            join(.openPanel, now: inputs.now)
            return []
        }
        guard let window = find(target, in: inputs, knownNumber: number) else {
            if target == .openPanel, find(.settings, in: inputs, knownNumber: nil) != nil {
                join(.settings, now: inputs.now)
                return []
            }
            // Minimised or on another Space: wait at home. Closed: go home and stop.
            let offScreen = settingsIsOffScreen(inputs)
            let actions = goHome(inputs, thenPark: offScreen)
            if !offScreen { settingsEnded = true }
            return actions
        }
        let frame = cocoa(window.bounds, inputs)
        targetFrame = frame
        if target == .settings {
            let onScreen = inputs.windows.filter(\.isOnScreen)
            let above = Coverage.windowsAbove(
                window, in: onScreen, ignoring: inputs.settingsPIDs.union([inputs.ownPID]))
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

    /// The panel back where it was before its first dock, clamped onto a
    /// screen, and on screen. Then either waits there (`thenPark`) or stops.
    /// With no earlier dock there is nowhere to go back to: it just stops.
    private mutating func goHome(_ inputs: Inputs, thenPark: Bool) -> [SidecarAction] {
        guard let home else {
            stop()
            return []
        }
        var actions: [SidecarAction] = []
        if let screen = DockGeometry.screen(for: home, in: inputs.screens) {
            let frame = DockGeometry.clamp(
                CGRect(origin: home.origin, size: inputs.panelFrame.size), into: screen.visibleFrame)
            actions = isHiddenByCover ? [.move(frame, .jump), .show] : [.move(frame, .home)]
            placed = (frame, inputs.now)
        } else if isHiddenByCover {
            actions = [.show]
        }
        if thenPark {
            phase = .parked
            parkedSince = inputs.now
            screensMoved = false
            isHiddenByCover = false
            targetFrame = nil
        } else {
            stop()
        }
        return actions
    }

    /// The person moved the panel: leave it where they put it.
    private mutating func leave() -> [SidecarAction] {
        stop()
        return []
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

    /// The target on screen now.
    private func find(_ target: SidecarTarget, in inputs: Inputs, knownNumber: Int?) -> WindowInfo? {
        let layer = target == .settings ? SettingsWindowLocator.mainLayer : openPanelLayer
        return SettingsWindowLocator.find(
            in: inputs.windows.filter(\.isOnScreen), pids: inputs.settingsPIDs, layer: layer,
            knownNumber: knownNumber)
    }

    /// System Settings has a main window, but not on screen: minimised, or on another Space.
    private func settingsIsOffScreen(_ inputs: Inputs) -> Bool {
        SettingsWindowLocator.find(
            in: inputs.windows.filter { !$0.isOnScreen }, pids: inputs.settingsPIDs,
            layer: SettingsWindowLocator.mainLayer) != nil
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

/// The display link's target. It holds the sidecar weakly: a display link
/// keeps its target alive, and the sidecar must be free to go away.
@MainActor
private final class DisplayLinkTarget: NSObject {
    weak var sidecar: Sidecar?

    init(_ sidecar: Sidecar) {
        self.sidecar = sidecar
    }

    @objc func fired(_ link: CADisplayLink) {
        sidecar?.displayLinkFired()
    }
}

/// Docks the permissions panel beside System Settings and keeps it there, so
/// a person can drag the app's icon into System Settings with the panel in
/// view. The decisions are `SidecarEngine`'s; this runs the timers, reads the
/// window list off the main thread and moves the panel.
@MainActor
final class Sidecar: NSObject, ObservableObject {
    /// True from `join` until the sidecar stops: the person moved the panel,
    /// System Settings closed, a join gave up, or `stop`. Stays true while
    /// System Settings is minimised or on another Space.
    @Published private(set) var isFollowing = false
    /// What it is joining or following.
    @Published private(set) var target: SidecarTarget?
    /// The target's frame in Cocoa coordinates, once joined.
    @Published private(set) var targetFrame: CGRect?
    /// Sends when System Settings goes away for good: its process ends or its
    /// window closes (and the panel goes home), or a window macOS keeps off
    /// screen never comes back. Not for cover, minimise or a Space switch: the
    /// panel waits for those. Sent on the main actor.
    var settingsEnded: AnyPublisher<Void, Never> { settingsEndedSubject.eraseToAnyPublisher() }
    private let settingsEndedSubject = PassthroughSubject<Void, Never>()

    private weak var panel: (any DockablePanel)?
    private let environment: SidecarEnvironment
    private var engine: SidecarEngine
    private var timerInterval: TimeInterval?
    /// A window-list read is running on `lookups`; ticks meanwhile are skipped
    /// so reads never queue up.
    private var lookupInFlight = false
    private let lookups = DispatchQueue(label: "MacPermissions.Sidecar", qos: .userInteractive)
    /// System Settings' process ids, read once per join rather than every
    /// poll. Read again while empty (System Settings still launching) and
    /// after any app launches or quits.
    private var cachedPIDs: Set<pid_t> = []
    private var pidsStale = true
    // Read in deinit to tear down; otherwise only on the main actor.
    nonisolated(unsafe) private var timer: Timer?
    nonisolated(unsafe) private var displayLink: CADisplayLink?
    nonisolated(unsafe) private var observers: [(NotificationCenter, any NSObjectProtocol)] = []

    init(panel: any DockablePanel, environment: SidecarEnvironment = .live) {
        self.panel = panel
        self.environment = environment
        engine = SidecarEngine(
            openPanelLayer: environment.openPanelLayer, openPanelSupported: environment.openPanelSupported)
        super.init()
    }

    deinit {
        timer?.invalidate()
        displayLink?.invalidate()
        for (center, observer) in observers { center.removeObserver(observer) }
    }

    /// Waits for `target` to finish opening, then docks beside it and follows it.
    func join(target: SidecarTarget) {
        pidsStale = true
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
            windows: snapshot, settingsPIDs: settingsPIDs(), ownPID: environment.ownPID,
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
        if engine.takeSettingsEnded() { settingsEndedSubject.send() }
    }

    /// The screens were added, removed or rearranged: place the panel again,
    /// without taking a move macOS made for the person's.
    func screensChanged() {
        engine.screensChanged()
        tick()
    }

    /// An app launched or quit: read System Settings' process ids again.
    func processesChanged() {
        pidsStale = true
    }

    private func receive(_ snapshot: [WindowInfo]) {
        lookupInFlight = false
        apply(snapshot: snapshot)
    }

    fileprivate func displayLinkFired() {
        tick()
    }

    private func settingsPIDs() -> Set<pid_t> {
        if pidsStale || cachedPIDs.isEmpty {
            cachedPIDs = environment.settingsPIDs()
            pidsStale = false
        }
        return cachedPIDs
    }

    /// Reads the window list off the main thread, then applies it here. When
    /// System Settings' main window isn't on screen, its off-screen windows
    /// are read too, to tell minimised or on another Space from closed.
    private func tick() {
        guard environment.schedulesPolls, engine.isEngaged, !lookupInFlight else { return }
        lookupInFlight = true
        let source = environment.windows
        let pids = settingsPIDs()
        lookups.async { [weak self] in
            var snapshot = source.snapshot()
            if !pids.isEmpty,
                SettingsWindowLocator.find(in: snapshot, pids: pids, layer: SettingsWindowLocator.mainLayer) == nil
            {
                snapshot += source.offScreenWindows(of: pids)
            }
            let window = snapshot
            Task { @MainActor in self?.receive(window) }
        }
    }

    /// Publishes the engine's state and sets the timers and observers to match it.
    private func synchronize(mouseDown: Bool = false) {
        if isFollowing != engine.isEngaged { isFollowing = engine.isEngaged }
        if target != engine.target { target = engine.target }
        if targetFrame != engine.targetFrame { targetFrame = engine.targetFrame }
        observe(engine.isEngaged)
        guard environment.schedulesPolls else { return }
        schedule(every: engine.pollInterval)
        // While the button is down the person may be dragging System
        // Settings: follow on every screen refresh too, not just 30 times a second.
        let following = if case .following = engine.phase { true } else { false }
        let wantsDisplayLink = mouseDown && following
        if wantsDisplayLink, displayLink == nil,
            let link = panel?.sidecarDisplayLink(
                target: DisplayLinkTarget(self), selector: #selector(DisplayLinkTarget.fired(_:)))
        {
            link.add(to: .main, forMode: .common)
            displayLink = link
        } else if !wantsDisplayLink, let link = displayLink {
            link.invalidate()
            displayLink = nil
        }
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

    /// Screen changes, and apps launching or quitting, while engaged.
    private func observe(_ on: Bool) {
        if on, observers.isEmpty {
            let app = NotificationCenter.default
            let workspace = NSWorkspace.shared.notificationCenter
            observers = [
                (
                    app,
                    app.addObserver(
                        forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main
                    ) { [weak self] _ in
                        Task { @MainActor [weak self] in self?.screensChanged() }
                    }
                ),
            ]
            let launchedOrQuit = [
                NSWorkspace.didLaunchApplicationNotification, NSWorkspace.didTerminateApplicationNotification,
            ]
            for name in launchedOrQuit {
                let observer = workspace.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                    Task { @MainActor [weak self] in self?.processesChanged() }
                }
                observers.append((workspace, observer))
            }
        } else if !on, !observers.isEmpty {
            for (center, observer) in observers { center.removeObserver(observer) }
            observers = []
        }
    }
}
