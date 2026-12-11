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

/// While the person really drags the app's icon: lifts the permissions panel
/// above the spotlight, and keeps the spotlight's hole on the drop target,
/// 30 times a second, until the drag ends.
@MainActor
final class DropGuide {
    private weak var panel: (any DragLiftedPanel)?
    private let spotlight: any SpotlightPresenting
    private let environment: DropGuideEnvironment
    private(set) var isDragging = false
    /// The panel's level before the drag lifted it.
    private var restingLevel: NSWindow.Level?
    /// The hole as last shown, and on which screens; nil while none is.
    private(set) var hole: DropTarget?
    private var shownOn: [ScreenGeometry] = []
    private var pids: Set<pid_t> = []
    private var lookupInFlight = false
    private let lookups = DispatchQueue(label: "MacPermissions.DropGuide", qos: .userInteractive)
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

    /// The level a panel at `level` goes to while a drag runs.
    static func liftedLevel(_ level: NSWindow.Level) -> NSWindow.Level {
        NSWindow.Level(rawValue: level.rawValue + GuideConstants.dragLevelRaise)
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
        if environment.schedulesPolls {
            let timer = Timer(timeInterval: GuideConstants.dropTargetInterval, repeats: true) { [weak self] _ in
                Task { @MainActor [weak self] in self?.tick() }
            }
            // Common modes: a drag runs the main run loop in its event-tracking mode.
            RunLoop.main.add(timer, forMode: .common)
            self.timer = timer
        }
        tick()
    }

    /// The drag ended, dropped or cancelled: the spotlight goes and the panel
    /// goes back to its level. Safe to call when no drag runs.
    func dragEnded() {
        guard isDragging else { return }
        isDragging = false
        timer?.invalidate()
        timer = nil
        if hole != nil { spotlight.hide() }
        hole = nil
        shownOn = []
        if let panel, let restingLevel { panel.level = restingLevel }
        restingLevel = nil
    }

    /// One poll with `snapshot`, the window list read just now. The timer
    /// calls it; tests call it directly.
    func apply(snapshot: [WindowInfo]) {
        guard isDragging else { return }
        let screens = environment.screens()
        let target = DropTarget.find(
            in: snapshot, pids: pids, primaryHeight: screens.first?.frame.height ?? 0,
            openPanelLayer: environment.openPanelLayer,
            usesOpenPanel: GuideConstants.usesOpenPanel(environment.osVersion))
        guard target != hole || screens != shownOn else { return }
        if let target {
            spotlight.show(hole: target.frame, cornerRadius: target.cornerRadius, on: screens)
            shownOn = screens
        } else if hole != nil {
            spotlight.hide()
            shownOn = []
        }
        hole = target
    }

    /// Reads the window list off the main thread, then applies it here.
    private func tick() {
        guard environment.schedulesPolls, isDragging, !lookupInFlight else { return }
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
}

/// The drag section's state for the docked panel: which row it is for, whether
/// the Open panel is up, and the drop guide its icon drives.
@MainActor
final class DragGuideModel: ObservableObject {
    /// The section to show; nil when none.
    @Published private(set) var section: DragSectionState?
    /// The sidecar follows the Open panel "+" showed (macOS 27.3 and later).
    @Published private(set) var openPanelVisible = false
    let osVersion: OperatingSystemVersion
    let dropGuide: DropGuide
    private var subscriptions: Set<AnyCancellable> = []

    init(
        center: PermissionCenter, sidecar: Sidecar, dropGuide: DropGuide, osVersion: OperatingSystemVersion,
        localAppURL: URL = Bundle.main.bundleURL
    ) {
        self.dropGuide = dropGuide
        self.osVersion = osVersion
        let requirements = center.requirements
        // Both publish on the main actor.
        center.$statuses.combineLatest(center.$lastOpenedPane)
            .map { statuses, lastOpened in
                DragSection.state(
                    requirements: requirements, statuses: statuses, lastOpened: lastOpened, localAppURL: localAppURL)
            }
            .removeDuplicates()
            .sink { [weak self] section in
                MainActor.assumeIsolated { self?.show(section) }
            }
            .store(in: &subscriptions)
        sidecar.$target
            .map { $0 == .openPanel }
            .removeDuplicates()
            .sink { [weak self] visible in
                MainActor.assumeIsolated { self?.openPanelVisible = visible }
            }
            .store(in: &subscriptions)
    }

    func dragBegan() { dropGuide.dragBegan() }
    func dragEnded() { dropGuide.dragEnded() }

    /// The panel is closing: end any drag guidance and stop listening.
    func tearDown() {
        dropGuide.dragEnded()
        subscriptions.removeAll()
    }

    private func show(_ section: DragSectionState?) {
        // The row turned on, or another pane opened: no drag to guide any more.
        if section?.rowID != self.section?.rowID || section == nil { dropGuide.dragEnded() }
        self.section = section
    }
}
