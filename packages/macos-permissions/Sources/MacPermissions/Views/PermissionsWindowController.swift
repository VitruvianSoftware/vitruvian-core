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
import SwiftUI

/// The window that shows the permissions step: a floating panel that never
/// takes focus, so it stays in view beside System Settings while the person
/// works there. One at a time: presenting again while it is open brings the
/// same panel to the front, showing the rows of the center just presented.
@MainActor
public final class PermissionsWindowController: NSWindowController, NSWindowDelegate {
    static let width: CGFloat = 560

    /// The step's window while it is open.
    private(set) static var current: PermissionsWindowController?

    /// Brings the window to the front. Tests swap it for one that shows the
    /// window invisibly, so they never take focus from the person at the Mac.
    static var bringToFront: @MainActor (NSWindow) -> Void = { window in
        // The panel floats above other apps' windows without the app being
        // active, so it doesn't activate: whatever app the person is in (System
        // Settings, once a row opens it) keeps focus. A non-activating panel
        // can still be key, so its buttons' keyboard shortcuts work.
        window.orderFrontRegardless()
        window.makeKey()
    }

    /// Keeps the app running while a panel exists. Tests swap it for one that
    /// counts, so they can check every hold is let go exactly once.
    static var terminationHold: TerminationHold = .live

    /// Runs once, when the window closes by Continue, Skip or the close button.
    private var onClose: (() -> Void)?
    /// The hold this panel took, until the window closes or the controller
    /// goes, whichever comes first, and lets it go.
    private var heldTermination: TerminationHold?
    /// Set as the window closes, so presenting again opens a fresh window
    /// rather than reviving this one.
    private var isClosing = false
    /// Docks the panel beside System Settings when a row opens it.
    let sidecar: Sidecar
    /// The drag section, and the spotlight while its icon is dragged.
    let guide: DragGuideModel
    /// Points at the notifications banner while macOS asks.
    let promptGuide: PromptGuide
    /// The center whose rows the panel shows. A host that replaces its center
    /// while the panel is open presents the new one, and the panel moves to
    /// it (`replaceCenter`).
    private var center: PermissionCenter
    private var paneOpened: AnyCancellable?
    private var settingsEnded: AnyCancellable?
    /// The hosted view, built for one center at a time.
    private var hosting: NSHostingController<PermissionsPanelContent>? {
        window?.contentViewController as? NSHostingController<PermissionsPanelContent>
    }

    convenience init(appName: String, center: PermissionCenter, onClose: (() -> Void)?) {
        self.init(appName: appName, center: center, sidecar: .live, onClose: onClose)
    }

