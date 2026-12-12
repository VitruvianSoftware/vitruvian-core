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
import Foundation

/// Where the person drops the app's icon, in Cocoa coordinates.
struct DropTarget: Sendable, Equatable {
    var frame: CGRect
    var cornerRadius: CGFloat

    /// The drop target in one window-list snapshot. Before macOS 27.3, the list
    /// in System Settings' main window: its frame without the sidebar and
    /// toolbar, inset. From 27.3, the Open panel "+" shows. Nil when it isn't on screen.
    static func find(
        in windows: [WindowInfo], pids: Set<pid_t>, primaryHeight: CGFloat, openPanelLayer: Int,
        usesOpenPanel: Bool
    ) -> DropTarget? {
        let onScreen = windows.filter(\.isOnScreen)
        if usesOpenPanel {
            guard let panel = SettingsWindowLocator.find(in: onScreen, pids: pids, layer: openPanelLayer) else {
                return nil
            }
            return DropTarget(
                frame: SettingsWindowLocator.cocoaFrame(panel.bounds, primaryHeight: primaryHeight),
                cornerRadius: GuideConstants.openPanelHoleCornerRadius)
        }
        let main = SettingsWindowLocator.mainLayer
        guard let settings = SettingsWindowLocator.find(in: onScreen, pids: pids, layer: main) else { return nil }
        // Worked out in Quartz coordinates, where the toolbar is at the top (low y).
        let list = Coverage.contentArea(of: settings.bounds)
        guard !list.isNull else { return nil }
        return DropTarget(
            frame: SettingsWindowLocator.cocoaFrame(list, primaryHeight: primaryHeight),
            cornerRadius: GuideConstants.listHoleCornerRadius)
    }
}

/// The window raised above the spotlight while a drag runs. `PermissionsPanel` in the app; a fake in tests.
@MainActor
protocol DragLiftedPanel: AnyObject {
    var level: NSWindow.Level { get set }
}

extension PermissionsPanel: DragLiftedPanel {}

/// Everything the drop guide reads from the system. Tests replace it.
struct DropGuideEnvironment {
    var windows: any WindowListSource = LiveWindowListSource()
    var settingsPIDs: @MainActor () -> Set<pid_t> = { SettingsWindowLocator.runningSettingsPIDs() }
    var screens: @MainActor () -> [ScreenGeometry] = {
        NSScreen.screens.map { ScreenGeometry(frame: $0.frame, visibleFrame: $0.visibleFrame) }
    }
    var openPanelLayer: Int = SettingsWindowLocator.openPanelLayer
    var osVersion: OperatingSystemVersion = ProcessInfo.processInfo.operatingSystemVersion
    /// Whether the guide runs its own timer. Tests turn it off and feed
    /// `DropGuide.apply(snapshot:)` by hand.
    var schedulesPolls = true

    static var live: DropGuideEnvironment { DropGuideEnvironment() }
}

/// Looks for the drop target, and while the person really drags the app's
/// icon, lifts the permissions panel above the spotlight and keeps the
/// spotlight's hole on the target until the drag ends.
///
/// One lookup serves every job: from macOS 27.3, while the steps show
/// (`startWatching`), it also says whether the Open panel is up, so the steps
/// follow the screen whether or not the panel is docked. While the ghost drag
/// wants somewhere to fly to (`startTracking`), it finds the drop target on any version.
@MainActor
final class DropGuide: ObservableObject {
    /// The Open panel "+" shows is on screen (macOS 27.3 and later).
    @Published private(set) var openPanelVisible = false
    /// The icon was dropped into the Open panel that is up now.
    @Published private(set) var droppedIntoOpenPanel = false
    private(set) var isDragging = false
    private(set) var isWatching = false
    /// Looking for the drop target for the ghost drag.
    private(set) var isTracking = false
    /// The drop target as last found; nil when none was.
    private(set) var target: DropTarget?
    /// Sends `target` each time it changes, after it is stored. Not
    /// `@Published`: that sends before the store, so a subscriber that makes
    /// the guide forget the target would have its nil overwritten by the
    /// value being stored.
    let targetChanges = PassthroughSubject<DropTarget?, Never>()
    /// Runs after every poll while it looks, so the ghost can check whether the icon moved.
    var onPoll: (@MainActor () -> Void)?
    /// The hole as last shown; nil while none is.
    private(set) var hole: DropTarget?
    private weak var panel: (any DragLiftedPanel)?
    private let spotlight: any SpotlightPresenting
    private let environment: DropGuideEnvironment
    /// The panel's level before the drag lifted it.
    private var restingLevel: NSWindow.Level?
    private var shownOn: [ScreenGeometry] = []
    private var pids: Set<pid_t> = []
    private var lookupInFlight = false
    private let lookups = DispatchQueue(label: "MacPermissions.DropGuide", qos: .userInteractive)
    private var timerInterval: TimeInterval?
    // Read in deinit to tear down; otherwise only on the main actor.
    nonisolated(unsafe) private var timer: Timer?

