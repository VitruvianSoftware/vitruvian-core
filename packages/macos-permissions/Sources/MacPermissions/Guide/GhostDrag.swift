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
import SwiftUI

// MARK: The loop

/// The ghost's animated values at one moment of the loop.
struct GhostFrame: Sendable, Equatable {
    var opacity: Double = 0
    /// How far along the path: 0 at the panel's icon, 1 at the drop spot.
    var progress: Double = 0
    var scale: Double = 1
}

/// The loop's keyframes: three tracks, each one 3.65 s cycle long. The
/// overlay animates with them, and tests read them through `timeline`.
enum GhostTimeline {
    /// The flight's slow start and long, soft landing.
    static var flightCurve: UnitCurve {
        let start = GuideConstants.ghostFlightCurveStart
        let end = GuideConstants.ghostFlightCurveEnd
        return .bezier(
            startControlPoint: UnitPoint(x: start.x, y: start.y), endControlPoint: UnitPoint(x: end.x, y: end.y))
    }

    /// The little lift as the ghost is picked up.
    static var pickUpSpring: Spring {
        Spring(
            duration: GuideConstants.ghostPickUpSpringDuration, bounce: GuideConstants.ghostPickUpSpringBounce)
    }

    @KeyframesBuilder<GhostFrame>
    static var keyframes: some Keyframes<GhostFrame> {
        KeyframeTrack(\.opacity) {
            LinearKeyframe(1, duration: GuideConstants.ghostFadeIn)
            LinearKeyframe(1, duration: GuideConstants.ghostShownHold)
            LinearKeyframe(0, duration: GuideConstants.ghostFadeOut)
            LinearKeyframe(0, duration: GuideConstants.ghostHiddenHold)
        }
        KeyframeTrack(\.progress) {
            LinearKeyframe(0, duration: GuideConstants.ghostFlightDelay)
            LinearKeyframe(1, duration: GuideConstants.ghostFlight, timingCurve: flightCurve)
            LinearKeyframe(1, duration: GuideConstants.ghostLandedHold)
            // Back to the start while it is hidden.
            LinearKeyframe(0, duration: GuideConstants.ghostReturn)
        }
        KeyframeTrack(\.scale) {
            SpringKeyframe(GuideConstants.ghostPickUpScale, duration: GuideConstants.ghostPickUp, spring: pickUpSpring)
            LinearKeyframe(1, duration: GuideConstants.ghostSetDown, timingCurve: .easeIn)
            LinearKeyframe(1, duration: GuideConstants.ghostRestHold)
        }
    }

    /// The same keyframes as a timeline a test can read at any time.
    static var timeline: KeyframeTimeline<GhostFrame> {
        KeyframeTimeline(initialValue: GhostFrame()) { keyframes }
    }
}

/// The overlay's content: the icon, see-through, with the closed-hand cursor
/// over it, flying along `flight` on the loop.
struct GhostView: View {
    let flight: GhostFlight
    let icon: NSImage
    let cursor: NSImage
    /// The cursor's hot spot, from its image's top-left corner.
    let hotSpot: CGPoint

    var body: some View {
        let flight = flight
        Color.clear
            .frame(width: flight.frame.width, height: flight.frame.height)
            .overlay(alignment: .topLeading) {
                sprite
                    .keyframeAnimator(initialValue: GhostFrame(), repeating: true) { content, frame in
                        content
                            .scaleEffect(frame.scale)
                            .opacity(frame.opacity)
                            .position(flight.localPoint(at: frame.progress))
                    } keyframes: { _ in
                        GhostTimeline.keyframes
                    }
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }

    /// The icon, with the cursor's hot spot on its centre, as if a hand held it there.
    private var sprite: some View {
        let size = GuideConstants.ghostIconSize
        return ZStack {
            Image(nsImage: icon)
                .resizable()
                .interpolation(.high)
                .frame(width: size, height: size)
                .opacity(GuideConstants.ghostIconOpacity)
            Image(nsImage: cursor)
                .offset(x: cursor.size.width / 2 - hotSpot.x, y: cursor.size.height / 2 - hotSpot.y)
        }
        .frame(width: size, height: size)
    }
}

// MARK: The overlay

/// What the ghost guide asks of the overlay. `GhostDrag` in the app; a fake in tests.
@MainActor
protocol GhostPresenting: AnyObject {
    /// The app whose icon flies. Set before `start`.
    var appURL: URL? { get set }
    /// Shows the loop from `start` (the panel's icon) to `end` (the drop spot),
    /// both in Cocoa screen coordinates. Called again, it moves the path.
    func start(from start: CGPoint, to end: CGPoint)
    /// Takes the ghost off screen.
    func stop()
}

/// Everything the overlay reads from the system. Tests replace it.
struct GhostDragEnvironment {
    var screens: @MainActor () -> [ScreenGeometry] = {
        NSScreen.screens.map { ScreenGeometry(frame: $0.frame, visibleFrame: $0.visibleFrame) }
    }
    /// The pixels per point of the screen with `frame`.
    var backingScale: @MainActor (_ frame: CGRect?) -> CGFloat = { frame in
        let screen = NSScreen.screens.first { $0.frame == frame } ?? NSScreen.main
        return screen?.backingScaleFactor ?? 2
    }
    var icon: @MainActor (URL) -> NSImage = { NSWorkspace.shared.icon(forFile: $0.path(percentEncoded: false)) }
    /// Tests pass one that keeps the overlay off screen.
    var orderFront: @MainActor (NSWindow) -> Void = { $0.orderFrontRegardless() }