    /// Tests pass a `sidecar` environment that reads fake windows, a drop
    /// guide environment, spotlight and ghost that never touch the screen,
    /// a `ghostPanel` that says whether the panel shows, and a prompt guide
    /// environment and spotlight that neither activate the app nor draw.
    init(
        appName: String, center: PermissionCenter, sidecar environment: SidecarEnvironment,
        dropGuide: DropGuideEnvironment = .live, spotlight: (any SpotlightPresenting)? = nil,
        ghost: (any GhostPresenting)? = nil, ghostPanel: (any GhostHostPanel)? = nil,
        promptGuide promptEnvironment: PromptGuideEnvironment = .live,
        promptSpotlight: (any PromptSpotlightPresenting)? = nil,
        onClose: (() -> Void)?
    ) {
        let window = PermissionsPanel(width: Self.width)
        self.onClose = onClose
        self.center = center
        // Before the prompt shows: the app comes forward, so macOS credits the
        // prompt to it, and the panel with it.
        var promptEnvironment = promptEnvironment
        let activateApp = promptEnvironment.activateApp
        promptEnvironment.activateApp = { [weak window] in
            activateApp()
            if let window { Self.bringToFront(window) }
        }
        promptGuide = PromptGuide(spotlight: promptSpotlight ?? SpotlightPanel(), environment: promptEnvironment)
        sidecar = Sidecar(panel: window, environment: environment)
        guide = DragGuideModel(
            center: center,
            dropGuide: DropGuide(panel: window, spotlight: spotlight ?? SpotlightPanel(), environment: dropGuide),
            ghost: GhostDragGuide(
                panel: ghostPanel ?? window, window: window, ghost: ghost ?? GhostDrag(),
                osVersion: dropGuide.osVersion),
            osVersion: dropGuide.osVersion)
        super.init(window: window)

        let hosting = NSHostingController(rootView: content(appName: appName))
        let screens = environment.screens
        window.maximumHeight = { frame in PanelSizing.maximumHeight(for: frame, in: screens()) }
        // The content runs up under the hidden title bar: no safe area, so the
        // panel is exactly as tall as the content.
        hosting.safeAreaRegions = []
        // The window follows the content's height as the rows' statuses arrive.
        hosting.sizingOptions = [.preferredContentSize]
        window.contentViewController = hosting
        // Setting the controller sizes the window to a view that hasn't been laid
        // out yet; size it to the content now so it opens at its real size (the
        // panel keeps it within its screen).
        window.setContentSize(hosting.view.fittingSize)
        window.delegate = self

        listen(to: center)
        // System Settings is gone for good: no window left to drag into, so
        // the drag steps go until a row opens a pane again. The center the
        // panel shows then, if the host has replaced it since.
        settingsEnded = sidecar.settingsEnded.sink { [weak self] in
            MainActor.assumeIsolated { self?.center.clearLastOpenedPane() }
        }

        // The panel hides itself (`orderOut`) while another window covers
        // System Settings. An app that opts into automatic termination, or
        // quits after its last window closes, could then be ended with the
        // step still under way. Hold it off until the window closes. The
        // calls are counted, so a host's own hold is unaffected.
        let hold = Self.terminationHold
        hold.begin()
        heldTermination = hold
    }

    required init?(coder: NSCoder) { nil }

    /// A controller freed with its window never closed still lets go of its
    /// hold. A plain deinit, not `isolated deinit`: that needs Swift 6.2, and
    /// the Vitruvian Code mirror builds this package with Swift 6.1. It only
    /// reads the hold (Sendable, and its `end` is safe on any thread), and
    /// `windowWillClose` clears it when it lets go first, so it ends once.
    deinit {
        heldTermination?.end()
    }

    /// Shows the permissions step, or brings it to the front if it is open.
    /// Returns its window, so an app that lives only while the step is open
    /// can watch for it closing (`NSWindow.willCloseNotification`). If it is
    /// open for another center (the app replaced its own), the same window
    /// shows this one's rows from now on.
    @discardableResult
    public static func present(appName: String, center: PermissionCenter) -> NSWindow? {
        show(appName: appName, center: center, onClose: nil)
    }

    /// Shows the step only when the app lists a permission it hasn't shown the
    /// person before, and records them as shown once the window closes.
    public static func presentIfNeeded(
        appName: String, center: PermissionCenter, defaults: UserDefaults = .standard
    ) {
        guard PermissionsOnboarding.shouldShow(center.requirements, defaults: defaults) else { return }
        let requirements = center.requirements
        show(appName: appName, center: center) {
            PermissionsOnboarding.markShown(requirements, defaults: defaults)
        }
    }

    @discardableResult
    static func show(appName: String, center: PermissionCenter, onClose: (() -> Void)?) -> NSWindow? {
        let controller: PermissionsWindowController
        // Reuse it even when it's off screen (the app was hidden), so a pending
        // "mark shown" isn't lost with a second window.
        if let current, !current.isClosing {
            controller = current
            if controller.onClose == nil { controller.onClose = onClose }
            // The app replaced its center: the same window, hold and callback,
            // with the new center's rows. Nothing happens for the same center.
            controller.replaceCenter(with: center, appName: appName)
        } else {
            controller = PermissionsWindowController(appName: appName, center: center, onClose: onClose)
            controller.window?.center()
            current = controller
        }
        if let window = controller.window { bringToFront(window) }
        return controller.window
    }