    init(panel: any DragLiftedPanel, spotlight: any SpotlightPresenting, environment: DropGuideEnvironment = .live) {
        self.panel = panel
        self.spotlight = spotlight
        self.environment = environment
    }

    deinit {
        timer?.invalidate()
    }

    var usesOpenPanel: Bool { GuideConstants.usesOpenPanel(environment.osVersion) }

    /// How often it looks now: fast during a drag, slower while only watching
    /// for the Open panel; nil when it doesn't look at all.
    var pollInterval: TimeInterval? {
        if isDragging { return GuideConstants.dropTargetInterval }
        guard isWatching || isTracking else { return nil }
        // System Settings isn't running: nothing to find soon, so look less often.
        if target == nil, pids.isEmpty { return GuideConstants.idleLookupInterval }
        return GuideConstants.openPanelWatchInterval
    }

    /// Whether anything needs the drop target looked for.
    private var isLooking: Bool { isDragging || isWatching || isTracking }

    /// The level a panel at `level` goes to while a drag runs.
    static func liftedLevel(_ level: NSWindow.Level) -> NSWindow.Level {
        NSWindow.Level(rawValue: level.rawValue + GuideConstants.dragLevelRaise)
    }

    /// Starts looking for the Open panel, for the steps. Only from macOS 27.3:
    /// before it there is no Open panel and no steps.
    func startWatching() {
        guard usesOpenPanel, !isWatching else { return }
        isWatching = true
        pids = environment.settingsPIDs()
        synchronize()
        tick()
    }

    /// Stops looking, unless a drag runs; the steps go back to the start.
    func stopWatching() {
        guard isWatching else { return }
        isWatching = false
        if !isLooking { forget() }
        synchronize()
    }

    /// Starts looking for the drop target for the ghost drag, on any macOS version.
    func startTracking() {
        guard !isTracking else { return }
        isTracking = true
        pids = environment.settingsPIDs()
        synchronize()
        tick()
    }

    /// Stops looking for the ghost drag; what was seen is forgotten unless something else still looks.
    func stopTracking() {
        guard isTracking else { return }
        isTracking = false
        if !isLooking { forget() }
        synchronize()
    }

    /// A real drag of the icon started.
    func dragBegan() {
        guard !isDragging else { return }
        isDragging = true
        if let panel {
            restingLevel = panel.level
            panel.level = Self.liftedLevel(panel.level)
        }
        pids = environment.settingsPIDs()
        // A target already found gets its hole now, not a poll later.
        if let target { showHole(target, on: environment.screens()) }
        synchronize()
        tick()
    }

    /// The drag ended: the spotlight goes and the panel goes back to its
    /// level. `dropped` says whether the drop was taken; taken by the Open
    /// panel, the next step is Add. Safe to call when no drag runs.
    func dragEnded(dropped: Bool = false) {
        guard isDragging else { return }
        isDragging = false
        if dropped, usesOpenPanel, hole != nil { droppedIntoOpenPanel = true }
        if hole != nil { spotlight.hide() }
        hole = nil
        shownOn = []
        if let panel, let restingLevel { panel.level = restingLevel }
        restingLevel = nil
        if !isLooking { forget() }
        synchronize()
    }