    static var live: GhostDragEnvironment { GhostDragEnvironment() }
}

/// The ghost drag on screen: a click-through overlay just above modal panels,
/// covering only the flight path, with the looping icon in it.
@MainActor
final class GhostDrag: GhostPresenting {
    var appURL: URL?
    /// The overlay while the ghost shows.
    private(set) var window: GhostWindow?
    /// The flight shown now; nil while stopped.
    private(set) var flight: GhostFlight?
    private var shownURL: URL?
    private let environment: GhostDragEnvironment

    init(environment: GhostDragEnvironment = .live) {
        self.environment = environment
    }

    func start(from start: CGPoint, to end: CGPoint) {
        guard let appURL else { return }
        let screen = GhostPath.screen(start: start, end: end, in: environment.screens())
        let flight = GhostFlight(
            start: start, end: end, screen: screen, backingScale: environment.backingScale(screen?.frame))
        guard flight != self.flight || appURL != shownURL || window == nil else { return }
        let view = GhostView(
            flight: flight, icon: environment.icon(appURL), cursor: NSCursor.closedHand.image,
            hotSpot: NSCursor.closedHand.hotSpot)
        if let window {
            window.setFrame(flight.frame, display: false)
            window.hosting.rootView = view
        } else {
            let window = GhostWindow(frame: flight.frame, view: view)
            self.window = window
            environment.orderFront(window)
        }
        self.flight = flight
        shownURL = appURL
    }

    func stop() {
        window?.orderOut(nil)
        window?.close()
        window = nil
        flight = nil
        shownURL = nil
    }
}

/// The ghost's overlay: borderless, never key, click-through, on every Space.
final class GhostWindow: NSPanel {
    let hosting: NSHostingView<GhostView>

    init(frame: CGRect, view: GhostView) {
        hosting = NSHostingView(rootView: view)
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        hidesOnDeactivate = false
        animationBehavior = .none
        isReleasedWhenClosed = false
        isRestorable = false
        level = GuideConstants.ghostLevel
        collectionBehavior = [.canJoinAllSpaces, .transient, .ignoresCycle, .fullScreenAuxiliary]
        setAccessibilityElement(false)
        // The window sets the view's size, never the other way round.
        hosting.sizingOptions = []
        contentView = hosting
        setFrame(frame, display: false)
    }

    // The ghost never takes focus.
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

// MARK: When it runs

/// Where the drag section's icon is on screen. The icon's view registers
/// itself here and says when it may have moved.
@MainActor
final class GhostAnchor {
    weak var view: NSView?
    /// Runs, once per run-loop turn, after the icon was placed or moved.
    var onChange: (() -> Void)?
    private var pending = false

    /// The icon's frame in Cocoa screen coordinates; nil while it isn't in a window.
    var screenFrame: CGRect? {
        guard let view, let window = view.window else { return nil }
        return window.convertToScreen(view.convert(view.bounds, to: nil))
    }

    /// The icon went into a window, or moved in it. Coalesced, and run after
    /// the layout that moved it rather than during it.
    func changed() {
        guard !pending else { return }
        pending = true
        Task { @MainActor [weak self] in
            guard let self else { return }
            pending = false
            onChange?()
        }
    }
}

/// The panel the ghost flies from. `PermissionsPanel` in the app; a fake in tests.
@MainActor
protocol GhostHostPanel: AnyObject {
    /// On screen and not hidden behind other windows.
    var showsToThePerson: Bool { get }
}

extension PermissionsPanel: GhostHostPanel {
    var showsToThePerson: Bool { isVisible && occlusionState.contains(.visible) }
}

/// Decides when the ghost runs. It runs while the drag section offers its
/// icon, the person isn't dragging it and hasn't just tried, a drop target
/// exists, and the panel shows. It stops as soon as any of these fails, and
/// looks again when the panel moves or is covered or uncovered.
///
/// A real drag stops it at once. If the drag ends with the row still not on
/// (cancelled, or dropped where it didn't take), the ghost comes back 2 s
/// later: a person who tried and missed sees it again. A row that turned on
/// has no section, so nothing comes back for it. Nothing else brings it back
/// mid-drag. The section going away ends the drag, though: the icon being
/// dragged goes with it, so AppKit may never say the drag ended, and the
/// ghost would otherwise stay off for good. It comes back 2 s later, as after
/// any drag, if the section has come back by then.
@MainActor
final class GhostDragGuide {
    let anchor = GhostAnchor()
    let ghost: any GhostPresenting
    let osVersion: OperatingSystemVersion
    /// Told whether the guide wants the drop target looked for: while all but the target hold.
    var onWantsTarget: ((Bool) -> Void)?
    /// Runs `work` after `delay` seconds on the main actor. Tests replace it to run it by hand.
    var schedule: @MainActor (_ delay: TimeInterval, _ work: @escaping @MainActor @Sendable () -> Void) -> Void = {
        delay, work in
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(delay))
            work()
        }
    }
    /// The section offering its icon; nil while none does.
    private(set) var section: DragSectionState?
    /// A real drag of the icon is under way.
    private(set) var isDragging = false
    /// The row whose ghost waits after a drag, until the re-arm delay passes.
    private(set) var restingRow: String?
    private(set) var target: DropTarget?
    private(set) var isRunning = false
    private(set) var wantsTarget = false
    /// The ends of the flight shown now.
    private(set) var shown: (start: CGPoint, end: CGPoint)?
    private weak var panel: (any GhostHostPanel)?
    /// Counts drags, so a re-arm scheduled before a later drag does nothing.
    private var drags = 0
    // Read in deinit to tear down; otherwise only on the main actor.
    nonisolated(unsafe) private var observers: [any NSObjectProtocol] = []