    /// Shows `newCenter`'s rows in place of the current center's. Done in
    /// place, not by closing and opening a new panel: the window, where it
    /// is, its termination hold and its `onClose` all stay, so a host that
    /// watches the window or quits on `onClose` sees nothing happen. The old
    /// center is left as a closed panel leaves it.
    func replaceCenter(with newCenter: PermissionCenter, appName: String) {
        guard newCenter !== center, !isClosing else { return }
        let oldCenter = center
        paneOpened = nil
        center = newCenter
        listen(to: newCenter)
        // The guide first, so forgetting the old center's pane can't hide
        // the drag steps for a moment before the new center's show.
        guide.follow(newCenter)
        leave(oldCenter)
        // New rows, not the old ones updated: the old list ends its center's
        // live updates as it goes, and the new one starts its own.
        hosting?.rootView = content(appName: appName)
    }

    /// The hosted view for the center the panel shows now.
    private func content(appName: String) -> PermissionsPanelContent {
        PermissionsPanelContent(appName: appName, center: center, guide: guide) { [weak self] in
            self?.finish()
        }
    }

    /// Docks beside System Settings when one of `center`'s rows opens it, and
    /// points at the notifications banner when `center` asks.
    private func listen(to center: PermissionCenter) {
        // Sent on the main actor, so this runs there.
        paneOpened = center.settingsPaneOpened.sink { [weak self] _ in
            MainActor.assumeIsolated { self?.sidecar.join(target: .settings) }
        }
        center.askPresenter = promptGuide
    }

    /// Takes back what the panel set on `center`, as it closes or moves to
    /// another center: its asks aren't guided here any more, and the pane a
    /// row opened belongs to this panel, so a panel opened later starts with
    /// no drag steps and nothing looks for its windows.
    private func leave(_ center: PermissionCenter) {
        if center.askPresenter === promptGuide { center.askPresenter = nil }
        center.clearLastOpenedPane()
    }

    /// Lets go of the termination hold this panel took, once: whichever of
    /// the window closing and the controller going comes first.
    private func releaseTerminationHold() {
        guard let hold = heldTermination else { return }
        heldTermination = nil
        hold.end()
    }

    /// "Continue" and "Skip for now".
    func finish() {
        close()
    }

    public func windowWillClose(_ notification: Notification) {
        isClosing = true
        paneOpened = nil
        settingsEnded = nil
        sidecar.stop()
        guide.tearDown()
        promptGuide.dismiss()
        leave(center)
        releaseTerminationHold()
        let onClose = onClose
        self.onClose = nil
        if Self.current === self {
            // Let AppKit finish closing before the window and this controller go away.
            Task { @MainActor in
                if Self.current === self { Self.current = nil }
            }
        }
        onClose?()
    }
}

/// Holds off the app's automatic and sudden termination while a permissions
/// panel exists. `ProcessInfo` counts both, so each `begin` needs one `end`.
/// Not tied to the main actor: the `ProcessInfo` calls are thread-safe, and
/// `end` may run from the controller's deinit, which can run on any thread.
struct TerminationHold: Sendable {
    var begin: @Sendable () -> Void
    var end: @Sendable () -> Void

    /// Why automatic termination is off, as `ProcessInfo` records it.
    static let reason = "A permissions panel is open"

    static let live = TerminationHold(
        begin: {
            ProcessInfo.processInfo.disableAutomaticTermination(reason)
            ProcessInfo.processInfo.disableSuddenTermination()
        },
        end: {
            ProcessInfo.processInfo.enableSuddenTermination()
            ProcessInfo.processInfo.enableAutomaticTermination(reason)
        })
}

/// What the panel hosts: the step for one center. It takes the center's
/// identity, so moving the panel to another center builds new rows rather
/// than updating the old ones. That matters: a list starts its center's live
/// updates as it appears and ends them as it goes, so rows kept across the
/// move would keep polling the old center and never poll the new one.
struct PermissionsPanelContent: View {
    let appName: String
    let center: PermissionCenter
    let guide: DragGuideModel
    let onFinish: () -> Void

    var body: some View {
        // The list isn't capped here: the panel is as tall as everything in
        // it, up to what its screen has room for, and the list scrolls only
        // past that (`PanelSizing`).
        PermissionsOnboardingView(
            appName: appName, center: center, guide: guide, listMaxHeight: nil, onFinish: onFinish
        )
        .frame(width: PermissionsWindowController.width)
        // The panel's background is clear, so the view draws it.
        .background(Color(nsColor: .windowBackgroundColor))
        .id(ObjectIdentifier(center))
    }
}