    /// One poll with `snapshot`, the window list read just now. The timer
    /// calls it; tests call it directly.
    func apply(snapshot: [WindowInfo]) {
        guard isLooking else { return }
        // System Settings may still have been launching when the guide started.
        if pids.isEmpty { pids = environment.settingsPIDs() }
        let screens = environment.screens()
        let found = DropTarget.find(
            in: snapshot, pids: pids, primaryHeight: screens.first?.frame.height ?? 0,
            openPanelLayer: environment.openPanelLayer, usesOpenPanel: usesOpenPanel)
        // Nothing found: System Settings may have quit, or be starting. Read
        // its process ids again, so the lookups back off or speed up to match.
        if found == nil, !isDragging { pids = environment.settingsPIDs() }
        defer { finishPoll(found) }
        let visible = usesOpenPanel && found != nil
        if openPanelVisible != visible { openPanelVisible = visible }
        // A new Open panel starts over: nothing has been dropped into it.
        if !visible, droppedIntoOpenPanel { droppedIntoOpenPanel = false }
        guard isDragging, found != hole || screens != shownOn else { return }
        if let found {
            showHole(found, on: screens)
        } else if hole != nil {
            spotlight.hide()
            hole = nil
            shownOn = []
        }
    }

    /// The end of a poll. The target is stored last, and published once it is
    /// stored: what its subscribers do (the ghost may stop, and the guide may
    /// forget the target) comes after everything else this poll did.
    private func finishPoll(_ found: DropTarget?) {
        setTarget(found)
        if isLooking { onPoll?() }
        synchronize()
    }

    private func setTarget(_ newValue: DropTarget?) {
        guard target != newValue else { return }
        target = newValue
        targetChanges.send(newValue)
    }

    private func showHole(_ target: DropTarget, on screens: [ScreenGeometry]) {
        spotlight.show(hole: target.frame, cornerRadius: target.cornerRadius, on: screens)
        hole = target
        shownOn = screens
    }

    /// Nothing is watched or dragged any more: forget what was seen.
    private func forget() {
        setTarget(nil)
        if openPanelVisible { openPanelVisible = false }
        if droppedIntoOpenPanel { droppedIntoOpenPanel = false }
    }

    /// Reads the window list off the main thread, then applies it here.
    private func tick() {
        guard environment.schedulesPolls, isLooking, !lookupInFlight else { return }
        lookupInFlight = true
        let source = environment.windows
        lookups.async { [weak self] in
            let snapshot = source.snapshot()
            Task { @MainActor in self?.receive(snapshot) }
        }
    }

    private func receive(_ snapshot: [WindowInfo]) {
        lookupInFlight = false
        apply(snapshot: snapshot)
    }

    /// Sets the timer to match `pollInterval`.
    private func synchronize() {
        guard environment.schedulesPolls, pollInterval != timerInterval else { return }
        timer?.invalidate()
        timer = nil
        timerInterval = pollInterval
        guard let interval = pollInterval else { return }
        let timer = Timer(timeInterval: interval, repeats: true) { [weak self] _ in
            Task { @MainActor [weak self] in self?.tick() }
        }
        // Common modes: a drag runs the main run loop in its event-tracking mode.
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }
}

/// The drag section's state for the docked panel: which row it is for, where
/// the steps are, the drop guide its icon drives, and the ghost drag that
/// shows where to drop it.
@MainActor
final class DragGuideModel: ObservableObject {
    /// The section to show; nil when none.
    @Published private(set) var section: DragSectionState?
    /// The Open panel "+" shows is on screen, as the drop guide's lookup finds
    /// it, whether or not the panel is docked beside it.
    @Published private(set) var openPanelVisible = false
    /// The icon went into the Open panel that is up: the next step is Add.
    @Published private(set) var droppedIntoOpenPanel = false
    let osVersion: OperatingSystemVersion
    let dropGuide: DropGuide
    let ghost: GhostDragGuide
    private let localAppURL: URL
    private var subscriptions: Set<AnyCancellable> = []
    /// The center's statuses and the pane its row opened last, which pick
    /// the section. Kept apart so the panel can point it at another center.
    private var rows: AnyCancellable?