    /// `window` is the panel's window, watched for moves and occlusion
    /// changes; tests pass none and call `recheck()` by hand.
    init(
        panel: any GhostHostPanel, window: NSWindow? = nil, ghost: any GhostPresenting,
        osVersion: OperatingSystemVersion
    ) {
        self.panel = panel
        self.ghost = ghost
        self.osVersion = osVersion
        anchor.onChange = { [weak self] in self?.evaluate() }
        if let window { observe(window) }
    }

    deinit {
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
    }

    /// Whether the ghost waits on the person: they are dragging, or have
    /// just tried with this row and the re-arm delay hasn't passed.
    var dragStarted: Bool {
        isDragging || (restingRow != nil && restingRow == section?.rowID)
    }

    /// Whether the ghost runs, given each condition.
    static func shouldRun(offersDrag: Bool, dragStarted: Bool, hasTarget: Bool, panelShows: Bool) -> Bool {
        offersDrag && !dragStarted && hasTarget && panelShows
    }

    /// The drag section that offers its icon now, or nil.
    func show(_ section: DragSectionState?) {
        self.section = section
        // The icon being dragged is gone with its section: the drag is over.
        if section == nil, isDragging {
            dragEnded()
            return
        }
        evaluate()
    }

    /// A real drag of the icon started: the ghost goes at once.
    func dragBegan() {
        drags += 1
        isDragging = true
        restingRow = section?.rowID
        evaluate()
    }

    /// The real drag ended. The ghost stays away for 2 s, then comes back if
    /// the row still offers its icon.
    func dragEnded() {
        guard isDragging else { return }
        isDragging = false
        let drag = drags
        schedule(GuideConstants.ghostRearmDelay) { [weak self] in
            guard let self, drag == drags else { return }
            restingRow = nil
            evaluate()
        }
        evaluate()
    }

    /// The drop target as last found; nil when none is on screen.
    func targetChanged(_ target: DropTarget?) {
        self.target = target
        evaluate()
    }

    /// Something may have moved: the panel (moved, resized, changed screen,
    /// covered or uncovered), the screens, or the icon within the panel.
    func recheck() {
        evaluate()
    }

    /// The panel is closing.
    func tearDown() {
        for observer in observers { NotificationCenter.default.removeObserver(observer) }
        observers = []
        // A re-arm still waiting does nothing now.
        drags += 1
        section = nil
        evaluate()
        onWantsTarget = nil
        anchor.onChange = nil
    }

    private func evaluate() {
        let panelShows = panel?.showsToThePerson ?? false
        let armed = section != nil && !dragStarted && panelShows
        if wantsTarget != armed {
            wantsTarget = armed
            onWantsTarget?(armed)
        }
        let runs = Self.shouldRun(
            offersDrag: section != nil, dragStarted: dragStarted, hasTarget: target != nil, panelShows: panelShows)
        // The icon must be in the panel too: it is where the ghost starts.
        guard runs, let section, let target, let icon = anchor.screenFrame else {
            stopGhost()
            return
        }
        let start = CGPoint(x: icon.midX, y: icon.midY)
        let end = GhostPath.endPoint(target: target.frame, osVersion: osVersion)
        if isRunning, let shown, shown.start == start, shown.end == end, ghost.appURL == section.appURL { return }
        ghost.appURL = section.appURL
        ghost.start(from: start, to: end)
        isRunning = true
        shown = (start, end)
    }

    private func stopGhost() {
        guard isRunning else { return }
        ghost.stop()
        isRunning = false
        shown = nil
    }

    private func observe(_ window: NSWindow) {
        let names = [
            NSWindow.didMoveNotification, NSWindow.didResizeNotification,
            NSWindow.didChangeOcclusionStateNotification, NSWindow.didChangeScreenNotification,
        ]
        let center = NotificationCenter.default
        for name in names {
            observers.append(
                center.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.recheck() }
                })
        }
        // The visible frame's top, which caps the arc, moves with the screens.
        observers.append(
            center.addObserver(
                forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.recheck() }
            })
    }
}