/// How tall the panel is: as tall as its content, so nothing is cut off and
/// nothing scrolls, unless the content is taller than its screen has room
/// for. Then it is that tall and the list scrolls.
enum PanelSizing {
    /// Kept free of the panel on its screen, above and below together.
    static let screenMargin = GuideConstants.panelScreenMargin

    /// The most the panel may be on the screen that holds most of `frame`
    /// (or the first screen): the screen's visible height less the margin.
    /// Nil with no screen.
    static func maximumHeight(for frame: CGRect, in screens: [ScreenGeometry]) -> CGFloat? {
        guard let screen = DockGeometry.screen(for: frame, in: screens) else { return nil }
        return max(screen.visibleFrame.height - screenMargin, 0)
    }

    /// The height for content that wants `ideal`, at most `maximum`.
    static func height(fitting ideal: CGFloat, maximum: CGFloat?) -> CGFloat {
        guard let maximum else { return ideal }
        return min(ideal, maximum)
    }

    /// `frame` no taller than `maximum`, keeping its top edge where it was
    /// asked to be, so a panel that grows past its screen stays put at the top.
    static func fitted(_ frame: CGRect, maximum: CGFloat?) -> CGRect {
        let height = Self.height(fitting: frame.height, maximum: maximum)
        guard height != frame.height else { return frame }
        return CGRect(x: frame.minX, y: frame.maxY - height, width: frame.width, height: height)
    }
}

/// The permissions step's panel: titled and closable but with no title or
/// traffic lights showing, floating, on every Space, and never activating the
/// app. SwiftUI draws its background.
final class PermissionsPanel: NSPanel {
    /// The tallest the panel may be with `frame`; nil for no limit. Every
    /// frame it is given is kept within it: the hosted view asks for its
    /// whole height as the rows' statuses arrive, and past this the list
    /// scrolls instead.
    var maximumHeight: (_ frame: CGRect) -> CGFloat? = { _ in nil }

    // `dynamic`, so every call goes through the Objective-C runtime, including
    // the sidecar's `animator().setFrame(_:display:)`. Without it, Swift calls
    // this override directly (the class is final) with the animator proxy as
    // `self`, and reading `maximumHeight` off the proxy crashed the app
    // (EXC_BAD_ACCESS, live on macOS 27.2.1). Sent as a message, the proxy
    // takes it and animates, calling this on the real panel at each step.
    override dynamic func setFrame(_ frameRect: NSRect, display flag: Bool) {
        super.setFrame(PanelSizing.fitted(frameRect, maximum: maximumHeight(frameRect)), display: flag)
    }

    override dynamic func setFrame(_ frameRect: NSRect, display displayFlag: Bool, animate animateFlag: Bool) {
        super.setFrame(
            PanelSizing.fitted(frameRect, maximum: maximumHeight(frameRect)), display: displayFlag,
            animate: animateFlag)
    }

    init(width: CGFloat) {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: width, height: 480),
            styleMask: [.titled, .closable, .nonactivatingPanel, .fullSizeContentView],
            backing: .buffered,
            defer: true)
        title = "Grant System Permissions"
        titleVisibility = .hidden
        titlebarAppearsTransparent = true
        for button in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
            standardWindowButton(button)?.isHidden = true
        }
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = true
        isMovableByWindowBackground = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        isOpaque = false
        backgroundColor = .clear
        isReleasedWhenClosed = false
        isRestorable = false
    }
}

extension PermissionsPanel: DockablePanel {
    func sidecarMove(to frame: CGRect, by move: DockMove) {
        // Within the height limit before animating, so the animation heads
        // for the frame the panel ends at.
        let frame = PanelSizing.fitted(frame, maximum: maximumHeight(frame))
        guard move != .jump else {
            setFrame(frame, display: true)
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = move.duration
            context.timingFunction = CAMediaTimingFunction(name: move.timing)
            animator().setFrame(frame, display: true)
        }
    }

    func sidecarHide() {
        orderOut(nil)
    }

    func sidecarShow() {
        // Front without focus: System Settings stays the active app.
        orderFrontRegardless()
    }

    func sidecarDisplayLink(target: Any, selector: Selector) -> CADisplayLink? {
        displayLink(target: target, selector: selector)
    }
}