    init(
        center: PermissionCenter, dropGuide: DropGuide, ghost: GhostDragGuide, osVersion: OperatingSystemVersion,
        localAppURL: URL = Bundle.main.bundleURL
    ) {
        self.dropGuide = dropGuide
        self.ghost = ghost
        self.osVersion = osVersion
        self.localAppURL = localAppURL
        // The ghost needs somewhere to fly to: the drop guide finds it.
        ghost.onWantsTarget = { [weak dropGuide] wants in
            if wants { dropGuide?.startTracking() } else { dropGuide?.stopTracking() }
        }
        dropGuide.targetChanges
            .sink { [weak ghost] target in
                MainActor.assumeIsolated { ghost?.targetChanged(target) }
            }
            .store(in: &subscriptions)
        // Each poll, look again where the icon is: SwiftUI can move it by
        // moving a view above it, which the icon's own view doesn't hear about.
        dropGuide.onPoll = { [weak ghost] in ghost?.recheck() }
        // All of these publish on the main actor.
        dropGuide.$openPanelVisible
            .removeDuplicates()
            .sink { [weak self] visible in
                MainActor.assumeIsolated { self?.openPanelVisible = visible }
            }
            .store(in: &subscriptions)
        dropGuide.$droppedIntoOpenPanel
            .removeDuplicates()
            .sink { [weak self] dropped in
                MainActor.assumeIsolated { self?.droppedIntoOpenPanel = dropped }
            }
            .store(in: &subscriptions)
        follow(center)
    }

    /// Picks the section from `center`'s rows from now on, starting with
    /// what they say now. The panel calls it again when its host replaces
    /// the center: the old center's rows no longer count.
    func follow(_ center: PermissionCenter) {
        let requirements = center.requirements
        let localAppURL = localAppURL
        rows = center.$statuses.combineLatest(center.$lastOpenedPane)
            .map { statuses, lastOpened in
                DragSection.state(
                    requirements: requirements, statuses: statuses, lastOpened: lastOpened, localAppURL: localAppURL)
            }
            .removeDuplicates()
            .sink { [weak self] section in
                MainActor.assumeIsolated { self?.show(section) }
            }
    }

    /// A real drag began: the spotlight takes over from the ghost. The drop
    /// guide goes first, so the target the ghost was tracking is lit at once.
    func dragBegan() {
        dropGuide.dragBegan()
        ghost.dragBegan()
    }

    /// The real drag ended. If the row isn't on by then, the ghost comes back
    /// a little later (`GhostDragGuide.dragEnded`).
    func dragEnded(dropped: Bool = false) {
        dropGuide.dragEnded(dropped: dropped)
        ghost.dragEnded()
    }

    /// The panel is closing: end any drag guidance and stop looking.
    func tearDown() {
        ghost.tearDown()
        dropGuide.onPoll = nil
        dropGuide.stopTracking()
        dropGuide.dragEnded()
        dropGuide.stopWatching()
        subscriptions.removeAll()
        rows = nil
    }

    private func show(_ section: DragSectionState?) {
        // The row turned on or another pane opened: no drag to guide any more.
        // Every row that isn't on offers the icon, `denied` included: macOS
        // says "denied" for apps that aren't in the list, so the status alone
        // never means there is nothing to drag in.
        if section?.rowID != self.section?.rowID { dropGuide.dragEnded() }
        self.section = section
        if section != nil {
            dropGuide.startWatching()
        } else {
            dropGuide.stopWatching()
        }
        ghost.show(section)
    }
}
