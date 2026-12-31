// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import Combine
import IOKit.ps
import SwiftUI
import VitruvianAtriumCore
import VitruvianAtriumDesign

package struct NotchNotice: Equatable {
    package let event: NotchEvent
    package let title: String
    package let detail: String
    package let symbol: String
    package var accessibilityDetail: String? = nil
    package var level: Double? = nil
    package var notification: NotchNotificationContent? = nil
    package var notificationID: UUID? = nil
    /// The agent an AI notice is about, which tints its mark.
    package var agent: AgentProvider? = nil
    /// With the companion on, it takes the symbol's place in the notice and
    /// plays this, so the notice itself is its reaction.
    package var mascot: NotchMascotReaction? = nil
    /// A banner that replaces one still on screen keeps at least its wings,
    /// so a burst of messages does not resize the island with each one.
    package var minimumWings = NotchNoticeWings.zero

    package enum ClickTarget: Hashable {
        case event(NotchEvent, title: String, detail: String?)
        case notification(UUID)
    }

    /// A new reading can keep the same action. Each mirrored message has its own.
    package var clickTarget: ClickTarget {
        if let notificationID { return .notification(notificationID) }
        return .event(event, title: title, detail: level == nil ? detail : nil)
    }

    /// Each side as wide as what it shows, so neither ends in a band of
    /// empty black: the island reaches further toward its wider side.
    package var preferredWings: NotchNoticeWings { preferredWings(wrapsMessage: false) }

    /// The sides this notice takes beside a camera, as its strip draws them.
    package func wings(in geometry: NotchGeometry) -> NotchNoticeWings {
        geometry.noticeWings(preferredWings(
            wrapsMessage: NotchNotificationBannerLayout.messageLines(stripHeight: geometry.stripHeight) > 1))
    }

    package func preferredWings(wrapsMessage: Bool) -> NotchNoticeWings {
        if let notification {
            let fitted = NotchNotificationBannerLayout.wings(for: notification, wrapsMessage: wrapsMessage)
            return NotchNoticeWings(leading: max(minimumWings.leading, fitted.leading),
                                    trailing: max(minimumWings.trailing, fitted.trailing))
        }
        let font = NotchNoticeLayout.font
        func measured(_ text: String) -> CGFloat { (text as NSString).size(withAttributes: [.font: font]).width }
        let leading = measured(level == nil ? title : detail)
        // A level's wings are as wide as its mark and its widest reading, so
        // the island holds still as the value gains or loses a digit; the
        // meter takes the same width on the other side.
        if level != nil, event != .accessory {
            let wing = ceil(NotchNoticeLayout.levelInset + NotchNoticeLayout.symbolWidth + NotchNoticeLayout.spacing + max(leading, measured("100%")))
            return NotchNoticeWings(leading: wing, trailing: wing)
        }
        // Long accessory names still use bounded truncation.
        let maximum: CGFloat = event == .accessory && level == nil ? 160 : 240
        let symbol = NotchNoticeLayout.symbolWidth + NotchNoticeLayout.spacing
        func fitted(_ content: CGFloat) -> CGFloat {
            min(maximum, max(NotchNoticeLayout.minimumWing, ceil(content) + NotchNoticeLayout.inset + cameraGap))
        }
        // An empty title leaves the mark alone, without the space after it.
        let mark = fitted(leading > 0 ? leading + symbol : NotchNoticeLayout.symbolWidth)
        guard level == nil else { return NotchNoticeWings(leading: mark, trailing: mark) }
        return NotchNoticeWings(leading: mark, trailing: fitted((detail as NSString).size(withAttributes: [.font: font]).width))
    }

    /// The wider side, for what still takes one width for both.
    package var preferredWingWidth: CGFloat { preferredWings.widest }

    /// Two lines of text sit at the island's two ends, each as far from its
    /// curved edge, so a short one leaves its spare room beside the camera
    /// rather than at one end. Levels and banners keep their own layout.
    package var readsFromEnds: Bool { level == nil && notification == nil }

    /// Room text keeps from the camera; battery labels need breathing room
    /// at both the curved edge and the camera.
    package var cameraGap: CGFloat { event == .battery ? 16 : readsFromEnds ? 6 : 0 }

    package var accessibilityText: String {
        notification?.accessibilityText ?? [title, accessibilityDetail ?? detail].filter { !$0.isEmpty }.joined(separator: ", ")
    }

    /// Room a closed notice keeps inside its curved ends, which a side as
    /// narrow as its content still clears; only a display too narrow for a
    /// side's content takes some of it.
    package func inset(wing: CGFloat) -> CGFloat {
        level != nil && event != .accessory ? NotchNoticeLayout.levelInset
            : min(NotchNotificationBannerLayout.inset, wing / 2)
    }

    /// Where the companion stands in this notice, as an offset of its centre
    /// from the camera's: at the leading end, past the inset, since a notice
    /// that carries it reads from the ends.
    package func mascotOffset(in geometry: NotchGeometry) -> CGFloat {
        let wing = wings(in: geometry).leading
        return -(geometry.noticeCameraGap / 2 + wing) + inset(wing: wing) + NotchMascotSupport.noticeSize / 2
    }

    package func previewContentHeight(width: CGFloat) -> CGFloat {
        guard let notification else { return 0 }
        return NotchNotificationPreviewLayout.contentHeight(for: notification, width: width)
    }

    // Spelled out because a memberwise initializer never leaves its module.
    package init(event: NotchEvent, title: String, detail: String, symbol: String, accessibilityDetail: String? = nil, level: Double? = nil, notification: NotchNotificationContent? = nil, notificationID: UUID? = nil, agent: AgentProvider? = nil, mascot: NotchMascotReaction? = nil, minimumWings: NotchNoticeWings = .zero) {
        self.event = event
        self.title = title
        self.detail = detail
        self.symbol = symbol
        self.accessibilityDetail = accessibilityDetail
        self.level = level
        self.notification = notification
        self.notificationID = notificationID
        self.agent = agent
        self.mascot = mascot
        self.minimumWings = minimumWings
    }
}

/// Owns presentation only. Clipboard, files, captures, audio and metrics keep
/// their original owners, gates and privacy rules.
@MainActor
package final class NotchService: ObservableObject {
    /// What the island reads from outside itself. The app passes `.system`.
    package struct Environment {
        /// The preferences the island follows.
        package var defaults: UserDefaults
        /// Builds the window that draws the island, at its geometry and size.
        package var makeHost: @MainActor (NotchService, NotchGeometry, CGSize) -> any NotchIslandHost
        /// Builds the window that draws a copy of the closed island on another display.
        package var makeMirror: @MainActor (NotchService, NotchMirrorModel, NotchGeometry, CGSize) -> any NotchMirrorHost
        /// Where the pointer is, in screen coordinates.
        package var pointer: @MainActor () -> CGPoint
        /// The Reduce Motion accessibility setting.
        package var reducesMotion: @MainActor () -> Bool
        /// Runs work on the main queue after a delay, in seconds.
        package var schedule: @MainActor (TimeInterval, DispatchWorkItem) -> Void
        /// The services the island reads, starts, stops and asks to act.
        package var services: any NotchIslandServices
        /// The displays, the main one first.
        package var displays: @MainActor () -> [NotchDisplayInfo]
        /// Each display has its own Spaces and its own menu bar.
        package var separateSpaces: @MainActor () -> Bool
        /// The menu bar's thickness, as the status bar reports it.
        package var statusBarThickness: @MainActor () -> CGFloat
        /// The Mac has a battery of its own, whose charge the island can show.
        package var hasBattery: @MainActor () -> Bool
        /// What a tool's status mark on the closed island says now, or nil
        /// when the wing shows none. The island's button says it too.
        package var restingStatus: @MainActor () -> String?
        /// Fires when `restingStatus` may have changed.
        package var restingStatusChanges: AnyPublisher<Void, Never>
        /// Fires when a tool's island page may have opened, closed, been
        /// shown, hidden, or gone with its tool.
        package var islandPanelChanges: AnyPublisher<Void, Never>
        /// The environments of the island's own parts.
        package var parts: Parts

        /// The environments the island hands its own parts, and where it
        /// hears from the app, the workspace and the session.
        package struct Parts {
            package var movement: @MainActor (_ events: NSEvent.EventTypeMask, _ inOtherApps: Bool)
                -> NotchMovementWatch.Environment
            package var events: @MainActor () -> NotchEventBindings.Sources
            package var volume: NotchVolumeFeedback.Output
            package var inputSource: NotchInputSourceFeedback.Source
            package var menuSpace: NotchMenuSpaceReader.Environment
            package var pointerFollower: NotchPointerFollower.Environment
            package var screenRefresh: NotchScreenRefresh.Environment
            package var fullscreen: NotchFullscreenVisibility.Environment
            package var screenEdges: @MainActor (_ islandWindow: @escaping () -> NSWindow?) -> NotchScreenEdgeClicks.Environment
            package var fileDrop: @MainActor (_ shelfAccept: @escaping (NSPasteboard) -> Bool) -> NotchFileDrop.Environment
            /// The clicks and keys the open island hears.
            package var openEvents: NotchOpenEvents
            /// Which of these displays are in full screen now, a Space's or
            /// an app's own.
            package var fullscreenDisplays: @MainActor ([CGDirectDisplayID]) -> Set<CGDirectDisplayID>
            /// The part of those that show a full-screen Space, which slides
            /// the screen itself.
            package var fullscreenSpaceDisplays: @MainActor ([CGDirectDisplayID]) -> Set<CGDirectDisplayID>
            /// The app's own notifications: menus, windows, screens and preferences.
            package var notifications: NotificationCenter
            /// The workspace's: Spaces, the app in front and accessibility.
            package var workspaceNotifications: NotificationCenter
            /// The session's, which the system posts to every process.
            package var sessionNotifications: NotificationCenter
            /// The session as the system reports it now.
            package var currentSession: @MainActor () -> NotchSessionState
            /// The global key that opens and closes the island.
            package var makeHotkey: @MainActor () -> ToolHotkey
            /// The displays the frontmost app covers with a full screen of its
            /// own, outside a full-screen Space, as a game draws one.
            package var appFullscreenDisplays: @MainActor () -> Set<CGDirectDisplayID>
            /// Runs `tick` once a second until the returned stop runs.
            package var appFullscreenTicks: @MainActor (_ tick: @escaping @MainActor () -> Void) -> () -> Void

            package init(movement: @escaping @MainActor (NSEvent.EventTypeMask, Bool) -> NotchMovementWatch.Environment,
                         events: @escaping @MainActor () -> NotchEventBindings.Sources,
                         volume: NotchVolumeFeedback.Output, inputSource: NotchInputSourceFeedback.Source,
                         menuSpace: NotchMenuSpaceReader.Environment,
                         pointerFollower: NotchPointerFollower.Environment,
                         screenRefresh: NotchScreenRefresh.Environment,
                         fullscreen: NotchFullscreenVisibility.Environment,
                         screenEdges: @escaping @MainActor (@escaping () -> NSWindow?) -> NotchScreenEdgeClicks.Environment,
                         fileDrop: @escaping @MainActor (@escaping (NSPasteboard) -> Bool) -> NotchFileDrop.Environment,
                         openEvents: NotchOpenEvents,
                         fullscreenDisplays: @escaping @MainActor ([CGDirectDisplayID]) -> Set<CGDirectDisplayID>,
                         fullscreenSpaceDisplays: @escaping @MainActor ([CGDirectDisplayID])
                             -> Set<CGDirectDisplayID> = { _ in [] },
                         notifications: NotificationCenter, workspaceNotifications: NotificationCenter,
                         sessionNotifications: NotificationCenter,
                         currentSession: @escaping @MainActor () -> NotchSessionState,
                         makeHotkey: @escaping @MainActor () -> ToolHotkey = { QuickToolHotkey(id: 81) },
                         appFullscreenDisplays: @escaping @MainActor () -> Set<CGDirectDisplayID> = { [] },
                         appFullscreenTicks: @escaping @MainActor (@escaping @MainActor () -> Void) -> () -> Void
                             = { _ in {} }) {
                self.movement = movement
                self.events = events
                self.volume = volume
                self.inputSource = inputSource
                self.menuSpace = menuSpace
                self.pointerFollower = pointerFollower
                self.screenRefresh = screenRefresh
                self.fullscreen = fullscreen
                self.screenEdges = screenEdges
                self.fileDrop = fileDrop
                self.openEvents = openEvents
                self.fullscreenDisplays = fullscreenDisplays
                self.fullscreenSpaceDisplays = fullscreenSpaceDisplays
                self.notifications = notifications
                self.workspaceNotifications = workspaceNotifications
                self.sessionNotifications = sessionNotifications
                self.currentSession = currentSession
                self.makeHotkey = makeHotkey
                self.appFullscreenDisplays = appFullscreenDisplays
                self.appFullscreenTicks = appFullscreenTicks
            }

            @MainActor package static var system: Parts {
                Parts(movement: { NotchMovementWatch.Environment.system(matching: $0, inOtherApps: $1) },
                      events: { NotchEventBindings.Sources.system() },
                      volume: .system, inputSource: .system, menuSpace: .system, pointerFollower: .system,
                      screenRefresh: .system, fullscreen: .system,
                      screenEdges: { NotchScreenEdgeClicks.Environment.system(islandWindow: $0) },
                      fileDrop: { NotchFileDrop.Environment.system(shelfAccept: $0) },
                      openEvents: .system,
                      fullscreenDisplays: { ids in
                          // A game's own full screen leaves the desktop Space in place.
                          let covered = NotchAppFullscreen.coveredDisplays()
                          guard let topology = SpaceWindowBridge.topology() else { return Set(ids).intersection(covered) }
                          let separate = NSScreen.screensHaveSeparateSpaces
                          return Set(ids.filter {
                              topology.isFullscreen(on: $0, separateSpaces: separate) || covered.contains($0)
                          })
                      },
                      fullscreenSpaceDisplays: { ids in
                          guard let topology = SpaceWindowBridge.topology() else { return [] }
                          let separate = NSScreen.screensHaveSeparateSpaces
                          return Set(ids.filter { topology.isFullscreen(on: $0, separateSpaces: separate) })
                      },
                      notifications: .default, workspaceNotifications: NSWorkspace.shared.notificationCenter,
                      sessionNotifications: DistributedNotificationCenter.default(),
                      currentSession: { NotchSessionTracker.current() },
                      appFullscreenDisplays: { NotchAppFullscreen.coveredDisplays() },
                      appFullscreenTicks: { tick in
                          // Added to the main run loop, so it fires on the main thread.
                          nonisolated(unsafe) let tick = tick
                          let timer = Timer(timeInterval: 1, repeats: true) { _ in MainActor.assumeIsolated { tick() } }
                          timer.tolerance = 0.3
                          RunLoop.main.add(timer, forMode: .common)
                          return { timer.invalidate() }
                      })
            }
        }

        package init(defaults: UserDefaults,
                     makeHost: @escaping @MainActor (NotchService, NotchGeometry, CGSize) -> any NotchIslandHost,
                     makeMirror: @escaping @MainActor (NotchService, NotchMirrorModel, NotchGeometry, CGSize)
                         -> any NotchMirrorHost,
                     pointer: @escaping @MainActor () -> CGPoint,
                     reducesMotion: @escaping @MainActor () -> Bool,
                     schedule: @escaping @MainActor (TimeInterval, DispatchWorkItem) -> Void,
                     services: any NotchIslandServices,
                     displays: @escaping @MainActor () -> [NotchDisplayInfo],
                     separateSpaces: @escaping @MainActor () -> Bool,
                     statusBarThickness: @escaping @MainActor () -> CGFloat,
                     hasBattery: @escaping @MainActor () -> Bool,
                     restingStatus: @escaping @MainActor () -> String? = { nil },
                     restingStatusChanges: AnyPublisher<Void, Never> = Empty().eraseToAnyPublisher(),
                     islandPanelChanges: AnyPublisher<Void, Never> = Empty().eraseToAnyPublisher(),
                     parts: Parts) {
            self.defaults = defaults
            self.makeHost = makeHost
            self.makeMirror = makeMirror
            self.pointer = pointer
            self.reducesMotion = reducesMotion
            self.schedule = schedule
            self.services = services
            self.displays = displays
            self.separateSpaces = separateSpaces
            self.statusBarThickness = statusBarThickness
            self.hasBattery = hasBattery
            self.restingStatus = restingStatus
            self.restingStatusChanges = restingStatusChanges
            self.islandPanelChanges = islandPanelChanges
            self.parts = parts
        }

        @MainActor package static var system: Environment {
            Environment(
                defaults: .standard,
                makeHost: { island, geometry, size in
                    NotchWindowHost(content: ServiceViews.factory.notch(island), geometry: geometry, size: size,
                                    background: { ServiceViews.factory.notchBackground($0) },
                                    quickAccess: { ServiceViews.factory.notchQuickAccess(island, motion: $0, backdrop: $1) })
                },
                makeMirror: { island, model, geometry, size in
                    let host = NotchWindowHost(content: ServiceViews.factory.notchMirror(island, mirror: model),
                                               geometry: geometry, size: size,
                                               background: { ServiceViews.factory.notchBackground($0) })
                    host.panel.title = FeatureStrings.notch(L10n.shared.language).title
                    return host
                },
                pointer: { NSEvent.mouseLocation },
                reducesMotion: { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion },
                schedule: { DispatchQueue.main.asyncAfter(deadline: .now() + $0, execute: $1) },
                services: SystemNotchIslandServices(),
                displays: { NSScreen.screens.map { NotchDisplayInfo(screen: $0) } },
                separateSpaces: { NSScreen.screensHaveSeparateSpaces },
                statusBarThickness: { NSStatusBar.system.thickness },
                hasBattery: { PowerSampler.hasInternalBattery },
                restingStatus: { RestingStatus.saidNow(language: L10n.shared.language) },
                restingStatusChanges: RestingStatus.saidChanges,
                islandPanelChanges: ToolPanelHost.shared.$island.dropFirst().map { _ in () }
                    .merge(with: ToolRegistry.shared.$revision.dropFirst().map { _ in () })
                    .eraseToAnyPublisher(),
                parts: .system)
        }
    }

    package static let shared = NotchService(environment: .system)
    /// The services that follow the island. The composition root
    /// (`main.swift`) fills this in before the app runs, so the island names
    /// none of them.
    package static var collaborators = NotchCollaborators()
    nonisolated package static let fullscreenVisibilityDidChange = Notification.Name("NotchFullscreenVisibilityDidChange")

    @Published package private(set) var geometry = NotchGeometry(
        screen: CGRect(x: 0, y: 0, width: 1440, height: 900), safeAreaTop: 0, cameraWidth: 0)
    @Published package private(set) var expanded = false
    @Published package private(set) var showsKeyboardFocus = false
    /// True when macOS refused the island's own shortcut, so Settings can say so.
    @Published package private(set) var shortcutRegistrationFailed = false
    private let hotkey: ToolHotkey
    @Published package private(set) var peeking = false
    @Published package private(set) var dragPlaceholder = false
    /// The media card open in the island, which takes file drags itself.
    package weak var directMediaDropWorkspace: MediaWorkspaceSelection?
    /// A drag onto the island offers the shelf and the media tools.
    package var choosingFileDropDestination: Bool {
        fileDrop.choosingDestination
    }
    /// The pointer is over the media tools' destination.
    package var targetsMediaDrop: Bool {
        fileDrop.targetsMedia
    }
    @Published package private(set) var selectedMetric: MetricDetailKind?
    /// The capture controls the island hosts (`NotchCaptureControlsState`).
    @Published package private(set) var captureState = NotchCaptureControlsState()
    package var captureControls: ScreenCaptureSelectionOptions? { captureState.options }
    package var captureControlsCollapsed: Bool { captureState.collapsed }
    package var captureSelectionInProgress: Bool { captureState.selectionInProgress }
    @Published package var pinned = false
    @Published package var agentTab: NotchAgentTab = .chat
    /// A tool switched on is in the Agents slot: the Agents page's Chat tab
    /// is its place. With none, the page is its telemetry alone, whatever
    /// tab was chosen.
    package static func hasAgentsSlotTool() -> Bool {
        !ExternalToolStore.shared.slotTools(.agents).isEmpty
    }
    /// A tool in the Agents page's slot asked for it (`ui/dock`): the
    /// island opens on the Agents page's Chat tab, where the tool draws.
    package func dockAgentsSlot() {
        agentTab = .chat
        open(.agents)
    }
    @Published package private(set) var selected: NotchModule = .controls { didSet { syncCurrentSection() } }
    @Published package private(set) var showingAppPanel = false
    @Published package private(set) var showingSections = false
    /// Explore shows its sections to move, hide and show, in place of the
    /// gallery. Only Explore has it: leaving Explore or closing the island
    /// ends it.
    @Published package var editingSections = false {
        didSet {
            guard editingSections != oldValue else { return }
            guard expanded, showingSections else { editingSections = false; return }
            refreshPresentation()
        }
    }
    @Published package private(set) var sectionQuery = ""
    @Published package var highlightedSection: NotchSectionItem? { didSet { revealHighlightedSection() } }
    /// The page the island shows, or shows under Explore: one of its own,
    /// or a tool's island page.
    @Published package private(set) var currentSection: NotchSectionItem = .module(.controls)
    /// The tool's island page shown as the island's page, which the island
    /// opened; nil while the page is one of the island's own.
    @Published package private(set) var extensionPage: ToolPanelHost.Key? { didSet { syncCurrentSection() } }
    /// The tool's page the island closed on, which reopening the last page
    /// opens again.
    private var lastExtensionPage: ToolPanelHost.Key?
    /// The gallery's first visible row; the rows above it have stepped away.
    @Published package private(set) var sectionRow = 0
    @Published package private(set) var modules: [NotchModule] = []
    /// The notice on screen, its open message and the one leaving.
    @Published package private(set) var noticeQueue = NotchNoticeQueue()
    package var notice: NotchNotice? { noticeQueue.notice }
    package var noticeExpanded: Bool { noticeQueue.expanded }
    /// A compact notice stays drawn while the island closes around it.
    package var departingNotice: NotchNotice? { noticeQueue.departing }
    @Published package private(set) var departingMusic: NotchCompactMusicSnapshot?
    /// The compact track on screen when a new song arrives, kept while the
    /// song's notice waits for playback to settle, so the notice rather than
    /// the strip is where the new song first appears.
    @Published package private(set) var heldMusic: NotchCompactMusicSnapshot?
    @Published package private(set) var captureActions: AnyView?
    /// The clipboard page keeps its filter here, and the top row's magnifier
    /// asks it to open the search, so both can sit in the row and not in the page.
    /// The filter lasts one opening, as it did while the page kept it.
    @Published package var clipboardPinnedOnly = false
    @Published package private(set) var clipboardSearchRequest = 0
    package func requestClipboardSearch() { clipboardSearchRequest += 1 }
    @Published package private(set) var captureContent: AnyView?
    /// Bumped when Command-W asks the Scratchpad page to close its selected
    /// pad, so the confirmation stays in the page as it does in the floating pad.
    @Published package private(set) var scratchpadCloseSerial = 0
    /// Find runs against the island's own text view, which the page holds;
    /// the key arrives here, so it is passed on the way Command-W already is.
    @Published package private(set) var scratchpadFindSerial = 0
    package private(set) var scratchpadFindAction = NSTextFinder.Action.showFindInterface
    /// The last ⌘1–⌘9 pressed on the Clipboard page, which the page turns
    /// into a paste of the entry at that place.
    @Published package private(set) var clipboardPastePress: NotchClipboardPastePress?
    /// Whether the island panel holds the keyboard. Opened by hover, or left
    /// open while another app is active, it does not, and its shortcuts then
    /// reach the app in front instead.
    @Published package private(set) var panelIsKey = false
    @Published private var captureContentHeight: CGFloat?
    /// Kept after closing, so the next Fan Control detail opens at its size.
    @Published private var fanDetailHeight: CGFloat?
    @Published package private(set) var power = PowerReading()
    @Published private var musicDetailVisible = false

    private var windowHost: (any NotchIslandHost)?
    private var panel: NotchPanel? { windowHost?.panel }
    private var captureControlsSubscription: AnyCancellable?
    private var captureControlsWork: DispatchWorkItem?
    private var heldDrag = false
    /// Closes the island once a shelf tile dragged out of it stays out.
    private var shelfDragExitWork: DispatchWorkItem?
    private var observers: [(NotificationCenter, NSObjectProtocol)] = []
    private var subscriptions = Set<AnyCancellable>()
    private var eventMonitors: [Any] = []
    /// Clicks on the menu bar above the closed island (`NotchScreenEdgeClicks`).
    private lazy var screenEdgeClicks: NotchScreenEdgeClicks = NotchScreenEdgeClicks(
        environment: parts.screenEdges({ [weak self] in self?.panel }),
        island: NotchScreenEdgeClicks.Island(
            area: { [weak self] in self?.screenEdgeClickArea },
            floatingGap: { [weak self] in self?.geometry.floatingGap },
            keepsWorkingSurface: { [weak self] in self?.keepsWorkingSurface ?? false },
            containsDestination: { [weak self] in self?.windowHost?.containsDestination($0) == true },
            pressed: { [weak self] in self?.screenEdgePressed() },
            clicked: { [weak self] in self?.openFromClosedIsland() },
            stripNotice: { [weak self] in self?.stripNotice },
            hasCurrentNotice: { [weak self] in self?.notice != nil },
            floats: { [weak self] in self?.geometry.floats ?? false },
            capsuleContains: { [weak self] point in
                guard let geometry = self?.geometry else { return false }
                let free = CGSize(width: NotchCapsuleLayout.availableWidth(geometry), height: geometry.stripHeight)
                return geometry.contains(point, in: free)
            },
            activate: { [weak self] in self?.activateNotice($0, fromEdgePress: true) }))
    /// Files dragged onto the island (`NotchFileDrop`).
    private lazy var fileDrop: NotchFileDrop = NotchFileDrop(
        environment: parts.fileDrop({ Self.collaborators.shelfAccept($0) }),
        island: NotchFileDrop.Island(
            acceptsUserInteraction: { [weak self] in self?.acceptsUserInteraction ?? false },
            capturing: { [weak self] in self?.captureControls != nil },
            showsFiles: { [weak self] in self?.modules.contains(.files) == true },
            directMediaDrop: { [weak self] in self?.directMediaDropWorkspace != nil },
            mediaArea: { [weak self] in self?.mediaDropArea ?? .null },
            willChange: { [weak self] in self?.objectWillChange.send() },
            openFiles: { [weak self] in self?.open(.files, takeFocus: $0) },
            refreshPresentation: { [weak self] in self?.refreshPresentation() },
            landed: { [weak self] in self?.fileDropLanded() },
            cheer: { [weak self] in self?.reactMascot(.celebrate, patience: 30) }))
    /// Movement over the capture selection (`installCaptureControlsClickThrough()`).
    private lazy var captureControlsWatch: NotchMovementWatch = NotchMovementWatch(
        environment: parts.movement([.mouseMoved, .leftMouseDragged, .rightMouseDragged, .otherMouseDragged], false),
        moved: { [weak self] in self?.updateCaptureControlsClickThrough() })
    /// Movement while the island hides until the pointer reaches it.
    private lazy var hiddenHoverWatch: NotchMovementWatch = NotchMovementWatch(
        environment: parts.movement(.mouseMoved, true), moved: { [weak self] in self?.hover(true) })
    /// Movement from an unreported exit until AppKit reports the pointer again.
    private lazy var hoverExitWatch: NotchMovementWatch = NotchMovementWatch(
        environment: parts.movement([.mouseMoved, .leftMouseDragged], true), moved: { [weak self] in self?.hover(false) })
    /// What the island hears from the services it shows (`NotchEventBindings`).
    private lazy var eventBindings: NotchEventBindings = NotchEventBindings(
        sources: parts.events(),
        island: NotchEventBindings.Island(
            resize: { [weak self] in
                self?.syncMenuSpaceMonitoring()
                self?.objectWillChange.send()
                self?.refreshPresentation()
            },
            rememberMusic: { [weak self] in self?.rememberPresentedMusic(playback: $0, artwork: $1, tint: $2) },
            holdEndingTrack: { [weak self] in self?.holdEndingTrack() },
            nameSong: { [weak self] in self?.nameCapsuleSong() },
            trackChanged: { [weak self] in self?.scheduleTrackNotice() },
            toolsChanged: { [weak self] in
                guard let self, self.expanded, self.selected == .tools, !self.showingAppPanel, !self.showingSections else { return }
                self.refreshPresentation()
            },
            fanCardChanged: { [weak self] in
                guard let self, self.expanded, self.selected == .system, self.selectedMetric == nil,
                      !self.showingAppPanel, !self.showingSections else { return }
                self.refreshPresentation()
            },
            downloadArrived: { [weak self] item in
                self?.show(NotchNotice(event: .download,
                    title: FeatureStrings.notchFiles(L10n.shared.language).completed,
                    detail: item.name, symbol: "arrow.down.circle.fill", mascot: .celebrate))
                self?.reactMascot(.celebrate)
            },
            agentEvent: { [weak self] in self?.showAgentEvent($0) },
            systemNotification: { [weak self] item in
                guard let self else { return false }
                let shown = self.show(NotchNotice(event: .systemNotification, title: item.content.title,
                                                 detail: item.content.body, symbol: "bell.fill", notification: item.content, notificationID: item.id))
                return shown && !self.expanded && self.captureControls == nil && !self.dragPlaceholder
            },
            clipboardCaptured: { [weak self] in
                guard let self else { return }
                let text = FeatureStrings.clipboard(L10n.shared.language)
                self.show(NotchNotice(event: .clipboard, title: text.copied,
                                      detail: text.title, symbol: "doc.on.clipboard"))
            },
            musicStarted: { [weak self] in self?.mascotHearsMusic() },
            downloadFailed: { [weak self] in self?.reactMascot(.confused) },
            calendarChanged: { [weak self] in self?.syncMascotCalendar() },
            keepAwakeChanged: { [weak self] in self?.syncMascotKeepAwake() },
            songNameChanged: { [weak self] in self?.fitNamedMusicStrip() },
            playingChanged: { [weak self] playing in
                if let self, self.musicStripRequest == playing { self.endMusicStripRequest() }
            },
            recordingChanged: { [weak self] in self?.endMusicStripSong($0) }))
    private var hoverWork: DispatchWorkItem?
    /// Set by a notice that replaces one of its own kind, for the refresh it
    /// triggers, so the island eases to the new width rather than springing.
    private var noticeFitsInPlace = false
    private var noticeWork: DispatchWorkItem?
    private var departureWork: DispatchWorkItem?
    private var musicDepartureWork: DispatchWorkItem?
    private var presentedMusic: NotchCompactMusicSnapshot?
    private var trackWork: DispatchWorkItem?
    /// A new song with no strip song to keep in its place stays out of the
    /// closed island until its notice, as scheduleTrackNotice() explains.
    private var awaitsTrackNotice = false
    private var powerSource: CFRunLoopSource?
    private var powerSampler: PowerSampler?
    private var captureID: UUID?
    private var captureFallback: (() -> Void)?
    private var captureClose: (() -> Void)?
    private var captureDismiss: (() -> Void)?
    private var captureHover: ((Bool) -> Void)?
    private var captureClosesOnCollapse = false
    private var inside = false
    private var hoverEmphasized = false
    private var activitySelection = NotchActivitySelection()
    private var activityPickerMenuOpen = false
    private var hoverState = NotchHoverState()
    private var openedByHover = false
    /// Whether the pointer has been on the open island since it opened. Not
    /// pinned, an island closes once the pointer has visited it and leaves,
    /// however it opened (`NotchSupport.closesOnPointerExit`).
    private var pointerVisited = false
    /// A click inside the open island, which may be what brings another app forward.
    private var clickedSinceOpening = false
    /// Whether the open detail was reached from inside the island, so Escape
    /// steps back to its page as the Back button does. A detail the island
    /// opened on, from the menu bar for instance, has nothing behind it and
    /// closes like the menu panel.
    private var detailHasPage = false
    /// What a page shows over its own content, such as the mixer's options or
    /// the month grid, and how to close it; Escape closes it before the page.
    private var pageLayers: [NotchModule: () -> Void] = [:]
    private var trackingMenu = false
    /// The home page's controls as the preferences last saved them, read with
    /// the preferences: the open page's geometry is read on every layout pass.
    private var homeControls: [NotchControlItem] = []
    private var fileInteractionActive = false
    /// A screenshot preview stays when the pointer leaves or another app
    /// activates. It leaves on its own timer or on a click elsewhere.
    private var keepsWorkingSurface: Bool { keepsSurfaceOnClick || showsCapturePreview }
    /// What holds the open island when the pointer leaves: pinning, a capture
    /// preview, and the passing work in `holdsSurface`. A tool's page is not
    /// among them. It lives in the island, so a click in it is not a click
    /// away (`keepsSurfaceOnClick`), but it is a page like any other: not
    /// pinned, it closes when the pointer leaves (`closesOnPointerExit`).
    private var keepsSurfaceOnPointerExit: Bool { holdsSurface || showsCapturePreview }
    private var keepsSurfaceOnClick: Bool {
        holdsSurface
            // A tool's own page, an extension's or a built-in utility's.
            || (expanded && !showingSections && selected == .tools && services.activeUtility != nil)
            || (expanded && !showingSections && services.showsToolPanel)
    }
    /// Pinning, and work under way in or beside the island: a menu, a dialog,
    /// a sheet, a chooser or prompt, or a drag of sections or tools.
    private var holdsSurface: Bool {
        pinned || trackingMenu || services.hasModalWindow || panel?.attachedSheet != nil
            || services.importingLyrics
            // Like the lyrics chooser, these panels stand beside the island
            // instead of hanging from it; a click in them is not a click away.
            || (expanded && MediaPanelModal.panelModalActive)
            || (expanded && selected == .downloads && services.choosingDownloadFolder)
            || (expanded && selected == .scratchpad && services.scratchpadModal)
            || (expanded && showingAppPanel && services.choosingWallpaperSource)
            || (expanded && !showingSections && selected == .calendar && services.keepsCalendarPrompt)
            || (expanded && !showingSections && selected == .files && fileInteractionActive)
            || services.keepsCameraPrompt
            || (expanded && !showingSections && selected == .tools && services.editingTools)
            // Dragging a section is work in the island.
            || (expanded && showingSections && editingSections)
    }
    private var showsCapturePreview: Bool {
        expanded && !showingSections && selected == .captures && captureContent != nil
    }
    /// Up and measuring its display. Settings previews read the island's
    /// size only then.
    package private(set) var running = false
    private var session = NotchSessionState()
    /// Sleep, display sleep, the console and the lock screen, reported into
    /// `session` through `updateSession`.
    private lazy var sessionTracker = NotchSessionTracker(workspace: parts.workspaceNotifications,
                                                          distributed: parts.sessionNotifications)
    private var suspended: Bool { !session.canPresent }
    /// Set while an app's own full screen ends, so the island that stepped
    /// aside comes back in from the screen edge (`NotchFullscreenVisibility`).
    private var revealingFromAppFullscreen = false
    @Published package private(set) var hiddenInFullscreen = false {
        didSet {
            guard hiddenInFullscreen != oldValue else { return }
            parts.notifications.post(name: Self.fullscreenVisibilityDidChange, object: self,
                                     userInfo: ["hidden": hiddenInFullscreen])
        }
    }
    private var settingsSignature = ""
    private var gesture = NotchGestureSupport()
    private var sectionScroll = NotchSectionScroll()
    private lazy var volumeFeedback: NotchVolumeFeedback = NotchVolumeFeedback(output: parts.volume, island: .init(
        isExpanded: { [weak self] in self?.expanded ?? false },
        show: { [weak self] in self?.show($0) ?? false },
        uptime: { ProcessInfo.processInfo.systemUptime }))
    private lazy var inputSourceFeedback = NotchInputSourceFeedback(
        source: parts.inputSource, show: { [weak self] in self?.show($0) ?? false })
    /// The keyboard light changes that count as the island's own. The
    /// output volume keeps its own in `volumeFeedback`.
    private var ownLevelAdjustments = NotchOwnLevelAdjustments()
    private var notchNeedsMonitor = false
    /// Reads the room the menus leave beside the camera while the island
    /// wants it; `syncMenuSpaceMonitoring()` decides when.
    private lazy var menuSpace: NotchMenuSpaceReader = NotchMenuSpaceReader(
        environment: parts.menuSpace,
        subject: { [weak self] in
            guard let self else { return nil }
            return NotchMenuSpaceReader.Subject(
                geometry: self.geometry,
                primaryTop: self.displays().first?.frame.maxY ?? self.geometry.screen.maxY,
                ownWindow: self.panel?.windowNumber ?? -1)
        },
        apply: { [weak self] in self?.applyMenuSpace($0) })
    /// The displays the frontmost app covers with its own full screen, read
    /// once a second while the island hides in full screen.
    private var stopAppFullscreenTicks: (() -> Void)?
    private var appFullscreenDisplays: Set<CGDirectDisplayID> = []
    private var menuBarMeasurements = NotchMenuBarMeasurements()
    /// The display the island is on. The pointer choice keeps it there until
    /// the island rests, so a preference sync never moves an open island.
    private var displayID: CGDirectDisplayID?
    private var followsPointer = false
    /// Every other display shows a copy of the closed island.
    private var showsOnAllDisplays = false
    /// A capsule names a song only for a moment as it starts.
    @Published package private(set) var capsuleMusicTitleShown = false
    /// The part of the closed music strip under the pointer, as the strip reports it.
    @Published package private(set) var musicStripPointer: NotchMusicStripPart?
    /// The pointer rested on the strip's cover, so the strip names the song
    /// until the pointer leaves the island.
    @Published package private(set) var musicStripNamed = false
    /// What a click on the strip's button asked for, shown at once while a
    /// player the island writes to directly answers. It gives way to the
    /// player's word, or after a moment to a player that never answers.
    @Published package private(set) var musicStripRequest: Bool?
    /// A song paused from the strip's button stays on the island while the
    /// pointer does, so the same button can play it again. Held by its player
    /// and recording, so no other song paused meanwhile takes its place.
    private var musicStripHeldSong: NotchPlaybackContext?
    /// The held song as its strip last showed it, which a player can drop for
    /// a moment and give back as a new recording.
    private var musicStripHeldMusic: NotchCompactMusicSnapshot?
    private var musicNamingWork: DispatchWorkItem?
    private var musicRequestWork: DispatchWorkItem?
    /// The next refresh fits the strip to its name, or back, without a swing.
    private var musicStripFitsInPlace = false
    /// The companion's stroll through the closed island, or its moment out
    /// over what the island shows.
    @Published package private(set) var mascotVisit: NotchMascotVisit? {
        didSet { noteMascotStirred() }
    }
    /// What the island shows steps aside while the companion is out over it,
    /// and comes back as a cameo heads home behind the camera.
    @Published package private(set) var mascotStepsAside = false
    private var mascotStepBackWork: DispatchWorkItem?
    private var mascotVisitWork: DispatchWorkItem?
    private var nextMascotVisitWork: DispatchWorkItem?
    /// Visits were on at the last preference sync, so turning them on is greeted.
    private var mascotVisitsWereOn = false
    /// How often it visited as of the last preference sync.
    private var mascotFrequencyAtSync: NotchMascotVisitFrequency?
    /// Whether the companion was on at the last preference sync, nil before the first.
    private var mascotWasEnabled: Bool?
    /// The side it rested on at the last preference sync, nil before the first.
    private var mascotSideAtSync: NotchMascotSide?
    /// Whether it hid in the island when idle at the last preference sync,
    /// nil before the first.
    private var mascotHidesAtSync: Bool?
    /// Hidden in the island: the closed island keeps its own size without
    /// it, and it comes out only to visit or to react.
    @Published package private(set) var mascotTucked = false
    /// When it last did something, or came to rest, on the media clock.
    private var mascotStirred: CFTimeInterval = -.infinity
    private var mascotTuckWork: DispatchWorkItem?
    /// The last reaction published for the companion to play where it rests.
    @Published package private(set) var mascotReaction: NotchMascotReactionEvent? {
        didSet { noteMascotStirred() }
    }
    /// A reaction waiting for the companion to show, until its deadline, and
    /// not before its time when it was asked to wait.
    private var pendingMascotReaction: (reaction: NotchMascotReaction, deadline: CFTimeInterval,
                                        notBefore: CFTimeInterval)?
    private var mascotReactionFlushWork: DispatchWorkItem?
    private var mascotReactionGate = NotchMascotReactionGate()
    /// When music last brought it out, on the media clock.
    private var lastMascotGroove: CFTimeInterval = -.infinity
    /// Whether Keep Awake held the Mac up when the companion last looked,
    /// nil before it first did.
    private var mascotSawKeepAwake: Bool?
    /// Whether an AI agent was at work when the companion last looked, nil
    /// before it first did, and when it last handed the island to one.
    private var mascotSawAgents: Bool?
    /// The calendar countdown the island showed when the companion last looked.
    private var mascotSawCountdown: NotchCalendarCountdown?
    private var lastMascotAgentStart: CFTimeInterval = -.infinity
    /// The companion is out in the Command Bar's drop, and the island rests without it.
    @Published package private(set) var mascotInBar = false
    /// The companion stands in the window's own layer while it steps into a
    /// notice or back out, and the strip and the notice leave theirs out.
    @Published package private(set) var mascotBridging = false
    private var mascotBridgeWork: DispatchWorkItem?
    /// Where the stand-in is headed: the island at rest or a notice.
    private enum MascotBridgeTarget: Equatable { case rest, notice(NotchNotice) }
    private var mascotBridgeTarget: MascotBridgeTarget?
    /// How high the stand-in hops for a reaction, as the strip it stands for does.
    private var mascotBridgeLift: CGFloat = 0
    /// The closed island showed the companion at rest as of the last refresh.
    /// Activities arrive on live state before the next one runs, so the
    /// island can still tell the companion was there and crossfade from it.
    package private(set) var mascotRestedInView = false {
        didSet {
            if oldValue, !mascotRestedInView { mascotLeftRest = CACurrentMediaTime() }
            if !oldValue, mascotRestedInView {
                mascotBackAtRest = CACurrentMediaTime()
                noteMascotStirred()
                mascotReturnedToRest()
                // A reaction asked for as it came back waits for it to show.
                if pendingMascotReaction != nil { flushMascotReaction() }
            }
        }
    }
    private var mascotLeftRest: CFTimeInterval = -.infinity
    /// When the island last drew it back at rest, crossfading in.
    private var mascotBackAtRest: CFTimeInterval = -.infinity
    /// At rest in view as of the last refresh, or until a moment ago, since
    /// another refresh can run between an activity arriving and the island
    /// drawing it: what arrives crossfades from the companion, and a reaction
    /// asked for with it plays where the companion stood.
    package var mascotJustRested: Bool { mascotRestedInView || CACurrentMediaTime() - mascotLeftRest < 0.35 }

    /// It stays where it rested to react as an activity takes its place.
    package var mascotLingers: Bool {
        if case .linger = mascotVisit?.kind { return true }
        return false
    }
    /// The Command Bar open inside the island, in place of its pages.
    @Published package private(set) var showingCommandBar = false
    @Published private var commandBarHeight: CGFloat?
    /// The bar's height as SwiftUI measured it, until the next turn of the main loop.
    private var measuredCommandBarHeight: CGFloat?
    private var musicTitleWork: DispatchWorkItem?
    private static let musicTitleDuration: TimeInterval = 4
    private typealias Mirrors = NotchMirrors<AnyNotchMirrorHost>
    /// The closed island as the other displays draw it (`NotchMirrors`).
    private lazy var mirrors: Mirrors = Mirrors(
        environment: Mirrors.Environment(
            displays: { [displays, separateSpaces] in
                displays().map { display in
                    Mirrors.Display(id: display.id, hasMenuBar: separateSpaces() || display.hasMenuBar)
                }
            },
            baseGeometry: { [weak self] id in
                guard let self, let display = self.displays().first(where: { $0.id == id }) else { return nil }
                return self.baseGeometry(for: display)
            },
            fullscreenDisplays: { [parts] ids in parts.fullscreenDisplays(ids) },
            fullscreenSpaceDisplays: { [parts] ids in parts.fullscreenSpaceDisplays(ids) },
            hidesUntilHover: { [defaults] in NotchSupport.hidesUntilHover(in: defaults) },
            hiddenShowsActivity: { [defaults] in NotchSupport.hiddenShowsActivity(in: defaults) },
            coversMenus: { [defaults] in NotchSupport.coversMenus(in: defaults) },
            showsInCaptures: { [defaults] in NotchSupport.showsInCaptures(in: defaults) },
            outlineEnabled: { [defaults] in defaults[Preferences.notchOutlineEnabled] },
            hidesInFullscreen: { [defaults] in defaults[Preferences.notchHideInFullscreen] },
            openTitle: { [weak self] in self?.closedTitle ?? FeatureStrings.notch(L10n.shared.language).open }),
        island: { [weak self] in
            guard let self, self.showsOnAllDisplays, self.running, !self.suspended, self.windowHost != nil else { return nil }
            return Mirrors.Island(displayID: self.displayID, activity: self.compactActivity,
                                  companion: self.compactCompanion, showsIdleContent: self.idleContent != .none,
                                  showsMascot: { [weak self] in self?.mascotShows(on: $0) ?? false },
                                  heldForArrival: self.screenRefresh.mirrorHeldForArrival,
                                  liveWindowNumber: self.panel.flatMap { $0.isVisible && $0.windowNumber > 0 ? $0.windowNumber : nil })
        },
        stripSize: { [weak self] activity, companion, geometry in
            self?.capsuleStripSize(for: activity, companion: companion, geometry: geometry) ?? .zero
        },
        compactGeometry: { [weak self] activity, companion, base in
            self?.compactGeometry(for: activity, companion: companion, base: base) ?? base
        },
        makeHost: { [unowned self] model, geometry, size in
            AnyNotchMirrorHost(self.makeMirror(self, model, geometry, size))
        },
        activate: { [weak self] id in self?.summons.bring(to: id) })
    /// A click on a copy bringing the island to its display (`NotchIslandSummons`).
    private lazy var summons: NotchIslandSummons = NotchIslandSummons(island: .init(
        showsCopies: { [weak self] in self.map { $0.running && !$0.suspended && $0.showsOnAllDisplays } ?? false },
        displayID: { [weak self] in self?.displayID },
        isOpen: { [weak self] in self.map { $0.expanded || $0.peeking } ?? false },
        collapse: { [weak self] in self?.collapse() },
        whenSettled: { [weak self] action in
            // Copies are clicked on the main thread, so `action` never leaves it.
            nonisolated(unsafe) let action = action
            self?.windowHost?.whenSettled { action() }
        },
        canMove: { [weak self] in self.map { $0.running && !$0.suspended && $0.canFollowPointer } ?? false },
        move: { [weak self] id in
            guard let self, let display = self.displays().first(where: { $0.id == id }) else { return false }
            self.move(to: display)
            return true
        },
        open: { [weak self] in self?.openFromClosedIsland() }))
    /// The island following the pointer to another display (`NotchPointerFollower`).
    private lazy var pointerFollower: NotchPointerFollower = NotchPointerFollower(
        environment: parts.pointerFollower,
        island: NotchPointerFollower.Island(
            isActive: { [weak self] in self.map { $0.running && !$0.suspended } ?? false },
            followsPointer: { [weak self] in self?.followsPointer ?? false },
            hasWindow: { [weak self] in self?.windowHost != nil },
            screenFrame: { [weak self] in self?.geometry.screen ?? .zero },
            canFollow: { [weak self] in self?.canFollowPointer ?? false },
            isConcealedForMissionControl: { [weak self] in self?.windowHost?.isConcealedForMissionControl != false },
            displayID: { [weak self] in self?.displayID },
            whenSettled: { [weak self] action in
                // The follower runs on the main thread, so `action` never leaves it.
                nonisolated(unsafe) let action = action
                self?.windowHost?.whenSettled { action() }
            },
            move: { [weak self] id in
                guard let self, let display = self.displays().first(where: { $0.id == id }) else { return }
                self.move(to: display)
            }))

    /// The deferred refreshes, the menu reader's schedule, activations and
    /// moves between displays (`NotchScreenRefresh`).
    private lazy var screenRefresh: NotchScreenRefresh = NotchScreenRefresh(
        environment: parts.screenRefresh,
        island: NotchScreenRefresh.Island(
            running: { [weak self] in self?.running ?? false },
            suspended: { [weak self] in self?.suspended ?? true },
            hiddenInFullscreen: { [weak self] in self?.hiddenInFullscreen ?? false },
            hiddenUntilHover: { [weak self] in self?.hiddenUntilHover ?? false },
            expanded: { [weak self] in self?.expanded ?? false },
            peeking: { [weak self] in self?.peeking ?? false },
            showsNotice: { [weak self] in self?.notice != nil },
            showsCaptureControls: { [weak self] in self?.captureControls != nil },
            holdsDrag: { [weak self] in self?.heldDrag ?? false },
            choosingFileDropDestination: { [weak self] in self?.choosingFileDropDestination ?? false },
            keepsWorkingSurface: { [weak self] in self?.keepsWorkingSurface ?? false },
            holdsMusic: { [weak self] in self?.heldMusic != nil },
            pinned: { [weak self] in self?.pinned ?? false },
            openedByHover: { [weak self] in self?.openedByHover ?? false },
            clickedSinceOpening: { [weak self] in self?.clickedSinceOpening ?? false },
            showsClipboard: { [weak self] in self?.modules.contains(.clipboard) ?? false },
            idleContent: { [weak self] in self?.idleContent ?? .none },
            hasCompactActivity: { [weak self] in self?.compactActivity != nil },
            geometry: { [weak self] in self?.geometry ?? NotchGeometry(screen: .zero, safeAreaTop: 0, cameraWidth: 0) },
            displayHasMenuBar: { [weak self] in self?.displayHasMenuBar ?? false },
            containsHover: { [weak self] in self?.windowHost?.containsHover($0) == true },
            syncWithPreferences: { [weak self] in self?.syncWithPreferences() },
            fullscreenEnvironmentDidChange: { [weak self] in self?.fullscreenEnvironmentDidChange() },
            applyMenuSpace: { [weak self] in self?.applyMenuSpace($0) },
            withdrawMenuSpace: { [weak self] in
                guard let self else { return }
                self.geometry.compactSideRoom = nil
                self.refreshPresentation(animated: false)
            },
            refreshPresentation: { [weak self] in self?.refreshPresentation(animated: false) },
            resignKey: { [weak self] in self?.windowHost?.releaseKeyboard() },
            rememberPasteTarget: { [services] in services.rememberPasteTarget() },
            collapse: { [weak self] in self?.collapse() },
            selectDisplay: { [weak self] id in self?.displayID = id },
            updateScreen: { [weak self] in self?.updateScreen() },
            currentDisplayID: { [weak self] in self?.displayID },
            displayExists: { [weak self] id in self?.displays().contains { $0.id == id } ?? false },
            syncVisibleConsumers: { [weak self] in self?.syncVisibleConsumers() },
            hostIdentity: { [weak self] in self?.windowHost },
            canRelocateOnScreen: { [weak self] in self?.windowHost?.canRelocateOnScreen() ?? false },
            orderOutForRelocation: { [weak self] in self?.windowHost?.orderOutForRelocation() ?? false },
            orderFrontForRelocation: { [weak self] in self?.windowHost?.orderFrontForRelocation() },
            cancelHostRelocation: { [weak self] in self?.windowHost?.cancelRelocation() },
            hideHost: { [weak self] in self?.windowHost?.hide(animated: false) },
            syncMirrors: { [weak self] in self?.syncMirrors() },
            syncScreenEdgeClicks: { [weak self] in self?.syncScreenEdgeClicks() },
            holdWave: { [weak self] id in self?.mirrors.holdWave(on: id) },
            matchWave: { [weak self] in
                guard let self, let id = self.displayID, let content = self.mirrors.waveContent(on: id) else { return }
                self.windowHost?.matchWave(from: content)
            },
            keepWave: { [weak self] in
                guard let self, let id = self.displayID else { return }
                self.mirrors.keepWave(on: id)
            },
            releaseWave: { [weak self] in self?.mirrors.releaseWaves() },
            startMenuSpace: { [weak self] in self?.menuSpace.start() },
            stopMenuSpace: { [weak self] in self?.menuSpace.stop() },
            invalidateMenuSpace: { [weak self] in self?.menuSpace.invalidate() },
            readMenuSpace: { [weak self] in self?.menuSpace.read() },
            mascotWantsRoom: { [weak self] in self?.mascotWantsRoom ?? false }))

    /// Stepping aside for a full-screen Space (`NotchFullscreenVisibility`).
    private lazy var fullscreen: NotchFullscreenVisibility = NotchFullscreenVisibility(
        environment: parts.fullscreen,
        island: NotchFullscreenVisibility.Island(
            hidden: { [weak self] in self?.hiddenInFullscreen ?? false },
            setHidden: { [weak self] in self?.hiddenInFullscreen = $0 },
            isActive: { [weak self] in self.map { $0.running && !$0.suspended } ?? false },
            cancelHover: { [weak self] in
                guard let self else { return }
                self.hoverWork?.cancel(); self.hoverWork = nil
                self.hoverEmphasized = false
            },
            releaseDrag: { [weak self] in
                self?.heldDrag = false
                self?.dragPlaceholder = false
            },
            cancelCaptureControls: { [weak self] in self?.cancelCaptureControls() },
            dismissNotice: { [weak self] in
                guard let self else { return }
                self.noticeWork?.cancel(); self.noticeWork = nil
                self.endDeparture()
                self.noticeQueue.clear()
            },
            collapse: { [weak self] in self?.collapse() },
            feedbackRoutingDidChange: { Self.collaborators.feedbackRoutingDidChange() },
            updateScreen: { [weak self] in self?.updateScreen() },
            updateFullscreenDisplays: { [weak self] in self?.updateFullscreenDisplays() },
            syncMirrors: { [weak self] in self?.syncMirrors() },
            syncVisibleConsumers: { [weak self] in self?.syncVisibleConsumers() },
            refreshPresentation: { [weak self] animated, revealingFromApp in
                guard let self else { return }
                self.revealingFromAppFullscreen = revealingFromApp
                self.refreshPresentation(animated: animated)
                self.revealingFromAppFullscreen = false
            }))

    /// The preferences the island follows (`Environment.defaults`).
    private let defaults: UserDefaults
    /// Builds the island's window (`Environment.makeHost`).
    private let makeHost: @MainActor (NotchService, NotchGeometry, CGSize) -> any NotchIslandHost
    private let makeMirror: @MainActor (NotchService, NotchMirrorModel, NotchGeometry, CGSize) -> any NotchMirrorHost
    /// The pointer, Reduce Motion and the main queue's timers (`Environment`).
    private let pointer: @MainActor () -> CGPoint
    private let reducesMotion: @MainActor () -> Bool
    private let schedule: @MainActor (TimeInterval, DispatchWorkItem) -> Void
    /// The services the island reads and drives (`Environment.services`).
    private let services: any NotchIslandServices
    /// The displays and their menu bars (`Environment`).
    private let displays: @MainActor () -> [NotchDisplayInfo]
    private let separateSpaces: @MainActor () -> Bool
    private let statusBarThickness: @MainActor () -> CGFloat
    private let hasBattery: @MainActor () -> Bool
    private let restingStatus: @MainActor () -> String?
    private let restingStatusChanges: AnyPublisher<Void, Never>
    private var restingStatusSubscription: AnyCancellable?
    private let islandPanelChanges: AnyPublisher<Void, Never>
    private var islandPanelSubscription: AnyCancellable?
    /// The name the closed island's button was last given.
    private var saidClosedTitle: String?
    /// The environments of the island's parts (`Environment.parts`).
    private let parts: Environment.Parts

    package init(environment: Environment) {
        defaults = environment.defaults
        makeHost = environment.makeHost
        makeMirror = environment.makeMirror
        pointer = environment.pointer
        reducesMotion = environment.reducesMotion
        schedule = environment.schedule
        services = environment.services
        displays = environment.displays
        separateSpaces = environment.separateSpaces
        statusBarThickness = environment.statusBarThickness
        hasBattery = environment.hasBattery
        restingStatus = environment.restingStatus
        restingStatusChanges = environment.restingStatusChanges
        islandPanelChanges = environment.islandPanelChanges
        parts = environment.parts
        hotkey = environment.parts.makeHotkey()
        hotkey.onPress = { [weak self] in self?.toggleFromShortcut() }
    }

    /// Out of sight until the pointer reaches it. Read by the tests.
    package var hiddenUntilHover: Bool {
        !hiddenInFullscreen && defaults[Preferences.notchHideUntilHover]
            && defaults[Preferences.notchOpenOnHover]
            && !expanded && !peeking && !dragPlaceholder && captureControls == nil
            // Set to show activity, it comes into sight while one runs or a
            // notice shows. Closed beside a simulated cutout with no room
            // from the menus, it draws no activity, so it keeps waiting for
            // the pointer to reach its place.
            && !(NotchSupport.hiddenShowsActivity(in: defaults) && (notice != nil
                || compactActivity != nil && (geometry.isNotched || geometry.compactSideRoom != nil)))
    }

    /// Full screen keeps a clickable black cutout until the user opens it.
    package var fullscreenCompact: Bool {
        hiddenInFullscreen && !expanded && !peeking
    }

    /// A simulated cutout covers no camera, so in full screen it stays out
    /// of the picture until the configured hover or a shortcut opens it.
    private var hiddenAtRestInFullscreen: Bool {
        fullscreenCompact && !geometry.isNotched
    }

    /// Full-screen hover is opt-in independently of the opening mode used
    /// on the desktop. Hiding full-screen content alone never enables it.
    private var hoverOpeningEnabled: Bool {
        hiddenInFullscreen ? defaults[Preferences.notchHoverInFullscreen] : defaults[Preferences.notchOpenOnHover]
    }

    /// Out of sight at rest, the island has no window for the pointer to
    /// enter, so hover follows the pointer over its place instead.
    private var watchesHiddenHover: Bool {
        hiddenUntilHover || (hiddenAtRestInFullscreen && !dragPlaceholder && captureControls == nil
            && hoverOpeningEnabled)
    }

    /// A Mac without a battery has no charge to show, so a saved battery
    /// choice rests empty there; playing music still shows as before.
    package var idleContent: NotchIdleContent {
        let content = NotchSupport.visibleIdleContent(isPlaying: !awaitsTrackNotice && services.playback?.isPlaying == true, in: defaults)
        return content == .battery && !hasBattery() ? .none : content
    }

    /// The companion as the island last synced its preferences. The views
    /// read this rather than the live preference, so switching it off takes
    /// it away only once its farewell is set up, with no frame between where
    /// it is simply gone.
    package var mascotOn: Bool { mascotWasEnabled ?? false }

    /// The camera side it rests on, as the island last synced it, so a side
    /// changed in Settings moves it only together with the stroll across.
    package var mascotSide: NotchMascotSide { mascotSideAtSync ?? NotchMascotSupport.side(in: defaults) }

    /// The companion rests in the closed island when nothing else is there,
    /// unless it hides in the island.
    package var mascotAtRest: Bool { mascotOn && idleContent == .none && !mascotInBar && !mascotTucked }

    /// The face it keeps at rest: wide awake while Keep Awake holds the Mac up.
    package var mascotRestingMood: NotchMascotMood { services.keepAwakeActive ? .alert : .idle }

    /// Whether the closed island on `geometry` draws the companion: resting,
    /// or strolling through, where its wings fit beside the camera. A capsule
    /// holds it inside, as it holds the charge.
    package func mascotShows(on geometry: NotchGeometry) -> Bool {
        // Resting means the island has no live activity to occupy its place.
        // Visits remain visible over content as intentional, temporary reactions.
        (mascotRestsInView || mascotVisit != nil) && (geometry.floats || geometry.restingWingWidth > 0)
    }

    /// The companion needs the menu bar measured to know where its wings fit.
    private var mascotWantsRoom: Bool { NotchMascotSupport.isEnabled(in: defaults) }

    package var hasTimerActivity: Bool {
        NotchTimerSupport.showsActivity(services.timerSession, in: defaults)
    }

    package var hasWatchActivity: Bool {
        NotchWatchSupport.isEnabled(in: defaults) && services.watchActive
    }

    package var hasDownloadActivity: Bool {
        NotchSupport.routes(.download, in: defaults)
            && services.downloads.contains { $0.active && !$0.completed }
    }

    package var hasMusicActivity: Bool {
        let playback = services.playback
        // A song paused from the strip's button counts as playing while the pointer stays.
        let held = playback.map { musicStripHolds(context: $0.commandContext, player: $0.track.appPID) } ?? false
        return NotchSupport.showsMusicActivity(isPlaying: held || playback?.isPlaying == true, in: defaults)
    }

    package var hasAgentActivity: Bool {
        NotchAgentSupport.showsLiveActivity(in: defaults) && !services.agentUsage.live.isEmpty
    }

    package var hasCalendarActivity: Bool {
        guard let countdown = services.calendarCountdown,
              countdown.ongoing ? NotchCalendarSupport.showsTimeLeft(in: defaults)
                : NotchCalendarSupport.showsCountdown(chosen: services.calendarIsChosen(countdown.event))
        else { return false }
        return countdown.isShown(at: Date(), leadTime: services.calendarCountdownLeadTime)
    }

    package var hasKeepAwakeActivity: Bool {
        NotchKeepAwakeSupport.showsActivity(in: defaults) && services.keepAwakeActive
    }

    package var compactActivity: NotchCompactActivity? {
        // A new song waiting for its notice is not drawn yet.
        activitySelection.current(available: awaitsTrackNotice ? compactActivities.filter { $0 != .music } : compactActivities)
    }

    package var compactActivities: [NotchCompactActivity] {
        NotchSupport.compactActivities(timer: hasTimerActivity, watch: hasWatchActivity, downloads: hasDownloadActivity,
                                      agents: hasAgentActivity, calendar: hasCalendarActivity,
                                      music: hasMusicActivity, keepAwake: hasKeepAwakeActivity)
    }

    package var showsCompactActivityPicker: Bool {
        (inside || activityPickerMenuOpen) && !hiddenInFullscreen && !hiddenUntilHover && !expanded && !peeking
            && !dragPlaceholder && notice == nil && captureControls == nil
            && compactActivities.count > 1
    }

    package var compactActivityPickerLayout: NotchActivityPickerLayout {
        let activities = compactActivities
        let font = NotchActivityPickerLayout.labelFont
        let labelWidth = activities.map {
            ($0.title(L10n.shared.language) as NSString).size(withAttributes: [.font: font]).width
        }.max() ?? 0
        let combinations = compactActivityCombinations
        let sizes = activities.map { compactStripSize(for: $0) }
            + combinations.map { compactStripSize(for: $0.primary, companion: $0.companion) }
        // Switching the chosen strip must not move the buttons under the pointer.
        let strip = CGSize(width: sizes.map(\.width).max() ?? geometry.cameraWidth,
                           height: sizes.map(\.height).max() ?? geometry.stripHeight)
        return NotchActivityPickerLayout(count: activities.count, labelWidth: labelWidth,
                                         stripSize: strip, screenWidth: geometry.screen.width,
                                         hasCombinations: !combinations.isEmpty)
    }

    package func selectCompactActivity(_ activity: NotchCompactActivity) {
        guard compactActivities.contains(activity) else { return }
        hoverWork?.cancel(); hoverWork = nil
        switchCompactSelection {
            activitySelection.select(activity, available: compactActivities)
        }
    }

    /// The picker keeps its size whatever is chosen, so the choice moves inside
    /// the surface, the highlight sliding and the strip changing in place,
    /// instead of the whole content fading through the host.
    private func switchCompactSelection(_ change: () -> Void) {
        let animation: Animation? = reducesMotion()
            ? nil : .smooth(duration: 0.26)
        withAnimation(animation) {
            objectWillChange.send()
            change()
        }
        // A song chosen away is not music disappearing, which the host would
        // fade out through the whole picker as another activity takes its place.
        presentedMusic = nil
        refreshPresentation()
    }

    package func selectCompactCombination(_ combination: NotchActivityCombination) {
        let companions = compactCompanions(of: combination.primary)
        guard companions.contains(combination.companion) else { return }
        hoverWork?.cancel(); hoverWork = nil
        switchCompactSelection {
            activitySelection.select(combination.primary, companion: combination.companion,
                                     available: compactActivities, companions: companions)
        }
    }

    /// The pairs `primary` supports now.
    package func compactCompanions(of primary: NotchCompactActivity) -> [NotchCompactActivity] {
        NotchSupport.compactCompanions(of: primary, timer: hasTimerActivity,
                                       running: services.timerSession.isRunning,
                                       downloads: hasDownloadActivity, agents: hasAgentActivity,
                                       calendar: hasCalendarActivity, music: hasMusicActivity)
    }

    /// Every pair the picker offers, in the activities' own order.
    package var compactActivityCombinations: [NotchActivityCombination] {
        compactActivities.flatMap { primary in
            compactCompanions(of: primary).map { NotchActivityCombination(primary: primary, companion: $0) }
        }
    }

    /// A single activity never borrows another activity's wing implicitly.
    package var compactCompanion: NotchCompactActivity? {
        guard let activity = compactActivity, activity == activitySelection.preferred else { return nil }
        return activitySelection.companion(available: compactCompanions(of: activity))
    }

    /// Whether the closed island draws its resting wings with the agents'
    /// mark, which is where a tool's status mark stands. An activity's
    /// strip takes the wings' place, and so does anything else it shows.
    private var restingWingsShowStatus: Bool {
        !fullscreenCompact && !expanded && !dragPlaceholder && notice == nil && captureControls == nil
            && compactActivity == nil && idleContent == .agents
    }

    /// The name of the closed island's button: "Open Dynamic Island", and
    /// after it what a tool's status mark says while the wings show one.
    /// What the island draws at rest is hidden from assistive technology,
    /// so this button is where VoiceOver hears the status.
    package var closedTitle: String {
        let language = L10n.shared.language
        return RestingStatus.buttonTitle(FeatureStrings.notch(language).open,
                                         saying: restingWingsShowStatus ? restingStatus() : nil, language: language)
    }

    /// A tool's status changed, or what decides whether it shows did. The
    /// island's button is named again, and its copies', when that changes
    /// what they say.
    package func restingStatusChanged() {
        guard running, !expanded, let saidClosedTitle, saidClosedTitle != closedTitle else { return }
        refreshPresentation(animated: false)
    }

    private var compactActivityIsVisible: Bool {
        !fullscreenCompact && !expanded && !peeking && !dragPlaceholder && notice == nil && captureControls == nil
            && compactActivity != nil
    }

    private var compactMusicIsVisible: Bool { compactActivityIsVisible && compactActivity == .music }

    /// The song the closed island drew at its last refresh, for the frames
    /// between the music stopping and the refresh that lets it depart. The
    /// view reads playback live, so it kept drawing what rests under the
    /// song for that frame: the companion flashed there.
    package var lingeringMusic: NotchCompactMusicSnapshot? {
        guard let presentedMusic, departingMusic == nil, compactActivity == nil, !expanded, !peeking,
              notice == nil, !dragPlaceholder, captureControls == nil else { return nil }
        return heldMusic ?? presentedMusic
    }

    package var compactActivityGeometry: NotchGeometry {
        compactGeometry(for: compactActivity, companion: compactCompanion)
    }

    /// On the island's own display unless `base` is another display's.
    private func compactGeometry(for activity: NotchCompactActivity?, companion: NotchCompactActivity? = nil,
                                 base: NotchGeometry? = nil) -> NotchGeometry {
        var geometry = base ?? self.geometry
        if base == nil, showsCompactActivityPicker {
            let room = max(0, (geometry.maximumSurfaceWidth - NotchActivityPickerLayout.horizontalInset * 2
                               - geometry.cameraWidth) / 2)
            geometry.compactSideRoom = min(geometry.compactSideRoom ?? 0, room)
        }
        switch activity {
        case .music: return geometry.compactMusicGeometry
        case .timer:
            return geometry.compactTimerGeometry(showsDownloads: companion == .downloads,
                                                 wing: timerStripWing(for: companion, in: geometry))
        case .downloads:
            let name = services.downloads.first { $0.active && !$0.completed }?.name
            return geometry.compactDownloadGeometry(wing: NotchDownloadSupport.compactWing(for: name, in: geometry))
        case .agents: return geometry.compactAgentGeometry(wing: agentStripWing(in: geometry))
        case .watch: return geometry.compactWatchGeometry(wing: watchStripWing(in: geometry))
        case .calendar:
            return geometry.compactCalendarGeometry(wing: calendarStripWing(for: companion, in: geometry),
                                                    paired: companion != nil)
        // Its reading is a countdown like the timer's, so it takes the timer's wings.
        case .keepAwake: return geometry.compactTimerGeometry(showsDownloads: false, wing: keepAwakeStripWing(in: geometry))
        default: return geometry
        }
    }

    /// The reading's side: the reading, or the area's own picture when it
    /// has no text, with air beside the camera. The eye at the other end is
    /// never wider than the wing's floor (`NotchWatchSupport.stripWingRange`),
    /// which the island applies to both sides.
    private func watchStripWing(in geometry: NotchGeometry) -> CGFloat {
        let provisional = geometry.compactWatchGeometry(wing: NotchWatchSupport.stripWingRange.lowerBound)
        let size = NotchTimerSupport.stripTextSize(height: provisional.compactActivityContentHeight)
        let reading = services.watchShowsThumbnail ? NotchWatchSupport.thumbnailWidth
            : (services.watchHeadline as NSString).size(withAttributes: [
                .font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: .medium)
            ]).width.rounded(.up)
        let inset = provisional.compactReadingInset(textSize: size)
        return reading + inset + NotchTimerSupport.stripCameraGap
    }

    private func keepAwakeStripWing(in geometry: NotchGeometry) -> CGFloat {
        NotchKeepAwakeSupport.stripWing(until: services.keepAwakeEndDate, now: Date(),
                                        locale: Locale(identifier: L10n.shared.language.rawValue), in: geometry)
    }

    /// The wider of the two sides, measured with the strip's fonts and its
    /// clearance from the curve: alone, the event's title or its clock and
    /// the time beside it; paired, the event's dot and clock or the mark of
    /// what shares the island, with air beside the camera.
    private func calendarStripWing(for companion: NotchCompactActivity?, in geometry: NotchGeometry) -> CGFloat {
        guard let countdown = services.calendarCountdown else {
            return NotchGeometry.calendarWingRange.upperBound
        }
        // Measured at the narrowest wing the strip may take.
        let provisional = geometry.compactCalendarGeometry(wing: 0, paired: companion != nil)
        let inset = provisional.compactActivityEdgeInset(boxHeight: 9, radius: 0)
        if let companion {
            let sides = max(inset + calendarClockWidth, companionMarkWidth(companion, in: provisional))
                + NotchTimerSupport.stripCameraGap
            // A download keeps room for its percentage, as beside a timer.
            return companion == .downloads ? max(NotchDownloadSupport.companionWing, sides) : sides
        }
        func width(_ text: String, _ font: NSFont) -> CGFloat {
            (text as NSString).size(withAttributes: [.font: font]).width.rounded(.up)
        }
        let language = L10n.shared.language
        let trimmed = countdown.event.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let title = trimmed.isEmpty ? FeatureStrings.notchCalendar(language).untitled : trimmed
        let titleSide = NotchCalendarSupport.stripDotWidth + NotchCalendarSupport.stripTitleSpacing
            + width(title, .systemFont(ofSize: 11, weight: .semibold))
        // The widest clock the selected lead can show, so the island keeps its size
        // while the minutes count down.
        let clockSide = width(calendarClockShape, .monospacedDigitSystemFont(ofSize: 13, weight: .medium))
            + NotchCalendarSupport.stripClockSpacing
            + width(NotchCalendarSupport.timeText(countdown, locale: language.formattingLocale()),
                    .monospacedDigitSystemFont(ofSize: 11, weight: .medium))
        return inset + max(titleSide, clockSide)
    }

    /// The wider of the two sides, the timer's reading or what shares the
    /// island with it, drawn as the strip draws them, with the clearance
    /// from the silhouette's curve and air beside the camera.
    private func timerStripWing(for companion: NotchCompactActivity?, in geometry: NotchGeometry) -> CGFloat {
        let provisional = geometry.compactTimerGeometry(showsDownloads: false,
                                                        wing: NotchTimerSupport.stripWingRange.lowerBound)
        let height = provisional.compactActivityContentHeight
        let size = NotchTimerSupport.stripTextSize(height: height)
        let text = NotchTimerSupport.compactText(for: services.timerSession, at: services.timerNow,
                                                 locale: Locale(identifier: L10n.shared.language.rawValue))
        let reading = (NotchAgentSupport.readingShape(text) as NSString).size(withAttributes: [
            .font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: .medium)
        ]).width.rounded(.up) + provisional.compactReadingInset(textSize: size)
        return max(reading, companionMarkWidth(companion, in: provisional)) + NotchTimerSupport.stripCameraGap
    }

    /// The width of the mark at a strip's left end, the timer's own without a
    /// companion, drawn as `NotchCompanionMark` draws it, with its clearance
    /// from the silhouette's curve.
    private func companionMarkWidth(_ companion: NotchCompactActivity?, in provisional: NotchGeometry) -> CGFloat {
        let height = provisional.compactActivityContentHeight
        switch companion {
        case .music:
            return provisional.compactMusicArtworkSide + provisional.compactMusicArtworkInset
        case .agents:
            let working = Set(services.agentUsage.live.map(\.provider)).count
            return NotchAgentSupport.stripMarksWidth(working: working, in: provisional)
        case .calendar:
            return provisional.compactActivityEdgeInset(boxHeight: 9, radius: 0) + calendarClockWidth
        default:
            // Every mark the strip shows is about a square of its point size.
            let side = NotchTimerSupport.stripIconSize(height: height)
            return side + provisional.compactMarkInset(side: side)
        }
    }

    private var calendarClockShape: String {
        NotchCalendarSupport.countdownShape(leadTime: services.calendarCountdownLeadTime)
    }

    /// An event's dot and the widest clock its selected lead can show, so the island
    /// keeps its size while the minutes count down.
    private var calendarClockWidth: CGFloat {
        NotchCalendarSupport.stripDotWidth + NotchCalendarSupport.stripClockSpacing
            + (calendarClockShape as NSString).size(withAttributes: [
                .font: NSFont.monospacedDigitSystemFont(ofSize: 13, weight: .medium)
            ]).width.rounded(.up)
    }

    /// The wider of the two sides, the reading or the working agents' marks,
    /// with the clearance from the silhouette's curve that the strip keeps
    /// and air beside the camera.
    private func agentStripWing(in geometry: NotchGeometry) -> CGFloat {
        let provisional = geometry.compactAgentGeometry(wing: NotchAgentSupport.stripWingRange.lowerBound)
        let size = NotchAgentSupport.stripTextSize(height: provisional.compactActivityContentHeight)
        let shape = NotchAgentSupport.readingShape(NotchAgentSupport.stripReading(
            services.agentUsage, readout: NotchAgentSupport.readout(in: defaults),
            display: NotchAgentSupport.limitDisplay(in: defaults), focus: NotchAgentSupport.limitFocus(in: defaults), now: Date()))
        let width = (shape as NSString).size(withAttributes: [
            .font: NSFont.monospacedDigitSystemFont(ofSize: size, weight: .medium)
        ]).width
        let reading = width.rounded(.up) + provisional.compactReadingInset(textSize: size)
        // The marks on the other side, drawn as the strip draws them.
        let working = Set(services.agentUsage.live.map(\.provider)).count
        let marks = NotchAgentSupport.stripMarksWidth(working: working, in: provisional)
        return max(reading, marks) + NotchAgentSupport.stripCameraGap
    }

    package var musicShowsVolume: Bool { NotchSupport.showsMusicVolume(in: defaults) }

    package var expandedSize: CGSize {
        if showingSections, !editingSections {
            return geometry.sectionPickerSize(count: filteredSectionItems.count)
        }
        // The editor and a tool's own page fill the page: every tile of the
        // editor is in view for dragging, and a tool's page scrolls in it.
        if (showingSections && editingSections)
            || (extensionPage != nil && !showingAppPanel && selectedMetric == nil) {
            return pageSize(in: expandedGeometry, module: .tools, detail: false, panel: false, detailHeight: nil,
                            musicExtraHeight: 0, fileMediaHeight: nil, toolCount: nil, capturePreviewHeight: nil)
        }
        let musicExtras = NotchLyricsSupport.isEnabled(in: defaults) || NotchQueueSupport.isEnabled(in: defaults)
        return pageSize(in: expandedGeometry, module: showingAppPanel ? .tools : selected,
                        detail: selectedMetric != nil, panel: showingAppPanel,
                        detailHeight: selectedMetric == .fan ? fanDetailHeight : nil,
                        musicExtraHeight: musicExtras && musicDetailVisible ? geometry.musicExtrasHeight : 0,
                        fileMediaHeight: !choosingFileDropDestination && AppFeature.mediaTools.isAvailable(in: defaults)
                            && services.mediaPresented ? services.mediaContentHeight : nil,
                        toolCount: services.editingTools || services.activeUtility != nil
                            ? nil : services.visibleToolCount,
                        capturePreviewHeight: captureContent == nil ? nil : captureContentHeight)
    }

    /// The open island as Settings previews a section: at rest, with no
    /// detail, app panel, capture or media editor in front of the page.
    package func previewSize(for module: NotchModule) -> CGSize {
        pageSize(in: previewGeometry(for: module), module: module, detail: false, panel: false, detailHeight: nil, musicExtraHeight: 0,
                 fileMediaHeight: nil, toolCount: services.visibleToolCount, capturePreviewHeight: nil)
    }

    /// The island around a previewed section, with the top row its page has.
    /// Settings previews the island while it is off too, when the floating
    /// buttons are not read for it, so a preview reads them as it draws.
    package func previewGeometry(for module: NotchModule) -> NotchGeometry {
        var result = geometry.page(module, controls: NotchSupport.controls(in: defaults),
                                   sectionsButton: !NotchQuickAccessConfiguration.current().actions.contains(.explore))
        if result.pageTop == .wrapsCamera { result.pageTrailingControls = playerToggleCount }
        return result
    }

    /// The lyrics and queue toggles the player hands its row while a song
    /// plays, read as the page reads them.
    private var playerToggleCount: Int {
        guard services.playback != nil else { return 0 }
        var count = 0
        if defaults[Preferences.notchLyricsEnabled], AppFeature.notchLyrics.isAvailable(in: defaults) { count += 1 }
        if defaults[Preferences.notchQueueEnabled], AppFeature.notchQueue.isAvailable(in: defaults) { count += 1 }
        return count
    }

    /// The tallest island a preview can show: a page that fills the budget
    /// below its row.
    package var previewLargestSize: CGSize { previewGeometry(for: .calendar).expandedSize(module: .calendar) }

    private func pageSize(in geometry: NotchGeometry, module: NotchModule, detail: Bool, panel: Bool,
                          detailHeight: CGFloat?, musicExtraHeight: CGFloat, fileMediaHeight: CGFloat?, toolCount: Int?,
                          capturePreviewHeight: CGFloat?) -> CGSize {
        let controls = NotchControlGroups(NotchSupport.controls(in: defaults))
        return geometry.expandedSize(module: module, detail: detail, panel: panel, detailHeight: detailHeight,
                                     shortcutCount: controls.shortcuts.count,
                                     sliderCount: controls.levels.count, controlsHaveMusic: controls.music, musicHasContent: services.playback != nil,
                                     musicShowsVolume: musicShowsVolume,
                                     musicExtraHeight: musicExtraHeight, fileMediaHeight: fileMediaHeight,
                                     systemCards: NotchSupport.systemCardCount(hasBattery: hasBattery(),
                                                                               fans: services.systemSnapshot.fanSpeeds.count, in: defaults),
                                     toolCount: toolCount, capturePreviewHeight: capturePreviewHeight,
                                     timerHasSession: services.timerSession.hasSession,
                                     timerMode: services.timerSession.hasSession
                                        ? services.timerSession.mode : NotchTimerSupport.savedMode(in: defaults),
                                     agentsHeight: module == .agents && !detail && !panel
                                        ? (agentTab == .chat && Self.hasAgentsSlotTool()
                                            ? nil : agentsContentHeight(width: geometry.contentWidth)) : nil)
    }

    /// The AI page is as tall as the cards it shows; nil while the logs are
    /// first read, when the page fills the island with its progress.
    private func agentsContentHeight(width: CGFloat) -> CGFloat? {
        let usage = services.agentUsage
        // Added Codex accounts have cards before, or without, any log.
        let accounts = NotchAgentSupport.showsCodexAccounts(in: defaults)
            ? CodexProfileLimitsService.shared.states.map(\.id) : []
        let claudeProfile = AgentUsageService.shared.claudeProfile
        let claudeAccount = claudeProfile.isDefault ? nil : claudeProfile.id
        guard usage.loaded || !accounts.isEmpty else { return nil }
        // The same agents the page draws, so the island is sized for the tab shown.
        let providers = NotchAgentSupport.pageProviders(seen: usage.seen, filter: NotchAgentSupport.telemetryFilter(in: defaults),
                                                        cursorProjectsFound: usage.cursorProjectsFound,
                                                        hasCodexAccounts: !accounts.isEmpty,
                                                        hasClaudeAccount: claudeAccount != nil, in: defaults)
        let rows = providers.isEmpty ? []
            : NotchAgentSupport.pageRows(providers: providers, width: width, codexAccounts: accounts,
                                         claudeAccount: claudeAccount, snapshot: usage, in: defaults)
        return NotchAgentSupport.telemetryHeight(rows, limitRows: NotchAgentSupport.limitRows(usage.limits))
    }
    package var expandedGeometry: NotchGeometry {
        var result = geometry
        // Capture editing has a full toolbar whose actions must stay reachable.
        result.requiresFullWidthHeader = selected == .captures && captureActions != nil
            && !showingSections && !showingAppPanel && selectedMetric == nil
        result.pageTop = expandedPageTop
        if result.pageTop == .wrapsCamera { result.pageTrailingControls = playerToggleCount }
        // Under a preset each page takes the width it needs, up to the
        // preset's; the gallery, details, a tool's page and the empty island
        // keep the chosen width. The gallery, details and the empty island lead their
        // row with their own way back instead of the sections; a tool's page
        // keeps the sections button.
        if !showingSections, !showingAppPanel, selectedMetric == nil, extensionPage == nil, !hasNoSections {
            result.pageContentWidth = NotchLayout.naturalContentWidth(selected, controls: homeControls,
                                                                      within: geometry.contentWidth)
        }
        if showingSections || showingAppPanel || selectedMetric != nil || hasNoSections {
            result.sectionsButtonInRow = false
        }
        return result
    }
    /// The gallery keeps its search in the top row, a detail its way back
    /// and a tool's page the way to the sections; with no sections the
    /// island shows only how to add them.
    private var expandedPageTop: NotchPageTop {
        if showingSections || showingAppPanel || selectedMetric != nil || extensionPage != nil { return .row }
        return hasNoSections ? .none : selected.pageTop
    }
    /// A detail's title, the app panel's, or the island's own with no sections.
    package var detailTitle: String {
        if showingAppPanel { return "Vitruvian Atrium" }
        let language = L10n.shared.language
        guard let metric = selectedMetric else { return FeatureStrings.notch(language).title }
        // The fan card opens Fan Control, so its page shares that title.
        return metric == .fan ? FeatureStrings.fanControl(language).title : metric.title(L10n.shared.s)
    }
    package var contentSize: CGSize { expandedGeometry.contentSize(for: expandedSize) }
    package var usesGlassSurface: Bool {
        // The Command Bar keeps the island black, as its drop is: it changes
        // height with every keystroke, and the glass is drawn a frame behind
        // the shape, which showed rows outside it for that frame.
        (expanded && !showingCommandBar) || peeking || dragPlaceholder || noticeExpanded
            || (captureControls != nil && !captureControlsCollapsed)
    }

    /// The open capture controls, measured with their title's font.
    package var captureControlsLayout: NotchCaptureControlsLayout {
        NotchCaptureControlsLayout(
            geometry: geometry,
            titleWidth: NotchCaptureControlsLayout.titleWidth(FeatureStrings.screenshot(L10n.shared.language).screenCaptureTitle),
            capturesAudio: captureControls?.selectedTool.capturesAudio == true)
    }

    package var surfaceSize: CGSize {
        if let capsule = capsuleSurfaceSize { return capsule }
        if fullscreenCompact { return geometry.bareCutout }
        if captureControls != nil {
            if captureControlsCollapsed {
                return geometry.collapsedCaptureControls
            }
            return captureControlsLayout.size
        }
        if expanded { return showingCommandBar ? commandBarSurfaceSize : expandedSize }
        if dragPlaceholder { return geometry.dropPlaceholder }
        if let notice {
            guard noticeExpanded else { return geometry.noticeSize(wings: notice.wings(in: geometry)) }
            return geometry.notificationPreviewSize(
                contentHeight: notice.previewContentHeight(width: geometry.notificationPreviewContentWidth))
        }
        if peeking { return geometry.peek }
        if showsCompactActivityPicker { return compactActivityPickerLayout.size }
        if compactActivity != nil {
            var resting = compactActivityGeometry.compactActivitySize
            // A strip naming its song reaches further on its cover's side,
            // where the emphasis has the least room.
            let named = namedMusicWings
            if let named { resting.width += named.leading - named.trailing }
            return hoverEmphasized
                ? NotchHoverEmphasis.size(from: resting, geometry: geometry,
                                          reach: named.map { ($0.leading - $0.trailing) / 2 } ?? 0)
                : resting
        }
        let resting = geometry.restingSize(showsContent: idleContent != .none || mascotShows(on: geometry))
        return hoverEmphasized ? NotchHoverEmphasis.size(from: resting, geometry: geometry) : resting
    }

    /// How far the island's centre sits right of the camera's. Only a closed
    /// notice beside a camera, or the music strip naming its song, reaches
    /// further toward its wider side. A capsule runs its strips end to end.
    package var surfaceShift: CGFloat {
        guard !geometry.floats, !fullscreenCompact, captureControls == nil, !expanded, !dragPlaceholder else { return 0 }
        if let notice { return noticeExpanded ? 0 : geometry.noticeShift(notice.wings(in: geometry)) }
        return namedMusicWings.map { ($0.trailing - $0.leading) / 2 } ?? 0
    }

    /// The open island around the Command Bar: the bar's width within the
    /// island's margins, and its height below the camera.
    package var commandBarSurfaceSize: CGSize {
        let width = max(geometry.cameraWidth + 80, CommandBarLayout.width + NotchLayout.horizontalInset * 2)
        let height = geometry.safeContentTop + (commandBarHeight ?? CommandBarLayout.fieldHeight) + NotchLayout.bottomInset
        return CGSize(width: min(geometry.screen.width - 24, width), height: min(geometry.screen.height - 48, height))
    }

    /// A floating capsule's closed strips run from one round end to the
    /// other and are as wide as what they show. Open, peeking or choosing an
    /// activity, it takes the island's own sizes. Nil when the island hangs.
    private var capsuleSurfaceSize: CGSize? {
        guard geometry.floats, !fullscreenCompact, !expanded, !dragPlaceholder else { return nil }
        if captureControls != nil { return captureControlsCollapsed ? NotchCapsuleLayout.captureSurface(geometry: geometry) : nil }
        if let notice { return noticeExpanded ? nil : capsuleNoticeSize(notice) }
        if peeking || showsCompactActivityPicker { return nil }
        // At rest the charge or the allowance fits inside the bare capsule.
        let resting = compactActivity.map { capsuleStripSize(for: $0, companion: compactCompanion) }
            ?? geometry.restingSize(showsContent: false)
        return hoverEmphasized ? NotchHoverEmphasis.size(from: resting, geometry: geometry) : resting
    }

    /// The last banner's capsule. A banner replacing it keeps at least its
    /// width, so a burst of messages does not resize the island with each one.
    private var bannerCapsuleWidth: CGFloat = 0

    private func capsuleNoticeSize(_ notice: NotchNotice) -> CGSize {
        var size = capsuleNoticeSurface(notice)
        guard notice.notification != nil else { return size }
        if notice.minimumWings != .zero { size.width = max(size.width, bannerCapsuleWidth) }
        bannerCapsuleWidth = size.width
        return size
    }

    /// A notice's own capsule, which it keeps while the island closes around it.
    package func capsuleNoticeSurface(_ notice: NotchNotice) -> CGSize {
        let layout = NotchCapsuleLayout.self
        guard let content = notice.notification else {
            return layout.surface(content: layout.noticeContent(title: notice.title, detail: notice.detail,
                                                                level: notice.level != nil),
                                  maximum: layout.Maximum.notice, geometry: geometry)
        }
        return layout.surface(content: layout.notificationContent(title: content.compactTitle, message: content.compactDetail,
                                                                 geometry: geometry),
                              maximum: layout.Maximum.notification, geometry: geometry)
    }

    /// The closed strip an activity takes on its own: a capsule as wide as
    /// what it shows, or the hanging strip around the camera.
    package func compactStripSize(for activity: NotchCompactActivity, companion: NotchCompactActivity? = nil) -> CGSize {
        geometry.floats ? capsuleStripSize(for: activity, companion: companion)
            : compactGeometry(for: activity, companion: companion).compactActivitySize
    }

    /// Measured from what the capsule's views show, with their own measures,
    /// on the island's display unless `geometry` is another display's.
    private func capsuleStripSize(for activity: NotchCompactActivity, companion: NotchCompactActivity?,
                                  geometry: NotchGeometry? = nil) -> CGSize {
        // Only the island's own capsule is under the pointer. Its copies name a song as it starts.
        let ownDisplay = geometry == nil
        let named = capsuleMusicTitleShown || ownDisplay && musicStripNamesSong
        let geometry = geometry ?? self.geometry
        let layout = NotchCapsuleLayout.self
        let language = L10n.shared.language
        let download = services.downloads.first { $0.active && !$0.completed }
        let working = Set(services.agentUsage.live.map(\.provider)).count
        switch activity {
        case .music:
            let live = services.playback
            let shown = heldMusic ?? (ownDisplay ? musicStripStandIn(for: live) : nil)
            let playback = shown?.playback ?? live
            return layout.musicSurface(title: named
                                        ? playback?.track.title ?? FeatureStrings.radialMenu(language).mediaNowPlaying : nil,
                                       geometry: geometry)
        case .timer:
            return layout.timerSurface(reading: NotchTimerSupport.compactText(for: services.timerSession, at: services.timerNow,
                                                                              locale: Locale(identifier: language.rawValue)),
                                       companion: companion, workingAgents: working,
                                       downloadPercent: download?.fraction != nil, geometry: geometry, language: language,
                                       calendarLeadTime: services.calendarCountdownLeadTime)
        case .downloads:
            return layout.downloadSurface(name: download?.name ?? FeatureStrings.notchFiles(language).downloadsTitle,
                                          hasProgress: download?.fraction != nil, geometry: geometry, language: language)
        case .agents:
            let reading = NotchAgentSupport.stripReading(services.agentUsage, readout: NotchAgentSupport.readout(in: defaults),
                                                         display: NotchAgentSupport.limitDisplay(in: defaults),
                                                         focus: NotchAgentSupport.limitFocus(in: defaults), now: Date())
            return layout.agentSurface(reading: reading, working: working, geometry: geometry)
        case .calendar:
            guard let countdown = services.calendarCountdown else { return geometry.restingSize(showsContent: false) }
            if let companion {
                return layout.calendarPairSurface(companion: companion, workingAgents: working,
                                                  downloadPercent: download?.fraction != nil, geometry: geometry,
                                                  language: language, calendarLeadTime: services.calendarCountdownLeadTime)
            }
            return layout.calendarSurface(title: layout.calendarTitle(countdown, language: language),
                                          time: NotchCalendarSupport.timeText(countdown, locale: language.formattingLocale()),
                                          geometry: geometry, calendarLeadTime: services.calendarCountdownLeadTime)
        case .watch:
            return layout.watchSurface(reading: services.watchHeadline, thumbnail: services.watchShowsThumbnail,
                                       geometry: geometry)
        case .keepAwake:
            let reading = services.keepAwakeEndDate.map {
                NotchKeepAwakeSupport.compactText(until: $0, now: Date(), locale: Locale(identifier: language.rawValue))
            }
            return layout.keepAwakeSurface(reading: reading, geometry: geometry)
        }
    }

    package var presentationWindow: NSPanel? { panel }
    /// User actions can open the island even when automatic full-screen feedback is hidden.
    package var acceptsUserInteraction: Bool {
        running && !suspended && panel != nil
            && windowHost?.isConcealedForMissionControl != true
    }
    package var acceptsSystemFeedback: Bool {
        acceptsUserInteraction && !hiddenInFullscreen
    }
    package var showsSystemFeedback: Bool {
        acceptsSystemFeedback && (!hiddenUntilHover || NotchSupport.hiddenShowsActivity(in: defaults))
    }

    package var protectedWindowIDs: Set<CGWindowID> {
        islandWindowIDs.subtracting(captureVisibleWindowIDs)
    }

    package var captureVisibleWindowIDs: Set<CGWindowID> {
        ScreenshotCapturePolicy.islandCaptureWindowIDs(
            islandWindowIDs: islandWindowIDs,
            mainWindowID: panel.flatMap { $0.windowNumber > 0 ? CGWindowID($0.windowNumber) : nil },
            showsInCaptures: NotchSupport.showsInCaptures(in: defaults),
            showsCaptureTool: captureControls != nil || captureID.map(isCaptureVisible(id:)) == true)
    }

    /// The island's window and its copies on other displays, as shown.
    private var islandWindowIDs: Set<CGWindowID> {
        var ids = Set(mirrors.visibleWindowIDs)
        if let panel, panel.isVisible, panel.windowNumber > 0 { ids.insert(CGWindowID(panel.windowNumber)) }
        return ids
    }

    /// Every island window, whatever the "show in captures" preference says.
    /// Watch keeps them all out while it chooses and reads an area, since
    /// what it watches must never be the island itself.
    package var captureChromeWindowIDs: Set<CGWindowID> {
        running ? islandWindowIDs : []
    }

    package func syncWithPreferences() {
        screenRefresh.cancelPreferenceSync()
        guard NotchSupport.isEnabled(in: defaults) else { stop(); return }
        if !running {
            running = true
            installObservers()
        }
        syncShortcut()
        if !NotchTimerSupport.isEnabled(in: defaults) { services.stopTimer() }
        // A watch keeps reading while the island is away, as on the lock
        // screen, and says so with a notification if it cannot show itself.
        services.syncWatch()
        // Requested file work can continue while locked, but disabling its
        // feature must still cancel it before presentation resumes.
        services.syncFileTools()
        if !services.offersMediaDrop { endFileDrop() }
        // Paused while the island is away, the section still stops at once
        // when it is turned off.
        if !NotchAgentSupport.isEnabled(in: defaults) { services.stopAgentUsage() }
        guard !suspended else {
            if session.canRunTimer { services.syncTimer() }
            else { services.suspendTimer() }
            services.syncLockScreen(session)
            return
        }
        // Checked before any service starts, so each preference change while
        // the lid is closed does not start and stop them all again.
        guard screenIndex(in: displays()) != nil else { withdrawFromMissingScreen(); return }
        refreshModules()
        homeControls = NotchSupport.controls(in: defaults)
        services.syncDownloads()
        services.syncCalendar()
        services.syncNotifications()
        MainActor.assumeIsolated { services.syncAudioLevel() }
        services.syncAgentUsage()
        followsPointer = displayPreference == .pointer || displayPreference == .all
        showsOnAllDisplays = displayPreference == .all
        updateFullscreenDisplays()
        updateScreen()
        syncAppFullscreenMonitoring()
        syncPointerFollowing()
        syncGestures()
        services.syncTimer()
        services.syncAccessories()
        let signature = NotchEvent.allCases.map { String(NotchSupport.routes($0, in: defaults)) }.joined()
            + NotchSupport.idleContent(in: defaults).rawValue + String(NotchSupport.watchesMusicActivity(in: defaults))
            + String(NotchKeepAwakeSupport.showsActivity(in: defaults))
            + modules.map(\.rawValue).joined()
            + String(AppFeature.fanControl.isAvailable(in: defaults))
            + String(NotchSupport.routesShelf(in: defaults)) + String(NotchSupport.revealsShelfDrag(in: defaults))
            + String(NotchSupport.routesCaptureControls(in: defaults))
            + String(NotchMascotSupport.isEnabled(in: defaults))
        if signature != settingsSignature {
            settingsSignature = signature
            bindEvents()
            Self.collaborators.fileRoutingDidChange()
        }
        if !NotchSupport.routes(.capture, in: defaults), captureContent != nil {
            let fallback = captureFallback
            clearCapture()
            fallback?()
        }
        if captureControls != nil, !NotchSupport.routesCaptureControls(in: defaults) { cancelCaptureControls() }
        syncNoticeWithPreferences()
        syncVisibleConsumers()
        // Turning the companion on or off grows or folds the wings it rests
        // in, in view, as music arriving does, and so does hiding it in the
        // island when idle. Other preferences apply at once.
        let mascotEnabled = NotchMascotSupport.isEnabled(in: defaults)
        let mascotToggled = mascotWasEnabled.map { $0 != mascotEnabled } ?? false
        mascotWasEnabled = mascotEnabled
        let hidingToggled = syncMascotHiding(switchedOn: mascotToggled && mascotEnabled)
        if mascotToggled, !expanded { stageMascotEntrance(arriving: mascotEnabled) }
        refreshPresentation(animated: (mascotToggled || hidingToggled) && !expanded)
        syncMascotVisits()
        syncMascotSide()
        // Pages read their preferences as they draw, and a change that keeps
        // the island's size publishes nothing else: hiding a control left the
        // open island, and the preview in Settings, as they were.
        objectWillChange.send()
        Self.collaborators.feedbackRoutingDidChange()
    }

    /// Like a click on the closed island, the shortcut expands the capture
    /// controls while they are up and otherwise toggles the island. The controls
    /// cover the open page and hold collapsing off, so a plain toggle there
    /// would mark the island open behind them.
    package func toggleFromShortcut() {
        guard acceptsUserInteraction else { return }
        if captureControls != nil { expandCaptureControls(); return }
        toggle()
    }

    /// Registered whenever the island runs, including while it is away, so the
    /// shortcut's state does not flicker with the lid or the lock screen;
    /// `open` already refuses while the island is suspended. Any defaults write
    /// syncs again, so it also waits while another shortcut field is recording,
    /// as the window layout keys do.
    private func syncShortcut() {
        let shortcut = GlobalShortcut(storageValue: defaults[Preferences.notchShortcut]) ?? .notchDefault
        let failed = !hotkey.sync(enabled: NotchSupport.holdsShortcut(in: defaults) && !ShortcutCapture.isCapturing,
                                  shortcut: shortcut, storageKey: DefaultsKey.notchShortcut)
        if failed != shortcutRegistrationFailed { shortcutRegistrationFailed = failed }
    }

    private func refreshModules() {
        let updated = NotchSupport.modules(in: defaults)
        if modules != updated { modules = updated }
        let selection = modules.contains(selected) ? selected : modules.first ?? .controls
        if selected != selection { selected = selection }
        if let selectedMetric, !metricIsAvailable(selectedMetric) { self.selectedMetric = nil }
    }

    private func metricIsAvailable(_ metric: MetricDetailKind) -> Bool {
        MenuBarMetric.allCases.contains { $0.detailKind == metric && $0.feature.isAvailable(in: defaults) }
    }

    package func stop(restoreCapture: Bool = true) {
        screenRefresh.cancelPreferenceSync()
        hotkey.unregister()
        if shortcutRegistrationFailed { shortcutRegistrationFailed = false }
        services.stopLyrics()
        services.stopFileTools()
        services.stopAgentUsage()
        guard running else { return }
        running = false
        restingStatusSubscription = nil
        islandPanelSubscription = nil
        saidClosedTitle = nil
        services.stopTimer()
        services.stopAccessories()
        services.stopWatch()
        let cancelCapture = captureState.cancel
        endCaptureControls()
        cancelCapture?()
        let fallback = restoreCapture ? captureFallback : captureClose
        clearCapture()
        tearDownPresentation()
        services.closeLockScreen()
        observers.forEach { $0.0.removeObserver($0.1) }
        observers.removeAll()
        sessionTracker.stop()
        session = NotchSessionState()
        Self.collaborators.feedbackRoutingDidChange()
        Self.collaborators.fileRoutingDidChange()
        fallback?()
    }

    private func tearDownPresentation() {
        screenRefresh.cancelRelocation()
        screenRefresh.cancelScreenRefresh()
        stopAppFullscreenMonitoring()
        nextMascotVisitWork?.cancel(); nextMascotVisitWork = nil
        mascotVisitWork?.cancel(); mascotVisitWork = nil
        mascotStepBackWork?.cancel(); mascotStepBackWork = nil
        mascotVisit = nil
        // Hiding when idle counts its quiet while again once the island is back.
        mascotTuckWork?.cancel(); mascotTuckWork = nil
        mascotStepsAside = false
        mascotInBar = false
        commandBarHeight = nil
        if showingCommandBar {
            showingCommandBar = false
            commandBarDidClose()
        }
        captureControlsWork?.cancel(); captureControlsWork = nil
        musicDetailVisible = false
        pageLayers.removeAll()
        clipboardPinnedOnly = false
        panel?.handleScroll = nil
        gesture = NotchGestureSupport()
        sectionScroll = NotchSectionScroll()
        menuSpace.stop()
        geometry.compactSideRoom = nil
        hoverWork?.cancel(); hoverWork = nil
        noticeWork?.cancel(); noticeWork = nil
        endDeparture()
        finishMusicDeparture()
        presentedMusic = nil
        trackWork?.cancel(); trackWork = nil
        heldMusic = nil
        awaitsTrackNotice = false
        subscriptions.removeAll()
        eventBindings.unbind()
        stopPower()
        services.stopMusic()
        MainActor.assumeIsolated { services.stopAudioLevel() }
        services.hideCamera()
        services.suspendAccessories()
        services.stopDownloads()
        services.stopCalendar()
        services.stopNotifications()
        services.pauseAgentUsage()
        settingsSignature = ""
        expanded = false
        peeking = false
        dragPlaceholder = false
        endFileDrop()
        fileInteractionActive = false
        heldDrag = false
        shelfDragExitWork?.cancel(); shelfDragExitWork = nil
        selectedMetric = nil
        pinned = false
        noticeQueue.clear()
        showingAppPanel = false
        showingSections = false
        editingSections = false
        if extensionPage != nil { services.closeToolPanel() }
        extensionPage = nil
        lastExtensionPage = nil
        sectionQuery = ""
        highlightedSection = nil
        sectionRow = 0
        inside = false
        _ = endMusicStripHover(leaving: true)
        endMusicStripRequest()
        hoverEmphasized = false
        activitySelection = NotchActivitySelection()
        activityPickerMenuOpen = false
        hoverState = NotchHoverState()
        openedByHover = false
        pointerVisited = false
        removeEventMonitors()
        removeScreenEdgeClickMonitors()
        removeCaptureControlsClickThrough()
        removeHiddenHoverMonitors()
        removeHoverExitMonitors()
        removePointerMonitors()
        releaseMonitor()
        musicTitleWork?.cancel(); musicTitleWork = nil
        capsuleMusicTitleShown = false
        closeMirrors()
        windowHost?.close()
        windowHost = nil
        // Shown again, an island that follows the pointer starts on its display.
        displayID = nil
        syncPanelKey()
        hiddenInFullscreen = false
        fullscreen.forgetHidden()
    }

    /// Opening without a page shows what the closed island is already
    /// presenting: a mirrored banner, or an activity unless the user turned
    /// that off. Otherwise the reopening preference decides.
    /// `toolPage` is a tool's island page to open as the page, for a saved
    /// opening page or a last page that is one.
    package var reopeningDestination: (module: NotchModule, appPanel: Bool, sections: Bool, toolPage: ToolPanelHost.Key?) {
        if !expanded {
            let opensActivity = defaults[Preferences.notchOpensActivity]
            let activity = notice?.notificationID != nil ? NotchModule.notifications
                : opensActivity ? compactActivity?.module : nil
            if let activity, modules.contains(activity) { return (activity, false, false, nil) }
            // The rule is `NotchSupport.reopeningTarget`, which the
            // reopening picker in Settings shares.
            switch NotchSupport.reopeningTarget(returnHome: defaults[Preferences.notchReturnHome],
                                                saved: defaults[Preferences.notchHomeModule], sections: sections) {
            case .lastPage: break
            case .appPanel: return (modules.contains(.controls) ? .controls : modules.first ?? .controls, true, false, nil)
            case .explore: return (selected, false, true, nil)
            case .section(.module(let home)): return (home, false, false, nil)
            case .section(.tool(let tool)): return (selected, false, false, visibleIslandPanel(of: tool))
            }
            if let last = lastExtensionPage, services.islandPanels.contains(last) { return (selected, false, false, last) }
        }
        return (selected, false, false, nil)
    }

    package var reopeningModule: NotchModule {
        reopeningDestination.module
    }

    /// A compact strip opens its activity's page, as opening the island does:
    /// unless the user turned off opening the visible activity, in which case
    /// the reopening choice decides here too.
    package func openActivity(_ module: NotchModule) {
        let opensActivity = defaults[Preferences.notchOpensActivity]
        if opensActivity { open(module) } else { open() }
    }

    /// Opens the Calendar page scrolled to the countdown's event.
    package func openCountdownEvent() {
        services.revealCalendarEvent(services.calendarCountdown?.event.id)
        openActivity(.calendar)
        // Explore or an app panel opened in the page's place keeps no event
        // for a later visit to Calendar.
        if !expanded || selected != .calendar || showingSections || showingAppPanel { services.revealCalendarEvent(nil) }
    }

    /// A click on the closed island, the screen edge above it or a copy on
    /// another display: a countdown opens the Calendar page at its event.
    private func openFromClosedIsland() {
        if compactActivity == .calendar { openCountdownEvent() } else { open() }
    }

    /// `toolPage` opens a tool's island page as the page; refused, Explore
    /// opens in its place.
    package func open(_ module: NotchModule? = nil, pinned: Bool = false, takeFocus: Bool = true,
              appPanel: Bool = false, metric: MetricDetailKind? = nil, feedback: Bool = true, sections: Bool = false,
              toolPage: ToolPanelHost.Key? = nil) {
        guard NotchSupport.isEnabled(in: defaults), !suspended else { return }
        // The capture controls cover the open page and hold collapsing off, so
        // an island opened now would wait behind them and open by itself once
        // they end. Like a click on the closed island, opening expands them.
        if captureControls != nil { expandCaptureControls(); return }
        if !running || self.panel == nil { syncWithPreferences() }
        else { refreshModules() }
        guard let panel else { return }
        let reopening = reopeningDestination
        let useReopeningSurface = module == nil && toolPage == nil && !expanded && !appPanel && !sections && metric == nil
        let destination = module.flatMap { modules.contains($0) ? $0 : nil } ?? (toolPage == nil ? reopening.module : selected)
        let appPanel = appPanel || (useReopeningSurface && reopening.appPanel)
        var sections = sections || (useReopeningSurface && reopening.sections)
        if useReopeningSurface && reopening.appPanel { MainActor.assumeIsolated { services.showNormalMenuPanel() } }
        if useReopeningSurface && reopening.sections {
            sectionQuery = ""
            sectionRow = 0
            highlightedSection = .module(destination)
        }
        let metric = metric.flatMap { metricIsAvailable($0) ? $0 : nil }
        let pageBefore = extensionPage
        // Reopening has read it; whatever opens now is the last page next.
        lastExtensionPage = nil
        // A tool's page stays under Explore and comes back from it; any page
        // of the island's own, the app panel or a detail takes its place.
        let keepsToolPage = module == nil && expanded && !appPanel && metric == nil
        if let toolPage = toolPage ?? (useReopeningSurface ? reopening.toolPage : nil) {
            if extensionPage != toolPage, !openToolPage(toolPage) {
                // Refused: Explore, where the page was chosen, stays or comes back.
                // A search the person typed stays; the tile they chose is lit.
                if !showingSections {
                    sectionQuery = ""
                    sectionRow = 0
                }
                highlightedSection = .tool(toolPage.tool)
                sections = true
            } else {
                sections = false
            }
        } else if !keepsToolPage {
            closeExtensionPage()
        }
        let closesCommandBar = showingCommandBar
        let changesPresentation = !expanded || selected != destination || closesCommandBar || extensionPage != pageBefore
            || showingAppPanel != appPanel || selectedMetric != metric || showingSections != sections
        if changesPresentation, destination == .tools, extensionPage == nil, !appPanel, !sections, metric == nil {
            services.prepareTools()
        }
        MainActor.assumeIsolated { services.closeMenuPopover() }
        if !expanded, modules.contains(.clipboard) { services.rememberPasteTarget() }
        panel.acceptsKeyFocus = true
        hoverState.open()
        hoverWork?.cancel()
        // Entering a detail decides what lies behind it; switching details or
        // passing through the gallery keeps that answer.
        if !expanded {
            detailHasPage = false
            showsKeyboardFocus = false
            pointerVisited = false
        }
        else if appPanel || metric != nil, !showingAppPanel, selectedMetric == nil { detailHasPage = true }
        // Following the closed island ends the moment it opens, before a page
        // or a capture preview under the pointer can be told the pointer left.
        // An open page is followed again only from an exit report.
        if !expanded { removeHoverExitMonitors() }
        mutatePresentation(transitionContent: changesPresentation ? (expanded ? .replace : .reveal) : .none) {
            showingCommandBar = false
            showingAppPanel = appPanel
            showingSections = sections
            if !sections { editingSections = false }
            if selected != destination { selected = destination }
            if pinned { self.pinned = true }
            selectedMetric = metric
            peeking = false
            openedByHover = !takeFocus
            expanded = true
            // The open island covers a mirrored banner, and the inbox keeps
            // the message; a held one must not reappear after collapsing.
            if notice?.notificationID != nil { noticeWork?.cancel(); noticeWork = nil; noticeQueue.clear() }
        }
        inside = windowHost?.containsHover(pointer()) == true
        if inside { pointerVisited = true }
        installEventMonitors()
        syncVisibleConsumers()
        if takeFocus { windowHost?.takeKeyboard() }
        if feedback, changesPresentation { provideHapticFeedback() }
        if closesCommandBar { commandBarDidClose() }
    }

    package func collapse() {
        guard captureControls == nil, !heldDrag else { return }
        let closeCapture = detachCaptureIfClosingOnCollapse()
        let closesCommandBar = showingCommandBar
        hoverState.close(pointerInside: windowHost?.containsHover(pointer()) == true)
        pinned = false
        clipboardPinnedOnly = false
        hoverWork?.cancel(); hoverWork = nil
        if noticeExpanded { noticeWork?.cancel(); noticeWork = nil }
        // The tool's page closes below; reopening the last page opens it again.
        if expanded { lastExtensionPage = extensionPage }
        mutatePresentation(transitionContent: expanded || peeking || noticeExpanded ? .dismiss : .none) {
            if noticeExpanded { noticeQueue.clear() }
            expanded = false
            openedByHover = false
            pointerVisited = false
            peeking = false
            selectedMetric = nil
            showingAppPanel = false
            showingSections = false
            editingSections = false
            showingCommandBar = false
            sectionQuery = ""
            highlightedSection = nil
            sectionRow = 0
            extensionPage = nil
        }
        panel?.acceptsKeyFocus = false
        windowHost?.releaseKeyboard()
        if closesCommandBar { commandBarDidClose() }
        removeEventMonitors()
        syncVisibleConsumers()
        closeCapture?()
        services.closeToolPanel()
    }

    package func toggle() { expanded ? collapse() : open() }

    /// The island stays on screen, so only a manual resign takes its keyboard.
    /// While Vitruvian Atrium stays the active app (its Settings window is open, for
    /// example), that clears just the panel's own flag: AppKit keeps the island
    /// as its key window, typing still lands there, and a later makeKey()
    /// changes nothing, so a reopened Scratchpad gets no caret. The keyboard
    /// goes back to the app's frontmost regular window on this Space, as
    /// closing a window does.
    func resignPanelKey() {
        guard let panel else { return }
        panel.resignKey()
        guard NSApp.keyWindow === panel,
              NSWorkspace.shared.frontmostApplication?.processIdentifier == ProcessInfo.processInfo.processIdentifier,
              let next = NSApp.orderedWindows.first(where: {
                  $0 !== panel && $0.isVisible && $0.isOnActiveSpace && $0.canBecomeMain
              })
        else { return }
        next.makeKey()
    }

    package func setMusicDetailsVisible(_ visible: Bool) {
        guard visible != musicDetailVisible else { return }
        mutatePresentation { musicDetailVisible = visible }
    }

    /// The Pomodoro's readouts add a row to the timer's page, so choosing a
    /// mode can change the open island's height. The new mode fades in as a
    /// new page does while the island springs to its size. Left to the
    /// preference sync, the open island jumped there a moment later.
    package func selectTimerMode(_ mode: NotchTimerMode) {
        guard mode != NotchTimerSupport.savedMode(in: defaults) else { return }
        defaults[Preferences.notchTimerMode] = mode.rawValue
        refreshPresentation(transitionContent: .replace)
    }

    @discardableResult
    package func showClipboard(toggle: Bool = false) -> Bool {
        guard acceptsUserInteraction, NotchSupport.routesClipboardWindow(in: defaults) else { return false }
        if toggle, expanded, selected == .clipboard, !showingAppPanel, !showingSections, !showingCommandBar { collapse() }
        else { open(.clipboard) }
        return true
    }

    package func hover(_ entered: Bool) {
        guard running, !suspended, !hiddenAtRestInFullscreen || watchesHiddenHover else { removeHoverExitMonitors(); return }
        let point = pointer()
        let wasInside = inside
        let showedPicker = showsCompactActivityPicker
        inside = watchesHiddenHover ? geometry.contains(point, in: geometry.collapsed)
            && windowHost?.isConcealedForMissionControl == false
            : windowHost?.containsHover(point) == true || pointerOverChildWindow(point)
        hoverState.update(pointerInside: inside)
        if inside && (expanded || peeking) { pointerVisited = true }
        // The music strip names its song only while the pointer stays on the
        // island: leaving ends it, and a name left from before goes on return.
        let unnamesMusic = inside != wasInside && endMusicStripHover(leaving: !inside)
        // A full hover opening goes straight from its resting size to the page.
        // The activity picker replaces that opening and keeps its hover response.
        let opensOnHover = hoverOpeningEnabled && defaults[Preferences.notchHoverExpands]
            && !showsCompactActivityPicker
        let emphasize = inside && !hiddenInFullscreen && !hiddenUntilHover && !expanded && !peeking && !dragPlaceholder
            && notice == nil && captureControls == nil && !opensOnHover
            && !reducesMotion()
        if hoverEmphasized != emphasize || showedPicker != showsCompactActivityPicker || unnamesMusic {
            hoverEmphasized = emphasize
            // A song held on the island goes as the pointer leaves.
            if unnamesMusic { syncMenuSpaceMonitoring() }
            refreshPresentation()
        }
        defer { syncHoverExitMonitoring(entered: entered, point: point) }
        // Out of sight, hidden until hover or kept out of full screen, the
        // island hears every move on screen. A timed capture still attached
        // to it hears only the pointer reaching the island's place or leaving
        // it: each move told as an entry would hold its dismissal off for as
        // long as the island stays out of sight.
        if !watchesHiddenHover { captureHover?(entered) }
        else if inside != wasInside { captureHover?(inside) }
        if captureControls != nil {
            updateCaptureControlsHover(wasInside: wasInside)
            return
        }
        guard !pinned, !heldDrag, !keepsSurfaceOnPointerExit else {
            hoverWork?.cancel(); hoverWork = nil
            // A dialog or menu keeps the island, not a banner the pointer left.
            if !inside { releaseNotification() }
            return
        }
        // Overlapping tracking areas can report the same presence repeatedly.
        // Keep the first deadline until the pointer actually crosses the boundary.
        if inside == wasInside, let hoverWork, !hoverWork.isCancelled { return }
        hoverWork?.cancel(); hoverWork = nil
        // The visible choices replace automatic opening while several
        // activities compete. Clicking the strip still opens its full page.
        if showsCompactActivityPicker { return }
        if inside {
            if holdsNotification, let id = notice?.notificationID { holdNotification(id); return }
            guard !hoverState.suppressed, (notice == nil || hiddenUntilHover), !expanded, !peeking, !dragPlaceholder,
                  hoverOpeningEnabled else { return }
            if !hiddenInFullscreen, compactActivity != nil, compactActivityGeometry.compactActivityWingWidth > 0,
               !defaults[Preferences.notchHoverExpands] { return }
            let work = DispatchWorkItem { [weak self] in
                guard let self else { return }
                self.hoverWork = nil
                // An opening that is no longer eligible keeps any following:
                // an emphasis or a picker may still show, and the next move
                // decides whether it is still needed.
                guard self.running, !self.suspended, self.inside, !self.hoverState.suppressed,
                      !self.expanded, !self.peeking, !self.pinned, !self.heldDrag, !self.keepsWorkingSurface,
                      !self.showsCompactActivityPicker,
                      self.captureControls == nil, (self.notice == nil || self.hiddenUntilHover), !self.dragPlaceholder,
                      self.hoverOpeningEnabled,
                      self.windowHost?.blocksHoverReveal() == false,
                      self.geometry.contains(self.pointer(), in: self.watchesHiddenHover ? self.geometry.collapsed : self.surfaceSize) else { return }
                // Following the closed island ends as it opens or peeks.
                self.removeHoverExitMonitors()
                if self.defaults[Preferences.notchHoverExpands] {
                    self.open(takeFocus: false)
                } else {
                    self.mutatePresentation(transitionContent: .reveal) { self.peeking = true }
                    self.provideHapticFeedback()
                }
            }
            hoverWork = work
            let delay = NotchSupport.sanitizedHoverDelay(defaults[Preferences.notchHoverDelay])
            schedule(delay, work)
        } else if holdsNotification
                    || NotchSupport.closesOnPointerExit(expanded: expanded, peeking: peeking, pointerVisited: pointerVisited) {
            let work = DispatchWorkItem { [weak self] in
                guard let self else { return }
                self.hoverWork = nil
                guard self.running, !self.suspended, !self.inside,
                      self.windowHost?.containsHover(self.pointer()) != true,
                      !self.pointerOverChildWindow(self.pointer()) else { return }
                self.releaseNotification()
                // Keys typed in the island hold it, like an open menu: the
                // pointer drifting off mid-word must not close it.
                guard !self.pinned, !self.heldDrag, !self.keepsSurfaceOnPointerExit, self.captureControls == nil,
                      !self.showsKeyboardFocus,
                      !self.services.assistiveKeyboardOwns(self.pointer()),
                      NotchSupport.closesOnPointerExit(expanded: self.expanded, peeking: self.peeking, pointerVisited: self.pointerVisited) else { return }
                self.collapse()
            }
            hoverWork = work
            let delay = NotchSupport.closeDelay(in: defaults)
            schedule((expanded || noticeExpanded ? delay : 0.12), work)
        }
    }

    /// AppKit reports hover from the mouse moves it receives, and those can
    /// stop while the pointer crosses the transparent margin around the
    /// floating controls. One can even carry another window's coordinates.
    /// An exit can then arrive with the pointer still in that margin and be
    /// the last report. From such an exit until AppKit reports the pointer
    /// again, every move is checked here, so leaving still closes the island.
    /// The closed island's hover emphasis has the same gap, and worse: a fast
    /// pass up through the top edge to a display above can report its exit
    /// while the pointer still touches the island, or no exit at all. So while
    /// the emphasis shows or hover waits for an opening or reentry after an
    /// explicit close, moves are followed. A pointer at rest costs nothing.
    private func syncHoverExitMonitoring(entered: Bool, point: CGPoint) {
        // A timed capture stays attached to the closed island until its timer
        // ends, and each followed move would tell it the pointer left, which
        // restarts its dismissal under a pointer that came back to reopen it.
        let followsClosedHover = inside && !expanded && !peeking && notice == nil
            && (hoverWork?.isCancelled == false
                || hoverState.suppressed && hoverOpeningEnabled)
        // The music strip's name, or a song paused from its button, lasts
        // until the pointer leaves, with or without an emphasis to follow.
        let keepsMusicStrip = musicStripNamed || musicStripHeldSong != nil
        let watching = ((hoverEmphasized || followsClosedHover || keepsMusicStrip) && captureHover == nil
                || !entered && NotchSupport.closesOnPointerExit(expanded: expanded, peeking: peeking, pointerVisited: pointerVisited))
            && captureControls == nil && !pinned && !heldDrag && !hiddenUntilHover && !keepsSurfaceOnPointerExit
            // Once watching, a pointer that leaves and slips back unreported is still seen.
            && (hoverExitWatch.isWatching || windowHost?.containsHover(point) == true)
        guard watching else { removeHoverExitMonitors(); return }
        hoverExitWatch.start()
    }

    private func removeHoverExitMonitors() {
        hoverExitWatch.stop()
    }

    /// A mirrored banner the pointer can hold: on screen and not covered.
    /// Hidden mode keeps its notices out of reach, as the surface is not shown.
    private var holdsNotification: Bool {
        noticeQueue.holdable(canPresent: noticeCanPresent, hidden: hiddenUntilHover)
    }

    /// A mirrored banner waits under the pointer, as the native one does, and
    /// a deliberate hover opens its whole message in place.
    private func holdNotification(_ id: UUID) {
        noticeWork?.cancel(); noticeWork = nil
        guard !noticeExpanded, !hoverState.suppressed,
              defaults[Preferences.notchOpenOnHover] else { return }
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.hoverWork = nil
            guard self.running, !self.suspended, self.inside, !self.hoverState.suppressed, !self.pinned, !self.heldDrag,
                  !self.keepsWorkingSurface, self.holdsNotification, self.notice?.notificationID == id, !self.noticeExpanded,
                  self.defaults[Preferences.notchOpenOnHover],
                  self.geometry.contains(self.pointer(), in: self.surfaceSize) else { return }
            self.mutatePresentation(transitionContent: .reveal) { self.peeking = false; self.noticeQueue.open() }
            self.provideHapticFeedback()
        }
        hoverWork = work
        let delay = NotchSupport.sanitizedHoverDelay(defaults[Preferences.notchHoverDelay])
        schedule(delay, work)
    }

    /// Leaving closes an opened preview; a banner that was only held gets its
    /// full time again, so a quick pass over it never cuts it short.
    private func releaseNotification() {
        guard let notice, notice.notificationID != nil else { return }
        if noticeExpanded { dismissNotice() }
        else if noticeWork == nil { scheduleNoticeDismissal(after: notice.event.duration) }
    }

    private func syncNoticeWithPreferences() {
        guard !noticeQueue.survives(routes: { [defaults] in NotchSupport.routes($0, in: defaults) },
                                    hidden: hiddenUntilHover) else { return }
        dismissNotice()
    }

    private func scheduleNoticeDismissal(after duration: TimeInterval) {
        noticeWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.dismissNotice() }
        noticeWork = work
        schedule(duration, work)
    }

    /// The sections the person shows, the island's own and tools' island
    /// pages, in the person's order.
    package var sections: [NotchSectionItem] {
        NotchSupport.sectionOrder(live: modules.map(NotchSectionItem.module) + services.islandPanels.map { .tool($0.tool) },
                                  from: defaults[Preferences.notchModuleOrder])
    }

    /// The quick-access buttons the island shows: a tool's button only
    /// while the island lists its page.
    package var quickAccess: NotchQuickAccessConfiguration {
        NotchQuickAccessConfiguration.current(in: defaults, shownIslandTools: Set(services.islandPanels.map(\.tool)))
    }

    private var hasExtensionButton: Bool {
        NotchQuickAccessConfiguration.stored(in: defaults).actions.contains {
            if case .extensionPanel = $0 { return true }
            return false
        }
    }

    /// No section shows, of the island's own or tools': the island shows
    /// its empty page and no Explore button. A tool's page alone is a
    /// section, so it is never stranded behind the empty page.
    package var hasNoSections: Bool { sections.isEmpty }

    /// Every section there is to show, hidden ones too: the island's own
    /// whose feature is on, and every tool's island page.
    package var availableSectionItems: [NotchSectionItem] {
        let modules = NotchModule.allCases.filter { $0.isAvailable(in: defaults) }.map(NotchSectionItem.module)
        return NotchSupport.sectionOrder(live: modules + services.availableIslandPanels.map { .tool($0.tool) },
                                         from: defaults[Preferences.notchModuleOrder])
    }

    /// The sections the search finds, by their titles and names.
    package var filteredSectionItems: [NotchSectionItem] {
        NotchSupport.filteredItems(sections, query: sectionQuery) { item in
            let language = L10n.shared.language
            switch item {
            case .module(let module):
                let music = module == .music ? FeatureStrings.notch(language).music : ""
                return [module.title(language), module.rawValue, music].joined(separator: " ")
            case .tool(let tool):
                return [sectionTitle(item), tool.rawValue].joined(separator: " ")
            }
        }
    }

    /// A section's title: the island's own, or the tool's words.
    package func sectionTitle(_ item: NotchSectionItem) -> String {
        let language = L10n.shared.language
        switch item {
        case .module(let module): return module.title(language)
        case .tool(let tool):
            guard let key = services.availableIslandPanels.first(where: { $0.tool == tool }) else { return tool.rawValue }
            return services.islandPanelTitle(key, language: language)
        }
    }

    /// A tool's island page, when the person shows it.
    private func visibleIslandPanel(of tool: ToolID) -> ToolPanelHost.Key? {
        services.islandPanels.first { $0.tool == tool }
    }

    /// Saves the order Explore's editor leaves, through the island's rule,
    /// so a section not showing keeps its place.
    package func saveSectionOrder(_ items: [NotchSectionItem], installedTools: Set<ToolID>) {
        defaults[Preferences.notchModuleOrder] = NotchSupport.savedSectionOrder(
            afterMoving: items, previous: defaults[Preferences.notchModuleOrder], installedTools: installedTools)
        objectWillChange.send()
    }

    /// Shows or hides a section from Explore's editor: an island page's own
    /// switch and the hidden list, or a tool's switch in its detail.
    package func setSectionShown(_ item: NotchSectionItem, _ shown: Bool) {
        switch item {
        case .module(let module):
            NotchSupport.setModuleShown(module, shown, in: defaults)
            refreshModules()
            refreshPresentation()
        case .tool(let tool):
            services.setIslandPanelShown(tool, shown)
            islandPanelsChanged()
        }
    }

    package func searchSections(_ query: String) {
        guard sectionQuery != query, !editingSections else { return }
        mutatePresentation {
            sectionQuery = query
            highlightedSection = filteredSectionItems.first
        }
    }

    package func toggleSections() {
        guard captureControls == nil, !heldDrag else { return }
        if showingSections {
            open(appPanel: showingAppPanel, metric: selectedMetric)
        } else {
            sectionQuery = ""
            // The gallery opens from its top, stepping only as far as the
            // current section's row.
            sectionRow = 0
            highlightedSection = currentSection
            open(appPanel: showingAppPanel, metric: selectedMetric, sections: true)
        }
    }

    private var sectionRowLimits: (rows: Int, visible: Int) {
        let count = filteredSectionItems.count
        return (NotchSectionPaging.rows(count: count, columns: geometry.sectionColumns), geometry.sectionRows(count: count))
    }

    /// Keyboard moves and search results keep the highlighted tile's row in
    /// view, moving the gallery no further than that row needs.
    private func revealHighlightedSection() {
        guard let target = highlightedSection, let index = filteredSectionItems.firstIndex(of: target) else { return }
        let limits = sectionRowLimits
        let row = NotchSectionPaging.revealing(row: index / max(1, geometry.sectionColumns), first: sectionRow,
                                               rows: limits.rows, visible: limits.visible)
        if row != sectionRow { sectionRow = row }
    }

    /// Rest the gallery on `row`, within the rows it has.
    package func showSectionRow(_ row: Int) {
        // The editor shows every section at once and keeps the wheel still.
        guard !editingSections else { return }
        let limits = sectionRowLimits
        let next = NotchSectionPaging.clamped(row, rows: limits.rows, visible: limits.visible)
        guard next != sectionRow else { return }
        sectionRow = next
        provideHapticFeedback()
    }

    package func scrollSections(by rows: Int) { showSectionRow(sectionRow + rows) }

    private func handleSectionKey(_ event: NSEvent) -> Bool {
        guard showingSections,
              (panel?.firstResponder as? NSTextView)?.hasMarkedText() != true else { return false }
        let modifiers = event.modifierFlags.intersection([.command, .control, .option, .shift])
        if event.keyCode == 48, modifiers.isEmpty || modifiers == .shift {
            highlightedSection = NotchSupport.adjacentItem(to: highlightedSection, items: filteredSectionItems,
                                                           backwards: modifiers == .shift)
            return true
        }
        guard modifiers.isEmpty else { return false }
        if event.keyCode == 36 || event.keyCode == 76 {
            if let target = highlightedSection, filteredSectionItems.contains(target) { selectSection(target) }
            return true
        }
        let direction: QuickToolsSupport.GridDirection
        switch event.keyCode {
        case 123 where sectionQuery.isEmpty: direction = .left
        case 124 where sectionQuery.isEmpty: direction = .right
        case 125: direction = .down
        case 126: direction = .up
        default: return false
        }
        let sections = filteredSectionItems
        guard !sections.isEmpty else { return true }
        // While typing, the side arrows keep editing the query and the
        // vertical pair steps through the matches in order.
        guard sectionQuery.isEmpty else {
            highlightedSection = NotchSupport.adjacentItem(to: highlightedSection, items: sections,
                                                           backwards: direction == .up)
            return true
        }
        let index = highlightedSection.flatMap { sections.firstIndex(of: $0) } ?? 0
        highlightedSection = sections[QuickToolsSupport.gridIndex(after: index, count: sections.count,
                                                                   flow: .rows(columns: geometry.sectionColumns),
                                                                   direction: direction)]
        return true
    }

    /// The floating pad's tab shortcuts work on its page too. With one pad
    /// left, Command-W closes the island the way it hides the pad.
    private func handleScratchpadKey(_ event: NSEvent) -> Bool {
        guard selected == .scratchpad, extensionPage == nil, !showingAppPanel, !showingSections, selectedMetric == nil
        else { return false }
        let commandOnly = event.modifierFlags.intersection([.command, .control, .option]) == .command
        let shift = event.modifierFlags.contains(.shift)
        guard let action = ScratchpadFocusedShortcut.action(charactersIgnoringModifiers: event.charactersIgnoringModifiers,
                                                               commandOnly: commandOnly,
                                                               shift: shift,
                                                               canCreatePad: services.canCreatePad,
                                                               canClosePad: services.canClosePad) else {
            // At the tab limit Command-T still belongs to the pad, not the text.
            return commandOnly && !shift && event.charactersIgnoringModifiers?.lowercased() == "t"
        }
        switch action {
        case .createPad: services.createPad(defaultName: FeatureStrings.scratchpad(L10n.shared.language).pageTitle)
        case .closeSelectedPad: scratchpadCloseSerial += 1
        case .hidePad: collapse()
        case .find: requestScratchpadFind(.showFindInterface)
        case .findNext: requestScratchpadFind(.nextMatch)
        case .findPrevious: requestScratchpadFind(.previousMatch)
        }
        return true
    }

    /// The editor lives in the view, so the request goes out as a serial and
    /// the view reads which of the finder's actions it was for.
    private func requestScratchpadFind(_ action: NSTextFinder.Action) {
        scratchpadFindAction = action
        scratchpadFindSerial += 1
    }

    private func handleClipboardPasteKey(_ event: NSEvent) -> Bool {
        guard selected == .clipboard, extensionPage == nil, !showingAppPanel, !showingSections, selectedMetric == nil
        else { return false }
        let commandOnly = event.modifierFlags.intersection([.command, .control, .option, .shift]) == .command
        guard let index = NotchClipboardPastePress.index(keyCode: event.keyCode, commandOnly: commandOnly)
        else { return false }
        clipboardPastePress = NotchClipboardPastePress(serial: (clipboardPastePress?.serial ?? 0) &+ 1, index: index)
        return true
    }

    package func activateQuickAction(_ action: NotchQuickAction) {
        guard NotchSupport.isEnabled(in: defaults) else { return }
        // Core cannot see the tools, so it calls their buttons unavailable;
        // the island knows which pages it shows.
        if case .extensionPanel(let tool) = action {
            if let key = visibleIslandPanel(of: tool) { openExtensionSection(key) }
            return
        }
        guard action.isAvailable() else { return }
        switch action {
        case .explore: toggleSections()
        case .settings: openSettings()
        case .pin: pinned.toggle()
        case .module(let module): select(module)
        case .extensionPanel: break
        case .control(let item):
            switch item {
            case .keepAwake: services.toggleKeepAwake()
            case .microphone: services.toggleMicrophone()
            case .screenshot: perform { [services] in services.captureScreenshot() }
            case .recording: perform { [services] in services.toggleRecording() }
            case .speedTest: showMetric(.network)
            case .panel: openAppPanel()
            case .mixer: select(.mixer)
            case .music: select(.music)
            case .timer: select(.timer)
            case .calendar: select(.calendar)
            case .commandBar: perform { [services] in services.showCommandBar() }
            case .scratchpad: openScratchpad()
            case .volume, .brightness, .keyboardLight: select(.controls)
            }
        }
    }

    package func select(_ module: NotchModule) {
        guard modules.contains(module) else { return }
        open(module)
    }

    /// Opens a section from Explore, the keyboard or a button: one of the
    /// island's own pages, which closes a tool's page, or a tool's page.
    package func selectSection(_ item: NotchSectionItem) {
        switch item {
        case .module(let module): select(module)
        case .tool(let tool):
            guard let key = visibleIslandPanel(of: tool) else { return }
            openExtensionSection(key)
        }
    }

    /// Opens a tool's island page as the island's page. Refused by its
    /// tool, the island shows Explore.
    package func openExtensionSection(_ key: ToolPanelHost.Key) {
        guard services.islandPanels.contains(key) else { return }
        open(toolPage: key)
    }

    /// The host opens a page without closing the one there, and keeps one
    /// already open as it is: the old page closes first.
    private func openToolPage(_ key: ToolPanelHost.Key) -> Bool {
        closeExtensionPage()
        guard services.openIslandToolPanel(key) else { return false }
        extensionPage = key
        lastExtensionPage = nil
        return true
    }

    private func closeExtensionPage() {
        guard extensionPage != nil else { return }
        extensionPage = nil
        services.closeToolPanel()
    }

    private func syncCurrentSection() {
        let current = extensionPage.map { NotchSectionItem.tool($0.tool) } ?? .module(selected)
        if currentSection != current { currentSection = current }
    }

    /// A tool's island page opened, closed, was shown or hidden, or went
    /// with its tool. The page the island shows going (the tool ended, was
    /// held, switched off, removed or hidden) leaves Explore, or the
    /// island's empty page when no section is left.
    package func islandPanelsChanged() {
        guard running else { return }
        if let last = lastExtensionPage, !services.islandPanels.contains(last) { lastExtensionPage = nil }
        objectWillChange.send()
        guard let page = extensionPage, services.openToolPanel != page || !services.islandPanels.contains(page) else {
            // A tool's quick-access button comes and goes with its page.
            if expanded, showingSections || hasExtensionButton { refreshPresentation() }
            return
        }
        extensionPage = nil
        if services.openToolPanel == page { services.closeToolPanel() }
        guard expanded, !showingSections, !showingAppPanel, selectedMetric == nil else {
            refreshPresentation()
            return
        }
        if sections.isEmpty {
            open(feedback: false)
        } else {
            sectionQuery = ""
            sectionRow = 0
            highlightedSection = sections.first
            open(feedback: false, sections: true)
        }
    }

    /// The pad lives in the island when its page is on; otherwise the
    /// shortcut opens the floating pad as it always did.
    package func openScratchpad() {
        if !showScratchpad() { perform { [services] in services.showScratchpad() } }
    }

    @discardableResult
    package func showScratchpad(toggle: Bool = false) -> Bool {
        guard NotchSupport.routesScratchpad(in: defaults), acceptsUserInteraction else { return false }
        if toggle, expanded, selected == .scratchpad, !showingAppPanel, !showingSections, !showingCommandBar,
           selectedMetric == nil, windowHost?.hasKeyboard == true { collapse() }
        else { open(.scratchpad) }
        return true
    }

    package func openAppPanel(toggle: Bool = false) {
        if toggle, expanded, showingAppPanel, !showingSections, !showingCommandBar { collapse(); return }
        MainActor.assumeIsolated { services.showNormalMenuPanel() }
        open(.controls, appPanel: true)
        // The toggling route is the menu bar's. Opened from there, the panel
        // has nothing behind it and closes on Escape, like the menu panel.
        if toggle { detailHasPage = false }
    }

    package func openQuickPanel(toggle: Bool = false) -> Bool {
        guard NotchSupport.routesQuickPanel(in: defaults), acceptsUserInteraction else { return false }
        if toggle, expanded, selected == .tools, !showingSections, !showingCommandBar { collapse() }
        else { open(.tools) }
        return true
    }

    package func openShelf(toggle: Bool = false) -> Bool {
        guard NotchSupport.routesShelf(in: defaults), acceptsUserInteraction else { return false }
        if toggle, expanded, selected == .files, !showingSections, !showingCommandBar { collapse() }
        else { open(.files) }
        return true
    }

    package func showMetric(_ metric: MetricDetailKind, toggle: Bool = false) {
        guard metricIsAvailable(metric) else { return }
        if toggle, expanded, selectedMetric == metric, !showingSections, !showingCommandBar { collapse(); return }
        open(.system, metric: metric)
        // A metric opened from its menu bar item closes on Escape, like the popover.
        if toggle { detailHasPage = false }
    }

    /// Fan Control is a single card, so its detail fits the card instead of
    /// opening a tall, mostly empty page. A taller card still scrolls in it.
    package func updateFanDetailHeight(_ height: CGFloat) {
        guard expanded, selectedMetric == .fan, !showingAppPanel, !showingSections,
              height.isFinite, height > 0 else { return }
        let measured = ceil(height)
        guard fanDetailHeight != measured else { return }
        fanDetailHeight = measured
        refreshPresentation()
    }

    package func goBack() {
        let changesPresentation = selectedMetric != nil || showingAppPanel
        mutatePresentation(transitionContent: changesPresentation ? .replace : .none) { selectedMetric = nil; showingAppPanel = false }
        syncVisibleConsumers()
        if changesPresentation { provideHapticFeedback() }
    }

    /// Escape steps back one level: a detail returns to its page as the Back
    /// button does, a page closes the layer it shows, and the island closes
    /// once nothing lies behind.
    private func stepBack() {
        guard captureControls == nil, !heldDrag else { return }
        if showingAppPanel || selectedMetric != nil {
            if detailHasPage { goBack() } else { collapse() }
        } else if extensionPage == nil, let close = pageLayers[selected] {
            close()
        } else {
            collapse()
        }
    }

    /// A page reports the layer it shows over its content with how to close
    /// it, and nil once the layer or the page is gone.
    package func setPageLayer(_ module: NotchModule, close: (() -> Void)?) {
        pageLayers[module] = close
    }

    package func provideHapticFeedback() {
        guard acceptsUserInteraction, panel?.isVisible == true, NotchSupport.usesHapticFeedback(in: defaults) else { return }
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .default)
    }

    package func fileDragChanged(_ active: Bool, internalDrag: Bool = false) {
        guard running, !suspended, internalDrag || NotchSupport.routesShelf(in: defaults) else { return }
        heldDrag = active && internalDrag
        if !heldDrag { shelfDragExitWork?.cancel(); shelfDragExitWork = nil }
        if active, !internalDrag, NotchSupport.revealsShelfDrag(in: defaults), !expanded {
            mutatePresentation { dragPlaceholder = true; peeking = false }
        } else if !active {
            mutatePresentation { dragPlaceholder = false }
            inside = windowHost?.containsHover(pointer()) == true
            if !inside, !pinned { hover(false) }
        }
        // The companion in the drop hint watches the file come.
        if active, dragPlaceholder, NotchMascotSupport.isEnabled(in: defaults) {
            NotificationCenter.default.post(name: .notchMascotDragMoved, object: nil)
        }
    }

    /// A tile dragged out of the island's shelf is usually headed for
    /// something the open island covers, such as a browser's tabs. Once it
    /// stays out for the close delay, the island closes for the rest of the
    /// drag, unless it is pinned; coming back in first keeps it open.
    package func shelfDragMoved(to point: CGPoint) {
        // AppKit reports every move of the drag, so the cheap checks go first.
        guard heldDrag, expanded, !pinned, windowHost?.containsHover(point) != true,
              !pointerOverChildWindow(point), !keepsWorkingSurface else {
            shelfDragExitWork?.cancel(); shelfDragExitWork = nil
            return
        }
        guard shelfDragExitWork == nil else { return }
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.shelfDragExitWork = nil
            guard self.heldDrag, self.expanded, !self.pinned, !self.keepsWorkingSurface,
                  self.windowHost?.containsHover(self.pointer()) != true,
                  !self.pointerOverChildWindow(self.pointer()) else { return }
            // The drag goes on, and ends, without an island to hold open.
            self.heldDrag = false
            self.collapse()
        }
        shelfDragExitWork = work
        schedule(NotchSupport.closeDelay(in: defaults), work)
    }

    package func presentCaptureControls(_ options: ScreenCaptureSelectionOptions, cancel: @escaping () -> Void) {
        guard acceptsSystemFeedback else { cancel(); return }
        let closeCapture = detachCaptureIfClosingOnCollapse()
        pinned = false
        // The controls wait compact around the camera, clear of what is being
        // captured, and open while the pointer rests on them.
        captureState.begin(options, cancel: cancel)
        options.onSelectionProgressChange = { [weak self, weak options] active in
            guard let self, let options, self.captureControls === options else { return }
            self.setCaptureSelectionInProgress(active)
        }
        captureControlsSubscription = options.$selectedTool.dropFirst()
            .receive(on: DispatchQueue.main).sink { [weak self] _ in
                self?.objectWillChange.send()
                self?.refreshPresentation()
                self?.updateCaptureControlsClickThrough()
                self?.scheduleCaptureControlsCollapse()
            }
        // A Command Bar open in the island closes with it, or it would keep
        // the island's keys while the controls are up.
        let closesCommandBar = showingCommandBar
        showingCommandBar = false
        expanded = false
        showingSections = false
        editingSections = false
        if extensionPage != nil { lastExtensionPage = extensionPage }
        closeExtensionPage()
        peeking = false
        noticeQueue.clear()
        hoverWork?.cancel()
        if closesCommandBar { commandBarDidClose() }
        removeEventMonitors()
        panel?.acceptsKeyFocus = true
        panel?.level = NSWindow.Level(rawValue: Int(CGShieldingWindowLevel()) + 1)
        refreshPresentation()
        // A pointer already resting there has not hovered them; it leaves and
        // comes back before they open.
        hoverState.close(pointerInside: windowHost?.containsHover(pointer()) == true)
        panel?.orderFrontRegardless()
        windowHost?.takeKeyboard()
        installCaptureControlsClickThrough()
        syncVisibleConsumers()
        closeCapture?()
    }

    package func collapseCaptureControls() {
        guard captureControls != nil else { return }
        captureControlsWork?.cancel(); captureControlsWork = nil
        hoverWork?.cancel(); hoverWork = nil
        hoverState.close(pointerInside: windowHost?.containsHover(pointer()) == true)
        captureControls?.hasFocusedControl = false
        captureState.collapse()
        refreshPresentation(animated: !captureSelectionInProgress)
        updateCaptureControlsClickThrough()
    }

    package func expandCaptureControls() {
        guard captureState.canExpand else { return }
        hoverWork?.cancel(); hoverWork = nil
        hoverState.open()
        captureState.expand()
        refreshPresentation()
        windowHost?.takeKeyboard()
        updateCaptureControlsClickThrough()
    }

    private func setCaptureSelectionInProgress(_ active: Bool) {
        guard captureControls != nil else { return }
        captureState.setSelectionInProgress(active)
        if active { collapseCaptureControls() }
        else {
            refreshPresentation()
            updateCaptureControlsClickThrough()
        }
    }

    /// Open controls close soon after the pointer leaves them. Opened with the
    /// pointer elsewhere, from the keyboard, they wait long enough for a
    /// control to take focus, which then keeps them open.
    package func scheduleCaptureControlsCollapse(after delay: TimeInterval = 3) {
        captureControlsWork?.cancel(); captureControlsWork = nil
        guard let options = captureControls,
              captureState.mayCollapse(focused: options.hasFocusedControl, pointerInside: inside) else { return }
        let work = DispatchWorkItem { [weak self, weak options] in
            guard let self, let options, self.captureControls === options else { return }
            self.captureControlsWork = nil
            guard !self.trackingMenu, self.panel?.attachedSheet == nil,
                  self.captureState.mayCollapse(focused: options.hasFocusedControl,
                                                pointerInside: self.windowHost?.containsHover(self.pointer()) == true)
            else { return }
            self.collapseCaptureControls()
        }
        captureControlsWork = work
        schedule(delay, work)
    }

    private func updateCaptureControlsHover(wasInside: Bool) {
        guard let options = captureControls else { return }
        switch captureState.hoverResponse(inside: inside, wasInside: wasInside,
                                          closingPending: captureControlsWork != nil,
                                          openingPending: hoverWork.map { !$0.isCancelled } == true,
                                          suppressed: hoverState.suppressed) {
        case .none: return
        case .keepOpen: captureControlsWork?.cancel(); captureControlsWork = nil; return
        case .closeSoon: scheduleCaptureControlsCollapse(after: NotchQuickAccessLayout.hoverExitDelay); return
        case .closeLater: scheduleCaptureControlsCollapse(); return
        case .cancelOpening: hoverWork?.cancel(); hoverWork = nil; return
        case .openSoon: hoverWork?.cancel(); hoverWork = nil
        }
        let work = DispatchWorkItem { [weak self, weak options] in
            guard let self, let options, self.captureControls === options else { return }
            self.hoverWork = nil
            guard self.captureControlsCollapsed, !self.captureSelectionInProgress,
                  !self.hoverState.suppressed,
                  self.windowHost?.containsHover(self.pointer()) == true else { return }
            self.expandCaptureControls()
        }
        hoverWork = work
        schedule(0.25, work)
    }

    /// The capture-controls window covers the top center of the screen, over
    /// the selection surface. Only its visible controls should catch the
    /// mouse; everywhere else the click falls through to the selection beneath,
    /// so a region under the notch can still be dragged or a window clicked.
    private func updateCaptureControlsClickThrough() {
        guard let panel, captureControls != nil else { return }
        let point = pointer()
        // A collapsing animation still reserves the old window frame. Only
        // the compact target should own clicks while that space is released.
        let overControls = captureState.takesMouse(overWindow: windowHost?.contains(point) == true,
                                                   overHoverArea: windowHost?.containsHover(point) == true)
        windowHost?.setMouseEventsIgnored(!overControls)
        // While the panel catches the mouse it is the window under the pointer
        // across its whole frame, transparent parts included, so it must be the
        // one reporting the move that leaves the controls; otherwise the next
        // click there would be swallowed. Away from the controls the selection
        // surface reports every move itself, and the panel stays quiet.
        if panel.acceptsMouseMovedEvents != overControls { panel.acceptsMouseMovedEvents = overControls }
        hover(overControls)
    }

    private func installCaptureControlsClickThrough() {
        guard !captureControlsWatch.isWatching else { return }
        // The selection surface below is this app's own window and already
        // tracks the pointer, so watching this app sees every move that could
        // reach a control. Watching the others would add a second, system-wide
        // stream of every move at the mouse's full rate, and asking the key
        // panel for moved events on top of that starved the selector: with
        // both installed it received fewer events and trailed the pointer.
        captureControlsWatch.start()
        updateCaptureControlsClickThrough()
    }

    private func removeCaptureControlsClickThrough() {
        captureControlsWatch.stop()
        windowHost?.setMouseEventsIgnored(false)
        panel?.acceptsMouseMovedEvents = false
    }

    private func missionControlDidRestore() {
        if captureControls != nil { updateCaptureControlsClickThrough() }
        else { hover(windowHost?.containsHover(pointer()) == true) }
        // A pointer that crossed displays during Mission Control is followed now.
        schedulePointerFollow()
    }

    package func endCaptureControls() {
        guard captureControls != nil else { return }
        captureControlsWork?.cancel(); captureControlsWork = nil
        hoverWork?.cancel(); hoverWork = nil
        captureControls?.onSelectionProgressChange = nil
        geometry.compactSideRoom = nil
        captureState.end()
        captureControlsSubscription = nil
        removeCaptureControlsClickThrough()
        panel?.level = NotchPanel.normalLevel
        panel?.acceptsKeyFocus = false
        windowHost?.releaseKeyboard()
        refreshPresentation()
        syncVisibleConsumers()
    }

    package func cancelCaptureControls() { captureState.cancel?() }

    package func openSettings() {
        openSettings(showing: nil)
    }

    /// Opens the Dynamic Island settings, on one section's options when
    /// one is named.
    package func openSettings(showing module: NotchModule?) {
        collapse()
        if let module { services.showSettingsModule(module) } else { services.openNotchSettings() }
        MainActor.assumeIsolated { services.openSettingsWindow() }
    }

    package func perform(_ action: @escaping @MainActor () -> Void) {
        collapse()
        if let windowHost { windowHost.whenSettled(action) }
        else { DispatchQueue.main.async { action() } }
    }

    package var canAcceptFileDrop: Bool {
        fileDrop.canAccept
    }

    /// Whether the island takes this drag. File drags are left to an open
    /// media card in the island, which takes them directly.
    package func canAcceptFileDrop(_ pasteboard: NSPasteboard) -> Bool {
        fileDrop.canAccept(pasteboard)
    }

    /// Where on the open island the media tools take a drop.
    private var mediaDropArea: CGRect {
        NotchFileToolsSupport.mediaDropArea(in: expandedGeometry, size: surfaceSize)
    }

    package func beginFileDrop(_ pasteboard: NSPasteboard) {
        fileDrop.begin(pasteboard)
    }

    @discardableResult
    package func updateFileDrop(at point: CGPoint) -> Bool {
        fileDrop.update(at: point)
    }

    package func endFileDrop() {
        fileDrop.end()
    }

    package func keepFileInteractionOpen(_ active: Bool) {
        fileInteractionActive = active
        hover(false)
    }

    package func accept(_ pasteboard: NSPasteboard) -> Bool {
        fileDrop.accept(pasteboard)
    }

    /// A drop landed: the island no longer holds the drag or its placeholder.
    private func fileDropLanded() {
        heldDrag = false
        dragPlaceholder = false
    }

    @discardableResult
    package func show(_ incoming: NotchNotice) -> Bool {
        guard showsSystemFeedback, NotchSupport.routes(incoming.event, in: defaults),
              noticeQueue.admits(incoming.event) else { return false }
        noticeWork?.cancel(); noticeWork = nil
        let arrival = noticeQueue.arrival(of: incoming, in: geometry, canPresent: noticeCanPresent,
                                          pointerOver: windowHost?.containsHover(pointer()) == true)
        let mascotFrom = mascotNoticeBridgeStart(for: arrival.notice)
        noticeFitsInPlace = arrival.fitsInPlace
        mutatePresentation(transitionContent: arrival.transition) {
            noticeQueue.show(arrival)
        }
        if let mascotFrom { bridgeMascotIntoNotice(arrival.notice, from: mascotFrom) }
        // A banner arriving under the pointer is held at once, whether the
        // pointer was already inside or an opening was pending.
        if let id = incoming.notificationID, holdsNotification, windowHost?.containsHover(pointer()) == true {
            hoverWork?.cancel(); hoverWork = nil
            inside = true
            holdNotification(id)
        } else {
            scheduleNoticeDismissal(after: incoming.event.duration)
        }
        return true
    }

    /// The strip keeps its outgoing button until another notice or page takes its place.
    package var stripNotice: NotchNotice? {
        notice ?? (expanded || peeking ? nil : departingNotice)
    }

    package func activateNotice(_ selectedNotice: NotchNotice, fromEdgePress: Bool = false) {
        guard acceptsSystemFeedback, noticeCanPresent, NotchSupport.routes(selectedNotice.event, in: defaults)
        else { return }
        let shown = stripNotice
        guard shown?.clickTarget == selectedNotice.clickTarget
            || (fromEdgePress && shown == nil) else { return }
        if let id = selectedNotice.notificationID {
            guard services.openingNotification == nil else { return }
            // The pointer stays where the banner was; like a click on the
            // island itself, this must not turn into a hover opening.
            settleNotificationHover()
            let event = selectedNotice.event
            services.openNotification(id) { [weak self] result in
                guard let self, self.acceptsSystemFeedback, self.noticeCanPresent,
                      NotchSupport.routes(event, in: self.defaults),
                      self.stripNotice == nil || self.stripNotice?.notificationID == id else { return }
                if self.notice?.notificationID == id { self.dismissNotice() }
                if result == .unavailable || result == .uncertain { self.open(.notifications) }
            }
            return
        }
        open(selectedNotice.event == .download ? .downloads : selectedNotice.event == .timer ? .timer
             : selectedNotice.event == .accessory ? .system : selectedNotice.event == .systemNotification ? .notifications
             : selectedNotice.event == .clipboard ? .clipboard : selectedNotice.event == .agents ? .agents
             : selectedNotice.event == .track ? .music : selectedNotice.event == .microphone ? .mixer
             : selectedNotice.event == .watch ? .watch : .controls)
        // The notice grows into the page it led to, and stays gone after it closes.
        if expanded, (notice ?? departingNotice)?.clickTarget == selectedNotice.clickTarget { dismissNotice() }
    }

    /// Skipping through songs, or a title that lands before its artist, shows
    /// one notice for where playback settles. Until then the compact strip
    /// keeps the song it showed.
    private func scheduleTrackNotice() {
        trackWork?.cancel()
        if heldMusic == nil, let presentedMusic { heldMusic = presentedMusic }
        // With no song on the strip, as after a long gap between songs, the
        // new one waits too, so the notice is still where it first appears.
        if heldMusic == nil { awaitsTrackNotice = true }
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.trackWork = nil
            // Released once the notice covers the strip, or when none can.
            defer { self.releaseTrackHold() }
            // The open island already shows the song, or holds something else
            // the person is doing.
            guard !self.expanded, !self.peeking, !self.dragPlaceholder, self.captureControls == nil,
                  let playback = self.services.playback, playback.isPlaying,
                  let title = playback.track.title, !title.isEmpty else { return }
            self.show(NotchNotice(event: .track, title: title, detail: playback.track.artist ?? "",
                                  symbol: "music.note"))
        }
        trackWork = work
        schedule(0.5, work)
    }

    /// The reading that ends the song names nothing, another player's song or
    /// the next one paused. Held, the strip leaves as the song it showed, and
    /// its hiding ends the hold.
    private func holdEndingTrack() {
        if heldMusic == nil, let presentedMusic { heldMusic = presentedMusic }
    }

    /// The closed island turns to the live song. A song that waited for its
    /// notice appears now, unless a notice covers it, and the menu room is
    /// read again for the strip it brings.
    private func releaseTrackHold() {
        if heldMusic != nil {
            heldMusic = nil
            // A strip naming the song it held names the live one.
            fitNamedMusicStrip()
        }
        guard awaitsTrackNotice else { return }
        awaitsTrackNotice = false
        syncMenuSpaceMonitoring()
        if notice == nil { refreshPresentation() }
    }

    package func showBrightness(_ level: Double) -> Bool {
        let text = FeatureStrings.notch(L10n.shared.language)
        return show(NotchNotice(event: .brightness, title: text.brightness,
                                detail: "\(BrightnessSupport.wholePercent(level))%",
                                symbol: "sun.max.fill", level: level))
    }

    @discardableResult
    package func showKeyboardLight(_ level: Double) -> Bool {
        guard level.isFinite, (0...1).contains(level) else { return false }
        if ownsLevelAdjustment(.keyboardLight) { return true }
        return show(NotchNotice(event: .keyboardLight,
                                title: FeatureStrings.brightness(L10n.shared.language).keyboardLight,
                                detail: "\(BrightnessSupport.wholePercent(level))%",
                                symbol: "keyboard", level: level))
    }

    /// The microphone switch reports here the way the volume does: its mark
    /// on one side of the camera, what happened on the other. False leaves
    /// the confirmation to its own panel.
    @discardableResult
    package func showMicrophone(muted: Bool) -> Bool {
        // Only the closed island draws this notice. While it is open or busy
        // the floating confirmation keeps the job.
        guard noticeCanPresent else { return false }
        let text = L10n.shared.s
        return show(NotchNotice(event: .microphone, title: "",
                                detail: muted ? text.micMutedHUD : text.micUnmutedHUD,
                                symbol: muted ? "mic.slash.fill" : "mic.fill", mascot: muted ? .hush : .perk))
    }

    /// A partial result is confirmed by the floating panel alone, so the
    /// notice left by the press before it must not contradict the warning.
    package func retractMicrophoneNotice() {
        guard notice?.event == .microphone else { return }
        dismissNotice()
    }

    /// The close button of a held preview also takes the message out of the
    /// inbox, like the close button of the inbox row.
    package func dismissNotification(_ selectedNotice: NotchNotice) {
        guard notice == selectedNotice, let id = selectedNotice.notificationID else { return }
        settleNotificationHover()
        services.dismissNotification(id)
        dismissNotice()
    }

    private func settleNotificationHover() {
        hoverWork?.cancel(); hoverWork = nil
        hoverState.close(pointerInside: windowHost?.containsHover(pointer()) == true)
    }

    private func dismissNotice() {
        noticeWork?.cancel(); noticeWork = nil
        endDeparture()
        let departure = noticeQueue.departure(canPresent: noticeCanPresent)
        let mascotBack = mascotNoticeBridgeBackStart(from: departure.departing)
        mutatePresentation(transitionContent: departure.transition) {
            noticeQueue.leave(departure)
        }
        if let mascotBack { bridgeMascotHome(from: mascotBack) }
        guard departingNotice != nil else { return }
        // Without motion the host hides the content at once; so does the view.
        guard windowHost?.departsContent == true else { endDeparture(restoringClicks: true); return }
        let work = DispatchWorkItem { [weak self] in self?.endDeparture(restoringClicks: true) }
        departureWork = work
        schedule(NotchMotion.departureHidden, work)
    }

    private func endDeparture(restoringClicks: Bool = false) {
        departureWork?.cancel(); departureWork = nil
        guard noticeQueue.finishDeparture() else { return }
        windowHost?.finishDeparture()
        if restoringClicks { refreshPresentation() }
    }

    private var noticeCanPresent: Bool {
        !expanded && !dragPlaceholder && captureControls == nil
    }

    package func presentCapture(id: UUID, content: AnyView, actions: AnyView? = nil, height: CGFloat,
                        takeFocus: Bool, closeOnCollapse: Bool, fallback: @escaping () -> Void,
                        close: @escaping () -> Void, dismiss: (() -> Void)? = nil,
                        hover: @escaping (Bool) -> Void) -> Bool {
        guard acceptsSystemFeedback, NotchSupport.routes(.capture, in: defaults) else { return false }
        let keepOpen = expanded && pinned
        captureID = id
        captureContentHeight = height
        captureContent = content
        captureActions = actions
        captureFallback = fallback
        captureClose = close
        captureDismiss = dismiss
        captureHover = hover
        captureClosesOnCollapse = closeOnCollapse
        open(.captures, pinned: keepOpen,
             takeFocus: takeFocus, feedback: false)
        captureHover?(inside)
        return true
    }

    package func updateCaptureHeight(id: UUID, height: CGFloat) {
        guard captureID == id, captureContent != nil, height.isFinite, height > 0,
              captureContentHeight != height else { return }
        captureContentHeight = height
        refreshPresentation()
    }

    /// What decides whether a capture's keys belong to it.
    package struct CaptureFocus {
        package var acceptsSystemFeedback: Bool
        package var expanded: Bool
        package var selected: NotchModule
        package var showingAppPanel: Bool
        package var showingSections: Bool
        package var showingMetric: Bool
        /// The Command Bar came out of the island in the page's place.
        package var showingCommandBar: Bool
        /// A capture's area or window is being chosen.
        package var choosing: Bool
        package var captureID: UUID?
        package var hasContent: Bool

        package init(acceptsSystemFeedback: Bool, expanded: Bool, selected: NotchModule, showingAppPanel: Bool,
                     showingSections: Bool, showingMetric: Bool, showingCommandBar: Bool = false, choosing: Bool,
                     captureID: UUID?, hasContent: Bool) {
            self.acceptsSystemFeedback = acceptsSystemFeedback
            self.expanded = expanded
            self.selected = selected
            self.showingAppPanel = showingAppPanel
            self.showingSections = showingSections
            self.showingMetric = showingMetric
            self.showingCommandBar = showingCommandBar
            self.choosing = choosing
            self.captureID = captureID
            self.hasContent = hasContent
        }

        /// The island is open on its captures, nothing in front of them, and
        /// shows this one.
        package func shows(_ id: UUID) -> Bool {
            acceptsSystemFeedback && expanded && selected == .captures
                && !showingAppPanel && !showingSections && !showingMetric && !showingCommandBar
                && !choosing && captureID == id && hasContent
        }
    }

    package var captureFocus: CaptureFocus {
        CaptureFocus(acceptsSystemFeedback: acceptsSystemFeedback, expanded: expanded, selected: selected,
                     showingAppPanel: showingAppPanel, showingSections: showingSections,
                     showingMetric: selectedMetric != nil, showingCommandBar: showingCommandBar,
                     choosing: captureControls != nil,
                     captureID: captureID, hasContent: captureContent != nil)
    }

    package func isCaptureVisible(id: UUID) -> Bool {
        captureFocus.shows(id)
    }

    package func removeCapture(id: UUID) {
        guard captureID == id else { return }
        clearCapture()
        if expanded, selected == .captures, !showingSections, !showingCommandBar {
            if pinned { refreshPresentation() }
            else { collapse() }
        }
    }

    private func clearCapture() {
        captureID = nil
        captureContent = nil
        captureActions = nil
        captureContentHeight = nil
        captureFallback = nil
        captureClose = nil
        captureDismiss = nil
        captureHover = nil
        captureClosesOnCollapse = false
    }

    /// Persistent captures must detach before their close callback runs so a
    /// replaced island surface cannot be collapsed again by that callback.
    /// Timed captures remain attached to their existing dismissal timer.
    private func detachCaptureIfClosingOnCollapse() -> (() -> Void)? {
        guard captureClosesOnCollapse else { return nil }
        let close = captureClose
        clearCapture()
        return close
    }

    private func mutatePresentation(transitionContent: NotchContentTransition = .none, _ change: () -> Void) {
        var transaction = Transaction(animation: nil)
        transaction.disablesAnimations = true
        withTransaction(transaction, change)
        refreshPresentation(transitionContent: transitionContent)
    }

    private func finishMusicDeparture() {
        musicDepartureWork?.cancel(); musicDepartureWork = nil
        guard departingMusic != nil else { return }
        departingMusic = nil
        if windowHost?.departsContent == true { windowHost?.finishDeparture() }
    }

    private func compactMusicTransition(_ requested: NotchContentTransition, animated: Bool) -> NotchContentTransition {
        let musicVisible = compactMusicIsVisible
        let canKeepDeparting = !musicVisible && compactActivity == nil && !expanded && !peeking
            && notice == nil && !dragPlaceholder && captureControls == nil
        if departingMusic != nil {
            if canKeepDeparting && requested == .none && animated
                && !reducesMotion() { return .none }
            musicDepartureWork?.cancel(); musicDepartureWork = nil
            departingMusic = nil
            // A new presentation must replace the departure's forward-filled mask.
            return requested == .none ? (animated ? .reveal : .replace) : requested
        }
        guard requested == .none, animated, !reducesMotion(),
              panel?.isVisible == true, let presentedMusic, !musicVisible else { return requested }
        if canKeepDeparting {
            // A held track is the one on screen.
            departingMusic = heldMusic ?? presentedMusic
            return .depart
        }
        // Another compact activity took the same place as the disappearing track.
        return !expanded && !peeking && compactActivity != nil && notice == nil ? .replace : requested
    }

    private func rememberPresentedMusic(playback: NotchPlayback?, artwork: NSImage?, tint: NotchArtworkTint?) {
        guard compactMusicIsVisible, panel?.isVisible == true, let playback else {
            presentedMusic = nil
            // Whatever hid the strip ends the hold; it comes back with the live song.
            if heldMusic != nil { heldMusic = nil }
            return
        }
        // A strip naming its song leaves with its name, and a held song with
        // what it showed through a reading without one.
        var shown = musicStripSnapshot(for: NotchCompactMusicSnapshot(playback: playback, artwork: artwork,
                                                                      tint: tint, geometry: compactActivityGeometry))
        shown.namedWing = namedMusicWings?.leading
        shown.namesSong = musicStripNamesSong
        presentedMusic = shown
    }

    package func refreshPresentation(animated: Bool = true, transitionContent: NotchContentTransition = .none) {
        // A notice with a new reading, or the music strip naming its song,
        // fits its new width in place.
        let fitsInPlace = noticeFitsInPlace && notice != nil && !noticeExpanded
            || musicStripFitsInPlace && compactMusicIsVisible
        noticeFitsInPlace = false
        musicStripFitsInPlace = false
        // SwiftUI reports no exit from a view it removes, so whatever takes
        // the strip's place ends the part under the pointer. A name and a held
        // song stay through a notice or an opening while the pointer does, and
        // a pointer left elsewhere as the island closes never reports leaving.
        var releasedMusicStrip = false
        if !compactMusicIsVisible {
            musicNamingWork?.cancel(); musicNamingWork = nil
            if musicStripPointer != nil { musicStripPointer = nil }
            if !(inside && windowHost?.containsHover(pointer()) == true) {
                releasedMusicStrip = endMusicStripHover(leaving: true)
            }
        }
        // The menus' room follows the strip once this refresh is done, as
        // measuring it can refresh again.
        defer { if releasedMusicStrip { syncMenuSpaceMonitoring() } }
        syncMascotKeepAwake()
        syncMascotAgents()
        activitySelection.reconcile(available: compactActivities)
        if fullscreenCompact {
            finishMusicDeparture()
            presentedMusic = nil
        }
        syncHiddenHoverMonitoring()
        // Closing, or a notice ending, can leave the island at rest away from
        // a pointer that has not moved since; it follows it then. The copies
        // on other displays follow what it shows closed.
        defer {
            schedulePointerFollow()
            syncMirrors()
            flushMascotReaction()
            // Hidden until hover, the closed island shows no companion either,
            // so an activity bringing it into view has none to take over from.
            mascotRestedInView = mascotRestsInView && !expanded && !hiddenUntilHover
        }
        if hiddenUntilHover || (captureControls != nil && captureSelectionInProgress) {
            finishMusicDeparture()
            presentedMusic = nil
            // Hiding the strip ends a hold, as rememberPresentedMusic does, so
            // a song held as it ended never comes back over the next one.
            if heldMusic != nil { heldMusic = nil }
            if hiddenUntilHover { windowHost?.hide(animated: animated, transitionContent: transitionContent) }
            else { windowHost?.hide(animated: false) }
            removeScreenEdgeClickMonitors()
            return
        }
        let open = expanded || peeking || notice != nil || dragPlaceholder || captureControls != nil
        guard open || (!hiddenAtRestInFullscreen && (geometry.isNotched || geometry.compactSideRoom != nil)) else {
            finishMusicDeparture()
            presentedMusic = nil
            if heldMusic != nil { heldMusic = nil }
            windowHost?.hide(animated: animated, transitionContent: transitionContent)
            removeScreenEdgeClickMonitors()
            return
        }
        let access = quickAccess
        let size = surfaceSize
        let contentTransition = compactMusicTransition(transitionContent, animated: animated)
        if captureControls == nil {
            // A simulated cutout yields to the menu bar when it reappears in full screen.
            panel?.level = hiddenInFullscreen && !geometry.isNotched && !NotchSupport.coversMenus(in: defaults)
                ? NotchPanel.fullscreenLevel : NotchPanel.normalLevel
        }
        // Preferences can change computed dimensions without publishing a
        // service property. Update SwiftUI's layout along with the native host.
        if let windowHost, windowHost.targetSize != size { objectWillChange.send() }
        windowHost?.setOutline(enabled: !fullscreenCompact && defaults[Preferences.notchOutlineEnabled],
                               color: compactActivityIsVisible && compactActivity == .timer ? .systemOrange : .white)
        // Something else took the place the stand-in was headed for, as music
        // arriving while the island closes: it goes now rather than stand
        // over what came instead.
        if mascotBridging, !mascotBridgeTargetShows { endMascotBridgeNow(fading: true) }
        // An activity takes the companion's place at rest: it fades out ahead
        // of the strip coming in, unless it stays to react over the strip.
        if mascotRestedInView, compactActivity != nil, !mascotLingers,
           !reducesMotion() {
            NotificationCenter.default.post(name: .notchMascotRestYields, object: nil)
        }
        var presented = expanded ? expandedGeometry : geometry
        presented.surfaceShift = surfaceShift
        // An island hidden until the pointer reaches it comes in from the
        // screen edge, and so does one an app's own full screen withdrew.
        let revealsFromHidden = !hiddenInFullscreen && captureControls == nil
            && (revealingFromAppFullscreen
                || defaults[Preferences.notchHideUntilHover] && defaults[Preferences.notchOpenOnHover])
        windowHost?.present(size: size, geometry: presented, animated: animated,
                            transitionContent: contentTransition,
                            quickAccess: expanded && captureControls == nil && !showingCommandBar && !access.buttons.isEmpty
                                ? access : nil,
                            revealFromHidden: revealsFromHidden,
                            hideWhenSettled: false,
                            usesGlass: !fullscreenCompact && usesGlassSurface,
                            steady: fitsInPlace)
        // The selector lives in a separate full-screen panel. A floating
        // capsule may sit below the display edge, so publish the island's
        // actual bottom inset as the controls collapse or reopen.
        captureControls?.onCaptureControlsSurfaceChange?(
            geometry.screen, geometry.floatingDrop + size.height)
        // Closing can shrink the island away from a pointer that has not moved,
        // with no boundary crossing to report it. Only a pointer still over the
        // island may keep its next approach from opening it.
        if windowHost?.containsHover(pointer()) != true { hoverState.update(pointerInside: false) }
        let activationRect: CGRect
        if captureControls != nil {
            activationRect = captureControlsCollapsed ? CGRect(origin: .zero, size: size) : .zero
        } else if stripNotice != nil || dragPlaceholder {
            activationRect = .zero
        } else if showsCompactActivityPicker {
            let strip = compactActivityGeometry.compactActivitySize
            activationRect = compactActivityGeometry.activationArea(
                in: strip, hasHeader: false, compactActivity: true)
                .offsetBy(dx: (size.width - strip.width) / 2, dy: 0)
        } else {
            activationRect = (expanded ? expandedGeometry : compactActivityIsVisible ? compactActivityGeometry : geometry)
                .activationArea(in: size, hasHeader: expanded || peeking, compactActivity: compactActivityIsVisible, expandedHeader: expanded)
                // Over the camera, wherever a strip reaching to one side puts it.
                .offsetBy(dx: -surfaceShift, dy: 0)
        }
        let text = FeatureStrings.notch(L10n.shared.language)
        let closedTitle = closedTitle
        saidClosedTitle = closedTitle
        windowHost?.setActivationArea(activationRect, title: expanded ? text.collapse : closedTitle,
            willPress: { [weak self] in
                guard let self else { return }
                self.hoverWork?.cancel()
                // Playing or pausing from a capsule's bars opens nothing, so hover carries on.
                if !(self.geometry.floats && self.musicStripShowsControl) { self.hoverState.close(pointerInside: true) }
            }, activate: { [weak self] in
                guard let self else { return }
                if self.captureControls != nil { self.expandCaptureControls() }
                // The capsule's button covers its music bars too, which play or pause there.
                else if self.geometry.floats, self.musicStripShowsControl { self.toggleMusicStripSong() }
                else if !self.expanded, self.compactActivity == .calendar {
                    self.openFromClosedIsland()
                } else { self.toggle() }
            })
        // A move between displays brings the window back on the next turn, once
        // what it shows has been drawn for the display it landed on. Ordering
        // it in here would flash the shape it had on the display it left.
        if panel?.isVisible != true, screenRefresh.mirrorHeldForArrival == nil { panel?.orderFrontRegardless() }
        rememberPresentedMusic(playback: services.playback, artwork: services.artwork, tint: services.artworkTint)
        if contentTransition == .depart {
            if windowHost?.departsContent == true {
                let work = DispatchWorkItem { [weak self] in self?.finishMusicDeparture() }
                musicDepartureWork = work
                schedule(NotchMotion.departureHidden, work)
            } else { finishMusicDeparture() }
        }
        syncScreenEdgeClicks()
    }

    private func syncHiddenHoverMonitoring() {
        if fullscreenCompact, !hoverOpeningEnabled {
            hoverWork?.cancel(); hoverWork = nil
            removeHoverExitMonitors()
        }
        guard running, !suspended, watchesHiddenHover, windowHost != nil else {
            removeHiddenHoverMonitors()
            return
        }
        // The window is ordered out, so native tracking areas cannot see entry.
        // Observe movement without intercepting the menu bar or polling at rest.
        hiddenHoverWatch.start()
    }

    private func removeHiddenHoverMonitors() {
        hiddenHoverWatch.stop()
    }

    private func syncPointerFollowing() { pointerFollower.sync() }

    private func removePointerMonitors() { pointerFollower.stop() }

    /// Only a closed island moves. A file dragged toward it brings the drop
    /// area along, so the file can land on either display; an open page, a
    /// notice or a drag out of the island stays where it is.
    private var canFollowPointer: Bool { screenRefresh.canFollowPointer }

    private func schedulePointerFollow() { pointerFollower.pointerMoved() }

    private func move(to display: NotchDisplayInfo) {
        screenRefresh.move(to: display.id)
    }

    /// A new song's title shows in the capsule for a few seconds, then the
    /// capsule keeps only the cover and the bars.
    private func nameCapsuleSong() {
        // The song held for the next one's notice is the one that ended; the
        // next song is named once the notice lets it go.
        guard heldMusic == nil else { return }
        musicTitleWork?.cancel()
        capsuleMusicTitleShown = true
        refreshCapsuleMusic()
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.musicTitleWork = nil
            self.capsuleMusicTitleShown = false
            self.refreshCapsuleMusic()
        }
        musicTitleWork = work
        schedule(Self.musicTitleDuration, work)
    }

    /// A capsule is as wide as what it shows of the song, here or on another display.
    private func refreshCapsuleMusic() {
        guard compactActivity == .music,
              geometry.floats || mirrors.hasCapsule else { return }
        refreshPresentation()
    }

    // MARK: The closed music strip under the pointer

    /// Whether the closed music strip answers the pointer on `part` itself.
    /// Hovering must not open the island over it, which would show the song
    /// and its buttons anyway. The activity picker, which takes the place of
    /// that opening while several activities run, keeps the bars' button, but
    /// the strip at its top has no room to name the song.
    package func musicStripAnswers(_ part: NotchMusicStripPart) -> Bool {
        guard compactMusicIsVisible, !hiddenUntilHover else { return false }
        if showsCompactActivityPicker { return part == .bars }
        guard defaults[Preferences.notchOpenOnHover] else { return true }
        // A preview opens over a strip without wings, as a capsule's is where
        // the menus leave it little room.
        return !defaults[Preferences.notchHoverExpands]
            && compactActivityGeometry.compactActivityWingWidth > 0
    }

    /// The strip shows the song's name for the pointer resting on its cover.
    package var musicStripNamesSong: Bool {
        musicStripNamed && musicStripAnswers(.cover)
    }

    /// Beside a camera, the sides of a strip naming its song: the words and
    /// the cover on the camera's left, the bars alone on its right. Nil while
    /// it shows only the cover and the bars, or already shows the song.
    package var namedMusicWings: NotchNoticeWings? {
        guard musicStripNamesSong, !geometry.floats else { return nil }
        // The song the strip shows, which may still be the one a skip left.
        let live = services.playback
        let track = (heldMusic ?? musicStripStandIn(for: live))?.playback.track ?? live?.track
        return NotchMusicStripLayout.namedWings(title: track?.title, artist: track?.artist, geometry: compactActivityGeometry,
                                                room: geometry.compactSideRoom ?? 0)
    }

    /// Whether a reading is the song paused from the strip's button, or one
    /// from its player without a name, which some players send for a moment.
    private func musicStripHolds(context: NotchPlaybackContext?, player: Int32?) -> Bool {
        guard let held = musicStripHeldSong else { return false }
        return context.map { $0 == held } ?? (player == held.pid)
    }

    /// The held song, which the strip shows whole in place of a reading from
    /// its player without a name, so neither its words, cover nor width change.
    package func musicStripStandIn(for playback: NotchPlayback?) -> NotchCompactMusicSnapshot? {
        guard let playback, playback.commandContext == nil,
              musicStripHolds(context: nil, player: playback.track.appPID) else { return nil }
        return musicStripHeldMusic
    }

    /// What the strip shows for `reading`. The held song's own readings keep
    /// what stands in for it current.
    private func musicStripSnapshot(for reading: NotchCompactMusicSnapshot) -> NotchCompactMusicSnapshot {
        guard let held = musicStripHeldSong else { return reading }
        if reading.playback.commandContext == held { musicStripHeldMusic = reading }
        return musicStripStandIn(for: reading.playback) ?? reading
    }

    /// A strip beside a camera naming its song fits the name it shows now in place.
    private func fitNamedMusicStrip() {
        guard musicStripNamesSong, !geometry.floats else { return }
        musicStripFitsInPlace = true
        refreshPresentation()
    }

    /// The bars show the play or pause button: the pointer rests on them, the
    /// strip shows the song playing now, and its player takes the command.
    package var musicStripShowsControl: Bool {
        musicStripPointer == .bars && musicStripAnswers(.bars) && heldMusic == nil && musicStripCanToggle
    }

    /// A command still on its way keeps the button, and a click then waits for it.
    private var musicStripCanToggle: Bool {
        services.musicCanToggle || services.musicCommandPending
    }

    /// The strip reports the pointer resting on its cover or its bars, or
    /// leaving them. A rest on the cover names the song after a moment.
    package func hoverMusicStrip(_ part: NotchMusicStripPart, entered: Bool) {
        guard entered else {
            if musicStripPointer == part { musicStripPointer = nil }
            if part == .cover { musicNamingWork?.cancel(); musicNamingWork = nil }
            return
        }
        guard musicStripAnswers(part) else { return }
        if musicStripPointer != part { musicStripPointer = part }
        guard part == .cover, !musicStripNamed, musicNamingWork == nil else { return }
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.musicNamingWork = nil
            guard self.inside, self.musicStripPointer == .cover, self.musicStripAnswers(.cover) else { return }
            self.musicStripNamed = true
            self.musicStripFitsInPlace = true
            if self.geometry.floats { self.refreshCapsuleMusic() } else { self.refreshPresentation() }
            self.syncHoverExitMonitoring(entered: true, point: pointer())
        }
        musicNamingWork = work
        schedule(NotchMusicStripLayout.namingDelay, work)
    }

    /// Leaving the island, or the strip giving way while the pointer is off
    /// the island, takes back what the strip showed for the pointer and lets a
    /// song paused from its button go, as any paused song goes. So does tearing
    /// the island down. A name left from an earlier visit goes as the pointer
    /// returns. True when the strip changes, for the caller's refresh to fit it.
    private func endMusicStripHover(leaving: Bool) -> Bool {
        var changed = false
        if leaving {
            musicNamingWork?.cancel(); musicNamingWork = nil
            if musicStripPointer != nil { musicStripPointer = nil }
            if musicStripHeldSong != nil { musicStripHeldSong = nil; musicStripHeldMusic = nil; changed = true }
        }
        if musicStripNamed { musicStripNamed = false; changed = true }
        return changed
    }

    /// A click on the strip's bars while they show the button plays or pauses
    /// the song in place. Anywhere else it opens the island on the song.
    package func activateMusicStrip() {
        guard musicStripShowsControl else { openActivity(.music); return }
        toggleMusicStripSong()
    }

    /// Plays or pauses the strip's song where it stands. False when its
    /// player cannot take the command.
    @discardableResult
    package func toggleMusicStripSong() -> Bool {
        guard heldMusic == nil, musicStripCanToggle, let playback = services.playback else { return false }
        let playing = musicStripRequest ?? playback.isPlaying
        // A command still on its way keeps the button, and a click meanwhile only waits for it.
        guard services.toggleMusic(context: playback.commandContext) else { return services.musicCommandPending }
        // Paused under the pointer, the song stays for the button to play it
        // again, and it keeps staying while the player takes the word back.
        if playing && inside {
            musicStripHeldSong = playback.commandContext
            musicStripHeldMusic = presentedMusic
            syncHoverExitMonitoring(entered: true, point: pointer())
        }
        // Only a player the island writes to directly answers fast enough to
        // show its word early. A slower path waits for the player.
        guard playback.canSendCommandsDirectly else { return true }
        musicStripRequest = !playing
        musicRequestWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.endMusicStripRequest() }
        musicRequestWork = work
        schedule(1.5, work)
        return true
    }

    private func endMusicStripRequest() {
        musicRequestWork?.cancel(); musicRequestWork = nil
        if musicStripRequest != nil { musicStripRequest = nil }
    }

    /// Another song or player takes over: what a click asked of the last one,
    /// and its hold on the island, end with it. A player can drop the song's
    /// name for a moment, which reads as no recording, and give the same song
    /// back as a new one, which keeps the hold.
    private func endMusicStripSong(_ playback: NotchPlayback?) {
        endMusicStripRequest()
        guard let held = musicStripHeldSong, playback?.commandContext != held else { return }
        if let playback, playback.track.appPID == held.pid {
            guard let context = playback.commandContext else { return }
            let shown = musicStripHeldMusic?.playback.track
            if playback.track.title == shown?.title, playback.track.artist == shown?.artist {
                musicStripHeldSong = context
                return
            }
        }
        musicStripHeldSong = nil
        musicStripHeldMusic = nil
        syncMenuSpaceMonitoring()
        refreshPresentation()
    }

    // MARK: Every display

    /// With the island on every display, each other display shows a copy of
    /// what it shows closed (`NotchMirrors`).
    private func syncMirrors() { mirrors.sync() }

    private func closeMirrors() { mirrors.close() }

    /// Whether another display shows a copy of the closed island now.
    private var showsCopies: Bool { mirrors.showsAny }

    private func updateFullscreenDisplays() {
        mirrors.updateFullscreenDisplays(showsOnAllDisplays: showsOnAllDisplays)
    }

    private var screenEdgeClickArea: CGRect? {
        NotchScreenEdgeClicks.area(for: .init(
            running: running, suspended: suspended, expanded: expanded, peeking: peeking,
            hasCaptureControls: captureControls != nil, hasNotice: stripNotice != nil,
            dragPlaceholder: dragPlaceholder, heldDrag: heldDrag,
            panelTakesClicks: panel.map { $0.isVisible && !$0.ignoresMouseEvents },
            compactActivityIsVisible: compactActivityIsVisible, geometry: geometry,
            compactActivityGeometry: compactActivityGeometry, surfaceSize: surfaceSize,
            noticeExpanded: noticeExpanded))
    }

    private func syncScreenEdgeClicks() { screenEdgeClicks.sync() }

    private func removeScreenEdgeClickMonitors() { screenEdgeClicks.remove() }

    /// A press began on the menu bar above the island: hover waits for the release.
    private func screenEdgePressed() {
        NotchScreenEdgeClicks.pressed(hoverWork: &hoverWork, hoverState: &hoverState)
    }

    /// Displays that share Spaces show the menu bar on the main one only.
    private var displayHasMenuBar: Bool {
        separateSpaces() || displays().first(where: \.hasMenuBar)?.frame == geometry.screen
    }

    private func syncMenuSpaceMonitoring() { screenRefresh.syncMenuSpaceMonitoring() }

    private func invalidateMenuSpace() { screenRefresh.invalidateMenuSpace() }

    private func screenParametersDidChange() { screenRefresh.screenParametersDidChange() }

    private func applyMenuSpace(_ room: CGFloat?) {
        guard geometry.compactSideRoom != room else { return }
        let previousSize = surfaceSize
        let grows = (room ?? 0) > (geometry.compactSideRoom ?? 0)
        geometry.compactSideRoom = room
        // Losing a safe center must also hide an unchanged bare cutout.
        if previousSize != surfaceSize || panel?.isVisible != true || room == nil {
            refreshPresentation(animated: grows)
        } else { syncScreenEdgeClicks() }
    }

    /// Only a laptop reports its lid, and only a laptop can lose its
    /// built-in screen while it keeps running.
    private static let hasLid = BrightnessService.lidClosed() != nil

    private var displayPreference: NotchDisplay {
        NotchDisplay(rawValue: defaults[Preferences.notchDisplay]) ?? .automatic
    }

    /// The displays as the choice of display reads them: which are built in,
    /// which have a camera housing, and which one has the menu bar.
    private static func displayLayout(_ screens: [NotchDisplayInfo]) -> (builtIn: [Bool], notched: [Bool], main: Int) {
        (screens.map(\.isBuiltIn), screens.map { $0.safeAreaTop > 0 }, screens.firstIndex(where: \.hasMenuBar) ?? 0)
    }

    private func screenIndex(in screens: [NotchDisplayInfo]) -> Int? {
        let preference = displayPreference
        var followed: Int?
        if preference == .pointer || preference == .all {
            // The island stays on its display until it can follow the pointer.
            let mouse = pointer()
            followed = screens.firstIndex { $0.id == displayID }
                ?? screens.firstIndex { NSMouseInRect(mouse, $0.frame, false) }
        }
        let layout = Self.displayLayout(screens)
        return NotchSupport.screenIndex(preference: preference, builtIn: layout.builtIn, notched: layout.notched,
                                        main: layout.main, pointer: followed, hasLid: Self.hasLid)
    }

    /// Whether `preference` lets the island reach a connected display without
    /// a notch, so the shape chosen for those displays shows somewhere.
    package func reachesDisplayWithoutNotch(_ preference: NotchDisplay) -> Bool {
        let layout = Self.displayLayout(displays())
        return NotchSupport.reachesDisplayWithoutNotch(preference: preference, builtIn: layout.builtIn,
                                                       notched: layout.notched, main: layout.main, hasLid: Self.hasLid)
    }

    /// With the chosen display away, as the built-in one with the lid closed,
    /// nothing keeps working for an island that cannot show. The Mac is still
    /// in use elsewhere, so a capture preview moves to its own window, and a
    /// finished timer waits to ring until the island can be dismissed again.
    private func withdrawFromMissingScreen() {
        let cancelCapture = captureState.cancel
        endCaptureControls()
        cancelCapture?()
        let fallback = captureFallback
        clearCapture()
        tearDownPresentation()
        services.suspendTimer()
        // The keys go back to the system while nothing can show them.
        Self.collaborators.feedbackRoutingDidChange()
        fallback?()
    }

    private func updateScreen() {
        let screens = displays()
        menuBarMeasurements.retainDisplays(screens.map(\.id))
        guard let index = screenIndex(in: screens) else { withdrawFromMissingScreen(); return }
        let screen = screens[index]
        displayID = screen.id
        var next = baseGeometry(for: screen)
        let sameMenuBar = next.hasSameMenuBar(as: geometry)
        if sameMenuBar { next.compactSideRoom = geometry.compactSideRoom }
        let access = quickAccess
        next.quickAccessBottomInset = access.hasBottom ? NotchQuickAccessLayout.gutter : 0
        // Read with the floating buttons rather than on every layout pass,
        // which would decode them each time.
        next.sectionsButtonInRow = !access.actions.contains(.explore)
        if next != geometry { menuSpace.invalidate(); geometry = next }
        // A new camera or bar, such as a notch fit being adjusted, measures the
        // menus again at once rather than leaving the wings off until the timer.
        if !sameMenuBar { menuSpace.read() }
        if windowHost == nil {
            windowHost = makeHost(self, geometry, surfaceSize)
            windowHost?.missionControlDidRestore = { [weak self] in self?.missionControlDidRestore() }
            windowHost?.setHoverHandler { [weak self] in self?.hover($0) }
            panel?.title = FeatureStrings.notch(L10n.shared.language).title
        }
        if modules.contains(.files), AppFeature.shelf.isAvailable(in: defaults) {
            windowHost?.setFileDropActions(NotchFileDropActions(
                canAccept: { [weak self] pasteboard in
                    self?.canAcceptFileDrop(pasteboard) == true && Self.collaborators.shelfCanAccept(pasteboard)
                },
                enter: { [weak self] in self?.beginFileDrop($0) },
                accept: { [weak self] in self?.accept($0) == true },
                exit: { [weak self] in
                    guard let self else { return }
                    self.endFileDrop()
                    self.hover(self.windowHost?.contains(self.pointer()) == true)
                },
                update: { [weak self] in self?.updateFileDrop(at: $0) == true }))
        } else { windowHost?.setFileDropActions(nil) }
        panel?.sharingType = NotchSupport.showsInCaptures(in: defaults) ? .readOnly : .none
        updateFullscreenVisibility(displayID: screen.id)
    }

    /// The island's geometry on a display, before its menus are measured.
    private func baseGeometry(for screen: NotchDisplayInfo) -> NotchGeometry {
        NotchGeometry(screen: screen.frame, safeAreaTop: screen.safeAreaTop,
                      cameraWidth: screen.cameraWidth, physicalCameraX: screen.physicalCameraX,
                      layout: NotchSize(rawValue: defaults[Preferences.notchSize]) ?? .spacious,
                      menuBarHeight: menuBarMeasurements.height(
                         displayID: screen.id, frame: screen.frame,
                         visibleTop: screen.visibleFrame.maxY, scale: screen.backingScale,
                         statusBarThickness: statusBarThickness()),
                      customWidth: defaults[Preferences.notchCustomWidth],
                      customHeight: defaults[Preferences.notchCustomHeight],
                      cameraFit: NotchCameraFit.current(in: defaults), silhouette: NotchSilhouette.current(in: defaults),
                      capsuleFit: NotchCapsuleFit.current(in: defaults),
                      hideMenuBarGap: defaults[Preferences.notchHideMenuBarGap],
                      outline: defaults[Preferences.notchOutlineEnabled],
                      barEdge: 1 / max(1, screen.backingScale))
    }

    private func updateFullscreenVisibility(displayID: CGDirectDisplayID) {
        fullscreen.update(displayID: displayID)
    }

    private func fullscreenEnvironmentDidChange() {
        fullscreen.environmentDidChange()
    }

    /// A game can enter or leave its own full screen while it stays
    /// frontmost, with no Space or app change to announce it. A light poll
    /// follows that only while the island hides in full screen.
    private func syncAppFullscreenMonitoring() {
        guard running, !suspended, defaults[Preferences.notchHideInFullscreen] else {
            stopAppFullscreenMonitoring()
            return
        }
        appFullscreenDisplays = parts.appFullscreenDisplays()
        guard stopAppFullscreenTicks == nil else { return }
        stopAppFullscreenTicks = parts.appFullscreenTicks { [weak self] in self?.readAppFullscreen() }
    }

    private func stopAppFullscreenMonitoring() {
        stopAppFullscreenTicks?()
        stopAppFullscreenTicks = nil
        appFullscreenDisplays = []
    }

    /// Only a change reevaluates the island, so a steady game costs one
    /// window list read per second.
    private func readAppFullscreen() {
        let covered = parts.appFullscreenDisplays()
        guard covered != appFullscreenDisplays else { return }
        appFullscreenDisplays = covered
        fullscreenEnvironmentDidChange()
    }

    private func installObservers() {
        // A status is set a moment after this fires: the publishers speak
        // before they change, so the reading waits a turn of the main queue.
        restingStatusSubscription = restingStatusChanges.receive(on: DispatchQueue.main).sink { [weak self] in
            self?.restingStatusChanged()
        }
        // The host and the registry speak before they change, too.
        islandPanelSubscription = islandPanelChanges.receive(on: DispatchQueue.main).sink { [weak self] in
            self?.islandPanelsChanged()
        }
        observe(parts.notifications, NSMenu.didBeginTrackingNotification) { [weak self] in
            guard let self else { return }
            self.activityPickerMenuOpen = self.showsCompactActivityPicker
            self.trackingMenu = true
            self.hoverWork?.cancel()
        }
        observe(parts.notifications, NSMenu.didEndTrackingNotification) { [weak self] in
            guard let self else { return }
            self.trackingMenu = false
            self.activityPickerMenuOpen = false
            self.hover(self.windowHost?.contains(self.pointer()) == true)
            self.refreshPresentation()
        }
        observe(parts.notifications, NSApplication.didChangeScreenParametersNotification) { [weak self] in
            self?.screenParametersDidChange()
        }
        observe(parts.notifications, UserDefaults.didChangeNotification) { [weak self] in
            self?.schedulePreferenceSync()
        }
        observe(parts.notifications, .menuPanelWillShow) { [weak self] in self?.collapse() }
        observe(parts.notifications, NSWindow.didBecomeKeyNotification) { [weak self] in self?.syncPanelKey() }
        observe(parts.notifications, NSWindow.didResignKeyNotification) { [weak self] in self?.syncPanelKey() }
        let current = parts.currentSession()
        session.onConsole = current.onConsole
        session.locked = current.locked
        sessionTracker.start { [weak self] change in self?.updateSession(change) }
        let workspace = parts.workspaceNotifications
        observe(workspace, NSWorkspace.accessibilityDisplayOptionsDidChangeNotification) { [weak self] in
            self?.schedulePreferenceSync()
        }
        observe(workspace, NSWorkspace.activeSpaceDidChangeNotification) { [weak self] in
            self?.fullscreenEnvironmentDidChange()
        }
        observe(workspace, NSWorkspace.didActivateApplicationNotification) { [weak self] in self?.applicationDidActivate() }
        // A status item can come or go with its app; the old clearance may
        // cover one, so it is withdrawn until the bar is measured again.
        for name in [NSWorkspace.didLaunchApplicationNotification, NSWorkspace.didTerminateApplicationNotification] {
            observe(workspace, name) { [weak self] in
                guard let self, self.menuSpace.isRunning else { return }
                self.applyMenuSpace(nil)
                self.menuSpace.invalidate()
                self.menuSpace.read()
            }
        }
    }

    /// AppStorage can notify during drawing. A preference import or a group
    /// of edits only needs one deferred pass over the final saved settings.
    private func schedulePreferenceSync() { screenRefresh.schedulePreferenceSync() }

    private func applicationDidActivate() { screenRefresh.applicationDidActivate() }

    private func syncPanelKey() {
        let isKey = windowHost?.hasKeyboard == true
        if panelIsKey != isKey { panelIsKey = isKey }
    }

    private func observe(_ center: NotificationCenter, _ name: Notification.Name,
                         action: @escaping () -> Void) {
        let token = center.addObserver(forName: name, object: nil, queue: .main) { _ in action() }
        observers.append((center, token))
    }

    private func updateSession(_ change: (inout NotchSessionState) -> Void) {
        guard running else { return }
        let couldPresent = session.canPresent
        let timerCouldRun = session.canRunTimer
        let wasLocked = session.locked
        change(&session)
        // An unlock is someone at the Mac, even when the display's wake is
        // announced after it.
        if session.locked != wasLocked, session.locked ? session.hearsLockChange : session.onConsole,
           NotchLockScreenSupport.playsSounds(in: defaults) {
            services.playLockSound(locking: session.locked)
        }
        // The lock screen starts leaving before the island comes back, since
        // rebuilding the island holds the main thread for a moment. It stops
        // none of the sources an island that returns takes back.
        if wasLocked, !session.locked { services.syncLockScreen(session) }
        if couldPresent != session.canPresent {
            if session.canPresent {
                syncWithPreferences()
            } else {
                let cancel = self.captureState.cancel
                endCaptureControls()
                cancel?()
                captureClose?()
                clearCapture()
                tearDownPresentation()
                // The keys go back to the system while nothing can show them.
                Self.collaborators.feedbackRoutingDidChange()
            }
        }
        // After the island's own teardown or return: what the lock screen
        // starts is not stopped under it, and what the island takes back is
        // not stopped as the lock screen leaves.
        services.syncLockScreen(session)
        // It slept through the lock and wakes up glad to see you.
        if wasLocked, !session.locked { reactMascot(.wakeUp) }
        // A dark display does not stop an alarm while the same user and Mac
        // remain awake. Privacy changes still apply when presentation is
        // already suspended by the display.
        guard timerCouldRun != session.canRunTimer, !session.canPresent else { return }
        if session.canRunTimer { services.syncTimer() }
        else { services.suspendTimer() }
    }

    private func installEventMonitors() {
        guard eventMonitors.isEmpty else { return }
        clickedSinceOpening = false
        eventMonitors = parts.openEvents.addMonitors({ [weak self] in
            self?.clickedElsewhere()
        }, { [weak self] event in self?.localEvents.handle(event) == true })
    }

    /// A key reached the island. Opening by pointer may have given a control
    /// focus without showing it; keyboard use shows it again.
    package func keyboardInputArrived() {
        if !showsKeyboardFocus { showsKeyboardFocus = true }
    }

    /// What a click away from the island's window does (`NotchClickElsewhere`):
    /// nothing on the island, a visible copy of it, its status item or the
    /// Accessibility Keyboard, or while something keeps its surface open; a
    /// screenshot preview goes to its controller; anything else collapses.
    private func clickElsewhereOutcome() -> NotchClickElsewhere.Outcome {
        let point = pointer()
        return NotchClickElsewhere.outcome(
            keepsSurface: keepsSurfaceOnClick,
            overIsland: windowHost?.contains(point) == true,
            overVisibleCopy: mirrors.showsCopy(at: point),
            overStatusItem: services.isOverStatusItem(point),
            overAssistiveKeyboard: services.assistiveKeyboardOwns(point),
            showsCapturePreview: showsCapturePreview)
    }

    private func clickIsAway() -> Bool { clickElsewhereOutcome() != .keep }

    /// A screenshot preview closes through its controller, which keeps it
    /// while a share link is still being made.
    private func clickedElsewhere() {
        switch clickElsewhereOutcome() {
        case .keep: return
        case .collapse: collapse()
        case .dismissPreview:
            if let captureDismiss { captureDismiss() } else { collapse() }
        }
    }

    /// The island's own keys and the clicks that close it (`NotchLocalEventRoute`).
    private lazy var localEvents: NotchLocalEventRoute<NSEvent> = NotchLocalEventRoute(island: .init(
        panel: { [weak self] in self?.panel },
        isComposing: { [weak self] in (self?.panel?.firstResponder as? NSTextView)?.hasMarkedText() == true },
        fieldTakesEscape: { [weak self] in
            if let editor = self?.panel?.firstResponder as? NSTextView, editor.isFieldEditor,
               (editor.delegate as AnyObject?) is MixerPercentNativeTextField { return true }
            return PlainTextEditor.findBarHasKeyboard(in: self?.panel)
        },
        isCapturing: { [weak self] in self?.captureControls != nil },
        modules: { [weak self] in self?.modules ?? [] },
        selected: { [weak self] in self?.selected ?? .controls },
        showingSections: { [weak self] in self?.showingSections ?? false },
        showingAppPanel: { [weak self] in self?.showingAppPanel ?? false },
        geometry: { [weak self] in self?.expandedGeometry ?? NotchGeometry(screen: .zero, safeAreaTop: 0, cameraWidth: 0) },
        tools: { [services] in (services.editingTools, services.visibleToolCount) },
        ownsWindow: { [weak self] in self?.ownsWindow($0 as? NSWindow) ?? false },
        clickIsAway: { [weak self] in self?.clickIsAway() ?? false },
        clickedElsewhere: { [weak self] in self?.clickedElsewhere() },
        toggleSections: { [weak self] in self?.toggleSections() },
        select: { [weak self] in self?.select($0) },
        sectionKey: { [weak self] in self?.handleSectionKey($0) ?? false },
        scratchpadKey: { [weak self] in self?.handleScratchpadKey($0) ?? false },
        clipboardPasteKey: { [weak self] in self?.handleClipboardPasteKey($0) ?? false },
        toolsKey: { [services] in services.takesToolsKey($0, flow: $1) },
        stepBack: { [weak self] in self?.stepBack() },
        collapse: { [weak self] in self?.collapse() },
        clickedInside: { [weak self] in self?.clickedSinceOpening = true },
        keyboardInput: { [weak self] in self?.keyboardInputArrived() },
        showingCommandBar: { [weak self] in self?.showingCommandBar ?? false },
        editingSections: { [weak self] in self?.editingSections ?? false },
        stopEditingSections: { [weak self] in self?.editingSections = false },
        showingToolPage: { [weak self] in self?.extensionPage != nil },
        openSettings: { [weak self] in self?.openSettings() }))

    /// The panel and what hangs from it: a SwiftUI popover opened in the
    /// island is a child window, so a click in it is not a click away.
    private func ownsWindow(_ window: NSWindow?) -> Bool {
        guard let window, let panel else { return false }
        return sequence(first: window, next: { $0.parent }).contains { $0 === panel }
    }

    private func pointerOverChildWindow(_ point: CGPoint) -> Bool {
        panel?.childWindows?.contains { $0.isVisible && $0.frame.contains(point) } == true
    }

    private func syncGestures() {
        if !NotchGestureSupport.isEnabled(in: defaults) { gesture = NotchGestureSupport() }
        panel?.handleScroll = { [weak self] event in self?.handleScroll(event) ?? false }
    }

    /// The gallery steps its rows from the wheel; every other scroll over the
    /// island is a gesture candidate.
    private func handleScroll(_ event: NSEvent) -> Bool {
        handleSectionScroll(event) || handleGesture(event)
    }

    private func handleSectionScroll(_ event: NSEvent) -> Bool {
        var surface: NotchSectionScrollSurface?
        if running, !suspended, expanded, showingSections, !editingSections, !trackingMenu, let panel {
            let host = windowHost
            surface = NotchSectionScrollSurface(frame: panel.frame, toScreen: { panel.convertPoint(toScreen: $0) },
                                                containsSurface: { host?.containsSurface($0) == true },
                                                geometry: expandedGeometry)
        }
        guard let steps = sectionScroll.route(event, over: surface) else { return false }
        if steps != 0 { scrollSections(by: steps) }
        return true
    }

    private func handleGesture(_ event: NSEvent) -> Bool {
        guard running, !suspended, NotchGestureSupport.isEnabled(in: defaults), let panel,
              !trackingMenu, captureControls == nil, !heldDrag,
              event.modifierFlags.intersection([.command, .control, .option, .shift]).isEmpty else {
            gesture = NotchGestureSupport()
            return false
        }
        let screenPoint = panel.convertPoint(toScreen: event.locationInWindow)
        guard windowHost?.contains(screenPoint) == true else { gesture = NotchGestureSupport(); return false }
        let fromTop = panel.frame.maxY - screenPoint.y
        // A page with no top row keeps the strip above it for the gesture.
        let page = expandedGeometry
        let row = page.headerRowHeight > 0
        let inHeader = NotchSupport.gestureIsOverHeader(expanded: expanded, peeking: peeking, fromTop: fromTop,
                                                       safeTop: expanded ? (row ? page.headerTopInset : 0) : geometry.safeContentTop,
                                                       height: expanded ? (row ? page.headerRowHeight : page.pageTopInset)
                                                           : NotchLayout.headerHeight)
        let interaction = NotchGestureSupport.nativeInteraction(at: panel.contentView?.hitTest(event.locationInWindow))
        let musicSurface = modules.contains(.music)
            && (compactMusicIsVisible || (expanded && selected == .music && !showingAppPanel && !showingSections
                                          && !showingCommandBar))
        let vertical = NotchGestureSupport.allowsVertical(expanded: expanded, inHeader: inHeader,
                                                          musicSurface: musicSurface,
                                                          control: interaction.control, scroll: interaction.scroll)
        let horizontal = !interaction.control && !interaction.scroll && !inHeader && musicSurface
        let x = NotchGestureSupport.movement(Double(event.scrollingDeltaX), precise: event.hasPreciseScrollingDeltas,
                                             inverted: event.isDirectionInvertedFromDevice)
        let y = NotchGestureSupport.movement(Double(event.scrollingDeltaY), precise: event.hasPreciseScrollingDeltas,
                                             inverted: event.isDirectionInvertedFromDevice)
        guard let action = gesture.handle(x: x, y: y, timestamp: event.timestamp,
                                          began: event.phase.contains(.began),
                                          ended: !event.phase.intersection([.ended, .cancelled]).isEmpty,
                                          momentum: !event.momentumPhase.isEmpty,
                                          precise: event.hasPreciseScrollingDeltas,
                                          hasPhase: !event.phase.isEmpty,
                                          allowVertical: vertical, allowHorizontal: horizontal, expanded: expanded) else { return false }
        switch action {
        case .open: open()
        case .close: collapse()
        case .nextTrack, .previousTrack:
            guard musicSurface else { gesture = NotchGestureSupport(); return false }
            services.skipTrack(forward: action == .nextTrack)
        }
        return true
    }

    private func removeEventMonitors() {
        eventMonitors.forEach(parts.openEvents.removeMonitor)
        eventMonitors.removeAll()
    }

    /// Only a current offer, in the open island that is running, opens its
    /// release notes; the resting island never opens for one.
    package static func opensUpdatePreview(offered: Bool, running: Bool, suspended: Bool, expanded: Bool) -> Bool {
        running && !suspended && expanded && offered
    }

    package func showUpdate() {
        // UI passes this as the update control's action, which runs on the main thread.
        let offered = MainActor.assumeIsolated { services.updateOffered }
        guard Self.opensUpdatePreview(offered: offered, running: running, suspended: suspended,
                                      expanded: expanded) else { return }
        collapse()
        MainActor.assumeIsolated { services.showUpdatePreview() }
    }

    private func bindEvents() {
        subscriptions.removeAll()
        eventBindings.bind(NotchEventBindings.Settings(modules: modules,
                                                       routes: { [defaults] in NotchSupport.routes($0, in: defaults) },
                                                       keepAwakeActivity: NotchKeepAwakeSupport.showsActivity(in: defaults),
                                                       fanControl: AppFeature.fanControl.isAvailable(in: defaults)),
                           heldSongTitles: $heldMusic.map { $0?.playback.track.title }.eraseToAnyPublisher())
        stopPower()
        if NotchSupport.routes(.volume, in: defaults) {
            volumeFeedback.follow().store(in: &subscriptions)
        }
        if NotchSupport.routes(.inputSource, in: defaults) {
            inputSourceFeedback.follow().store(in: &subscriptions)
        }
        // The companion loves being plugged in, so it listens for the charger too.
        if NotchSupport.routes(.battery, in: defaults) || idleContent == .battery
            || NotchMascotSupport.isEnabled(in: defaults) { startPower() }
    }

    private func showAgentEvent(_ event: AgentUsageEvent) {
        let text = FeatureStrings.notchAgents(L10n.shared.language)
        let locale = L10n.shared.language.formattingLocale()
        func window(_ window: AgentLimitWindow) -> String {
            switch window.kind {
            case .session: return text.session
            case .weekly: return window.scope.map { "\(text.weekly) · \($0)" } ?? text.weekly
            case .other: return window.minutes.map { AgentFormat.duration(TimeInterval($0) * 60, locale: locale, units: 1) }
                ?? text.readoutLimit
            }
        }
        switch event {
        case .finished(let provider, let duration, let cost, _, _):
            show(NotchNotice(event: .agents, title: text.finished(provider.displayName),
                             detail: [AgentFormat.duration(duration, locale: locale), cost > 0 ? AgentFormat.cost(cost) : ""]
                                .filter { !$0.isEmpty }.joined(separator: " · "),
                             symbol: provider.symbol, agent: provider))
            // After the notice, the companion cheers the finished task.
            reactMascot(.celebrate)
        case .limitWarning(let provider, let limit):
            show(NotchNotice(event: .agents, title: "\(provider.displayName) · \(window(limit))",
                             detail: NotchAgentSupport.limitShare(limit, display: NotchAgentSupport.limitDisplay(in: defaults),
                                                                  text: text),
                             symbol: "exclamationmark.triangle.fill", agent: provider))
        case .limitReset(let provider, let limit):
            // Work can go on: the companion is glad of it.
            show(NotchNotice(event: .agents, title: "\(provider.displayName) · \(window(limit))",
                             detail: text.limitRenewed, symbol: "arrow.clockwise", agent: provider, mascot: .celebrate))
            reactMascot(.celebrate)
        case .budgetReached(let spent, _, let partial):
            let amount = AgentFormat.cost(spent, partial: partial)
            show(NotchNotice(event: .agents, title: text.budgetTitle, detail: amount, symbol: "dollarsign.circle.fill",
                             accessibilityDetail: text.costDescription(amount, partial: partial)))
        }
    }

    /// Shows the output's current level. False when there is no level to show.
    @discardableResult
    package func showCurrentVolume() -> Bool {
        volumeFeedback.showCurrentVolume()
    }

    /// A native volume key has no level to show yet; the next matching
    /// change of the output announces it (`NotchVolumeFeedback`).
    package func noteNativeVolumeKey(_ key: PreciseVolumeMediaKey) {
        volumeFeedback.noteNativeVolumeKey(key)
    }

    /// The island's own output and keyboard light controls already show the
    /// level they set. Their changes, and the device's reading or the
    /// keyboard's write that follows a moment later, leave the open island's
    /// top row in view instead of covering it with the same level.
    package func noteOwnLevelAdjustment(_ event: NotchEvent) {
        if event == .volume { volumeFeedback.noteOwnAdjustment(); return }
        ownLevelAdjustments.note(event, at: ProcessInfo.processInfo.systemUptime)
    }

    private func ownsLevelAdjustment(_ event: NotchEvent) -> Bool {
        expanded && ownLevelAdjustments.owns(event, at: ProcessInfo.processInfo.systemUptime)
    }

    /// Levels set outside the island, like Command Bar's, report here too.
    /// False leaves the confirmation to the caller.
    @discardableResult
    package func showVolume(_ volume: Double, muted: Bool? = nil) -> Bool {
        volumeFeedback.showVolume(volume, muted: muted)
    }

    /// The Command Bar's own layout switches, which the layout notice keeps quiet.
    package func noteOwnInputSourceSwitch(to sourceID: String) {
        inputSourceFeedback.noteOwnSwitch(to: sourceID)
    }

    private func startPower() {
        guard hasBattery() else { return }
        powerSampler = PowerSampler(smc: nil)
        power = powerSampler?.sample() ?? PowerReading()
        let callback: IOPowerSourceCallbackType = { context in
            guard let context else { return }
            let owner = Unmanaged<NotchService>.fromOpaque(context).takeUnretainedValue()
            owner.powerChanged()
        }
        if let source = IOPSNotificationCreateRunLoopSource(callback, Unmanaged.passUnretained(self).toOpaque())?.takeRetainedValue() {
            powerSource = source
            CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        }
    }

    private func stopPower() {
        if let source = powerSource {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes)
            CFRunLoopSourceInvalidate(source)
        }
        powerSource = nil
        powerSampler = nil
    }

    private func powerChanged() {
        guard running, !suspended, let sampler = powerSampler else { return }
        let before = power
        let next = sampler.sample()
        power = next
        let pluggedIn = !before.externalConnected && next.externalConnected
        let low = (next.chargePercent ?? 100) <= 20 && (before.chargePercent ?? 0) > 20
        guard before.externalConnected != next.externalConnected || low
                || (before.isCharging && !next.isCharging && next.chargePercent == 100) else { return }
        let text = FeatureStrings.notch(L10n.shared.language)
        let title = low ? text.lowBattery : next.externalConnected
            ? (next.isCharging ? text.charging : next.chargePercent == 100
                ? text.charged : L10n.shared.s.powerPluggedIn) : text.onBattery
        let charged = next.externalConnected && before.isCharging && !next.isCharging && next.chargePercent == 100
        let reaction = NotchMascotSupport.powerReaction(pluggedIn: pluggedIn, charged: charged, low: low)
        show(NotchNotice(event: .battery, title: title,
                         detail: next.chargePercent.map { "\($0)%" } ?? "",
                         symbol: next.externalConnected ? "battery.100percent.bolt" : "battery.25percent",
                         mascot: reaction))
        if let reaction { reactMascot(reaction) }
    }

    private func syncVisibleConsumers() {
        syncMenuSpaceMonitoring()
        guard running, !suspended else { releaseMonitor(); return }
        if fullscreenCompact {
            services.hideCamera()
            // A copy on another display still shows the song playing.
            let copiesShowMusic = showsCopies && NotchSupport.watchesMusicActivity(in: defaults)
            if copiesShowMusic { services.startMusic() } else { services.stopMusic() }
            releaseMonitor()
            return
        }
        if !NotchCameraSupport.canPresent(expanded: expanded && !showingSections && !showingCommandBar && extensionPage == nil,
                                          selected: selected,
            appPanel: showingAppPanel, captureControls: captureControls != nil) {
            services.hideCamera()
        }
        let musicWanted = modules.contains(.music) && ((expanded && (selected == .music || (selected == .controls && NotchSupport.controls(in: defaults).contains(.music)))
            && !showingAppPanel && !showingSections && !showingCommandBar && extensionPage == nil)
            || ((!hiddenUntilHover || NotchSupport.hiddenShowsActivity(in: defaults))
                && (NotchSupport.watchesMusicActivity(in: defaults) || NotchSupport.routes(.track, in: defaults))))
        if musicWanted { services.startMusic() } else { services.stopMusic() }
        let needs = expanded && selected == .system && selectedMetric == nil && modules.contains(.system) && !showingAppPanel
            && !showingSections && !showingCommandBar && extensionPage == nil
        var detailNeeds = expanded && !showingSections ? selectedMetric?.monitorNeeds ?? .none : .none
        if needs, AppFeature.monitorDisk.isAvailable(in: defaults) { detailNeeds.disk = true }
        if needs, AppFeature.fanControl.isAvailable(in: defaults) { detailNeeds.fanSpeed = true }
        if needs, AppFeature.connectedDevices.isAvailable(in: defaults) { detailNeeds.connectedDevices = true }
        services.setMonitorDetailNeeds(detailNeeds)
        if needs != notchNeedsMonitor {
            notchNeedsMonitor = needs
            services.setMonitorVisible(needs)
        }
    }

    private func releaseMonitor() {
        services.setMonitorDetailNeeds(.none)
        guard notchNeedsMonitor else { return }
        notchNeedsMonitor = false
        services.setMonitorVisible(false)
    }
}

// MARK: - Companion

extension NotchService {
    /// Visits come every few minutes while the island rests. One is set up at
    /// a time, minutes ahead. Nothing ticks in between, and the stroll itself
    /// is Core Animation's to draw.
    fileprivate func syncMascotVisits() {
        let visits = running && NotchMascotSupport.visits(in: defaults)
        let frequency = NotchMascotSupport.visitFrequency(in: defaults)
        defer { mascotVisitsWereOn = visits; mascotFrequencyAtSync = frequency }
        guard visits else {
            nextMascotVisitWork?.cancel(); nextMascotVisitWork = nil
            // Visits turned off only stop coming: what plays now, a stroll, a
            // reaction or an entrance, plays out, and switched off it says
            // goodbye once back in its place. A stopped island ends everything.
            if let visit = mascotVisit, visit.kind != .farewell, !running { endMascotVisit() }
            return
        }
        // Turned on just now: it says hello almost at once. Coming out from
        // behind the camera as it is switched on is that hello already.
        if !mascotVisitsWereOn {
            if mascotVisit?.kind != .arrive {
                scheduleMascotVisit(after: NotchMascotSupport.welcomeDelay, greeting: .wink)
            }
        } else if mascotVisit == nil, nextMascotVisitWork == nil || mascotFrequencyAtSync != frequency {
            // A new pace takes effect now, not after the visit already planned.
            scheduleMascotVisit(after: NotchMascotSupport.nextVisitDelay(frequency))
        }
    }

    fileprivate func scheduleMascotVisit(after delay: TimeInterval, greeting: NotchMascotMood? = nil) {
        nextMascotVisitWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.beginMascotVisit(greeting: greeting) }
        nextMascotVisitWork = work
        schedule(delay, work)
    }

    /// `asked` is a hello Settings asked for, which comes whatever the visits.
    private func beginMascotVisit(greeting: NotchMascotMood?, asked: Bool = false) {
        nextMascotVisitWork = nil
        guard asked || NotchMascotSupport.visits(in: defaults) else { return }
        // Busy, hidden or out of room: it tries again on its next visit.
        guard canHostMascotVisit(), mascotVisit == nil else {
            scheduleMascotVisit(after: NotchMascotSupport.nextVisitDelay(NotchMascotSupport.visitFrequency(in: defaults)))
            return
        }
        // Low Power Mode keeps it at rest, and a pending visit simply comes later.
        guard asked || !ProcessInfo.processInfo.isLowPowerModeEnabled else {
            scheduleMascotVisit(after: NotchMascotSupport.nextVisitDelay(NotchMascotSupport.visitFrequency(in: defaults)))
            return
        }
        // Without motion a stroll over an activity hides its strip for
        // seconds: it waits for the island to rest, and a hello asked for
        // plays in its own wing. Hidden in an island with nothing else to
        // show, it covers nothing and comes out all the same.
        let coversNothing = mascotRestsInView || (mascotTucked && idleContent == .none && compactActivity == nil)
        if reducesMotion(), !coversNothing {
            if asked { beginMascotCameo(.celebrate) } else { scheduleMascotVisit(after: NotchMascotSupport.nextVisitDelay(NotchMascotSupport.visitFrequency(in: defaults))) }
            return
        }
        let visit = NotchMascotVisit(id: UUID(), kind: mascotRestsInView ? .lap : .pass,
                                     greeting: greeting ?? NotchMascotSupport.greeting(), start: CACurrentMediaTime())
        setMascotVisit(visit)
        // Every stroll ends out of sight or where it rests, so its last frame
        // hands the strip straight back.
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(visit.duration, work)
    }

    fileprivate func endMascotVisit() {
        mascotVisitWork?.cancel(); mascotVisitWork = nil
        guard let ended = mascotVisit else { return }
        // Gone behind the camera from a reaction over an activity that left
        // meanwhile, it comes back out to its place rather than appear there.
        if ended.kind.reaction != nil, mascotRestsInView, CACurrentMediaTime() >= ended.start + ended.duration - 0.05,
           !reducesMotion() {
            // From the moment it went behind the camera, which a late timer missed.
            let back = NotchMascotVisit(id: UUID(), kind: .arrive, greeting: .idle,
                                        start: max(ended.start + ended.duration, CACurrentMediaTime() - 0.1))
            setMascotVisit(back)
            let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
            mascotVisitWork = work
            schedule(back.duration, work)
            return
        }
        // Switched off while it strolled to its place: it says goodbye from
        // there rather than vanish, as it does switched off at rest.
        if running, !NotchMascotSupport.isEnabled(in: defaults), !ended.kind.endsOutOfSight, ended.kind != .farewell,
           !reducesMotion(), idleContent == .none, compactActivity == nil,
           !mascotInBar, canHostMascotVisit() {
            let farewell = NotchMascotVisit(id: UUID(), kind: .farewell, greeting: .happy, start: CACurrentMediaTime())
            setMascotVisit(farewell)
            let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
            mascotVisitWork = work
            schedule(farewell.duration, work)
            return
        }
        setMascotVisit(nil)
        // A side chosen while it was out takes effect now.
        if mascotSideAtSync != NotchMascotSupport.side(in: defaults) {
            syncMascotSide()
            if mascotVisit != nil { return }
        }
        if running, NotchMascotSupport.visits(in: defaults) { scheduleMascotVisit(after: NotchMascotSupport.nextVisitDelay(NotchMascotSupport.visitFrequency(in: defaults))) }
    }

    /// Back at rest in view while it reacted over an activity that has gone
    /// meanwhile: standing in its place, or on its way there, it stays once
    /// its reaction is over instead of going behind the camera.
    fileprivate func mascotReturnedToRest() {
        guard let visit = mascotVisit, let reaction = visit.kind.reaction else { return }
        let landed = visit.start + (visit.kind == .linger(reaction) ? 0 : NotchMascotMotion.cameoArrival)
        let now = CACurrentMediaTime()
        // Already on its way behind the camera, it comes back out once gone.
        guard now < landed + NotchMascotMotion.cameoHold(reaction) - 0.05 else { return }
        // It ends where it landed, its reaction playing on there.
        let wait = max(0, landed + 0.05 - now)
        mascotVisitWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, self.mascotVisit?.id == visit.id else { return }
            if self.mascotRestsInView { self.endMascotVisit(); return }
            // Something took its place again: it leaves as it came for.
            let leave = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
            self.mascotVisitWork = leave
            self.schedule(max(0, visit.start + visit.duration - CACurrentMediaTime()), leave)
        }
        mascotVisitWork = work
        schedule(wait, work)
    }

    /// Turned on while the closed island rests with nothing else to show, it
    /// hops out from behind the camera as its wings open, or into a capsule
    /// at its near end, and so it does when it stops hiding in the island.
    /// Turned off there, it gives a glad hop and goes behind the camera, and
    /// the wings fold once it is gone, since the farewell keeps it drawn
    /// until then. Hidden in the island, it is gone already.
    fileprivate func stageMascotEntrance(arriving: Bool) {
        // A stroll under way when it is turned off finishes first and says
        // goodbye after. One turned back on mid-farewell comes out from where it went.
        guard !reducesMotion(), idleContent == .none,
              compactActivity == nil, !mascotInBar, arriving || !mascotTucked, canHostMascotVisit(),
              arriving ? mascotVisit == nil || mascotVisit?.kind == .farewell : mascotVisit == nil else { return }
        let visit = NotchMascotVisit(id: UUID(), kind: arriving ? .arrive : .farewell,
                                     greeting: arriving ? .wink : .happy, start: CACurrentMediaTime())
        mascotVisitWork?.cancel()
        mascotStepBackWork?.cancel(); mascotStepBackWork = nil
        mascotVisit = visit
        mascotStepsAside = false
        // The wings fold the moment a farewell is out of sight.
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(visit.duration, work)
    }

    // MARK: Hiding when idle

    /// Hiding in the island when idle, as Settings has it. At launch it starts
    /// hidden, and switched on it comes out to say hello and hides a quiet
    /// while later. Turned on, it goes in at once, and turned off, it comes
    /// back out to rest. True when that changes what the closed island holds.
    fileprivate func syncMascotHiding(switchedOn: Bool) -> Bool {
        let hides = NotchMascotSupport.hidesWhenIdle(in: defaults)
        let previous = mascotHidesAtSync
        mascotHidesAtSync = hides
        var toggled = false
        if previous == nil {
            mascotTucked = hides
        } else if switchedOn {
            mascotTucked = false
        } else if previous != hides, mascotOn {
            toggled = true
            if !hides { untuckMascot() } else if !stageMascotTuck() {
                scheduleMascotTuck(after: NotchMascotSupport.hideRetry, now: true)
            }
        }
        if !hides {
            mascotTuckWork?.cancel(); mascotTuckWork = nil
        } else if !mascotTucked, mascotTuckWork == nil {
            // Out of the island, a quiet while is always counting.
            scheduleMascotTuck(after: NotchMascotSupport.hideDelay)
        }
        return toggled
    }

    /// Something happened where it is, or it came to rest: hiding when idle,
    /// it waits a whole quiet while from now before it goes into the island.
    fileprivate func noteMascotStirred() {
        mascotStirred = CACurrentMediaTime()
    }

    /// `now` hides it as soon as it is free, without waiting for quiet.
    private func scheduleMascotTuck(after delay: TimeInterval, now: Bool = false) {
        mascotTuckWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.tuckMascotIfQuiet(now: now) }
        mascotTuckWork = work
        schedule(delay, work)
    }

    /// A quiet while after it last did anything, it goes into the island,
    /// which takes back its own size. Anything it does meanwhile starts the
    /// while over, and so one check is planned at a time, never a tick.
    private func tuckMascotIfQuiet(now: Bool) {
        mascotTuckWork = nil
        guard running, mascotHidesAtSync == true, !mascotTucked else { return }
        let quiet = CACurrentMediaTime() - mascotStirred
        if !now, quiet < NotchMascotSupport.hideDelay - 0.05 {
            scheduleMascotTuck(after: NotchMascotSupport.hideDelay - quiet)
            return
        }
        // The pointer on it looks at it or pets it, and it stays meanwhile.
        if !now, mascotRestsInView, windowHost?.containsHover(pointer()) == true {
            scheduleMascotTuck(after: NotchMascotSupport.hideRetry)
            return
        }
        guard stageMascotTuck() else {
            scheduleMascotTuck(after: NotchMascotSupport.hideRetry, now: now)
            return
        }
        refreshPresentation()
    }

    /// Hides it in the island. Where the closed island shows it at rest, it
    /// yawns and hops in behind the camera, or walks out at a capsule's far
    /// end, and the wings fold once it is gone. Anywhere else it is simply
    /// in there when the island rests again. False while it is busy with a
    /// visit, a reaction, the Command Bar or the island opening around it.
    private func stageMascotTuck() -> Bool {
        // A reaction still waiting to be seen comes first. One past its time never will be.
        let reacting = pendingMascotReaction.map { CACurrentMediaTime() <= $0.deadline } ?? false
        guard mascotVisit == nil, !reacting, !mascotBridging, !mascotInBar else { return false }
        let shown = mascotRestsInView && canHostMascotVisit()
        mascotTucked = true
        mascotTuckWork?.cancel(); mascotTuckWork = nil
        guard shown, !reducesMotion() else { return true }
        let tuck = NotchMascotVisit(id: UUID(), kind: NotchMascotSupport.hideAway, greeting: .idle,
                                    start: CACurrentMediaTime())
        mascotVisitWork?.cancel()
        mascotStepBackWork?.cancel(); mascotStepBackWork = nil
        mascotVisit = tuck
        // An activity arriving as it yawns finds its wing covered, as for any
        // reaction it stays to play, and has it back as the companion goes
        // behind the camera, timed as setMascotVisit times every reaction.
        mascotStepsAside = true
        if let handBack = NotchMascotMotion.handBack(of: tuck.kind, floats: geometry.floats) {
            let back = DispatchWorkItem { [weak self] in
                self?.mascotStepBackWork = nil
                self?.mascotStepsAside = false
            }
            mascotStepBackWork = back
            schedule(handBack, back)
        }
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(tuck.duration, work)
        return true
    }

    /// Hiding turned off: it comes back out to rest, as when switched on.
    private func untuckMascot() {
        guard mascotTucked else { return }
        mascotTucked = false
        if !expanded { stageMascotEntrance(arriving: true) }
    }

    /// Settings asks it to say hello now: a stroll where it rests or over
    /// what the closed island shows. False when the island has no room for
    /// it at the moment.
    @discardableResult
    package func greetMascot() -> Bool {
        guard NotchMascotSupport.isEnabled(in: defaults), mascotVisit == nil else { return false }
        guard canHostMascotVisit() else { return false }
        nextMascotVisitWork?.cancel()
        beginMascotVisit(greeting: .wink, asked: true)
        return mascotVisit != nil
    }

    /// A visit needs the closed island on screen with room for the companion,
    /// whatever it shows. The companion coming back from the bar is not out in it.
    private func canHostMascotVisit(returning: Bool = false) -> Bool {
        showsSystemFeedback && !hiddenUntilHover && (returning || !mascotInBar) && !expanded && !peeking && !dragPlaceholder && notice == nil
            && captureControls == nil && !showsCompactActivityPicker && !fullscreenCompact
            && panel?.isVisible == true && mascotHasRoom
    }

    /// Whether the closed island has room for the companion: a wing beside
    /// the camera wide enough for it, at rest or in the activity's strip,
    /// or a capsule.
    private var mascotHasRoom: Bool {
        guard let activity = compactActivity else { return geometry.floats || geometry.restingWingWidth > 0 }
        return mascotTrack(overActivityStrip: compactStripSize(for: activity, companion: compactCompanion)) != nil
    }

    /// Where the companion comes out over the activity strip of `size` the
    /// island shows, or nil when that strip has no room for it.
    package func mascotTrack(overActivityStrip size: CGSize) -> NotchMascotTrack? {
        // Switched off, a visit under way still plays out over the strip.
        guard mascotOn || mascotVisit != nil else { return nil }
        return NotchMascotSupport.track(overActivity: geometry.floats ? geometry : compactActivityGeometry, size: size,
                                        side: mascotSide)
    }

    /// It rests in the closed island now, rather than only visiting it.
    private var mascotRestsInView: Bool { mascotAtRest && compactActivity == nil }

    // MARK: Command Bar

    /// Where a drop for the Command Bar leaves the closed island: its visible
    /// shape on screen, a capsule without the margins it floats in, or nil
    /// when the island cannot show one. The bar opens on the display the
    /// pointer is on, so the island must be there.
    package func commandBarDropSource() -> CGRect? {
        guard acceptsSystemFeedback, !hiddenUntilHover, !fullscreenCompact, !expanded, captureControls == nil,
              panel?.isVisible == true, let frame = windowHost?.visibleFrame, !frame.isEmpty,
              // The top pixel row is the screen's too, where CGRect.contains says no.
              NSMouseInRect(pointer(), geometry.screen, false) else { return nil }
        let gap = geometry.floatingGap ?? 0
        return frame.insetBy(dx: 0, dy: min(gap, frame.height / 2 - 1))
    }

    /// Opens the island around the Command Bar and hands over its panel,
    /// which then holds the keyboard. Nil when the island cannot open here.
    package func presentCommandBar() -> NSPanel? {
        guard NotchSupport.isEnabled(in: defaults), acceptsUserInteraction, !hiddenInFullscreen, captureControls == nil,
              !heldDrag, NSMouseInRect(pointer(), geometry.screen, false), let panel else { return nil }
        // The keyboard first, before the island changes shape, so keys typed
        // right after the shortcut wait here for the bar's field.
        panel.acceptsKeyFocus = true
        panel.makeKey()
        MainActor.assumeIsolated { services.closeMenuPopover() }
        hoverState.open()
        hoverWork?.cancel()
        if !expanded { removeHoverExitMonitors(); pointerVisited = false }
        mutatePresentation(transitionContent: expanded ? .replace : .reveal) {
            showingCommandBar = true
            showingAppPanel = false
            showingSections = false
            editingSections = false
            selectedMetric = nil
            peeking = false
            openedByHover = false
            expanded = true
            if notice?.notificationID != nil { noticeWork?.cancel(); noticeWork = nil; noticeQueue.clear() }
        }
        inside = windowHost?.containsHover(pointer()) == true
        if inside { pointerVisited = true }
        installEventMonitors()
        syncVisibleConsumers()
        panel.makeKey()
        return panel
    }

    /// The companion leaves the island for the Command Bar's drop, and comes
    /// back to rest once the drop has risen into it again. Back from a drop
    /// it saw rise, it hops out from behind the camera to its place,
    /// wearing `homecoming` until it lands, unless it hides in the island.
    package func setMascotInBar(_ away: Bool, homecoming: NotchMascotMood? = nil) {
        guard away != mascotInBar else { return }
        if away, mascotVisit != nil { endMascotVisit() }
        let home = homecoming.flatMap { mood -> NotchMascotVisit? in
            guard !away, !reducesMotion(), NotchMascotSupport.isEnabled(in: defaults),
                  !mascotTucked, idleContent == .none, compactActivity == nil, canHostMascotVisit(returning: true)
            else { return nil }
            return NotchMascotVisit(id: UUID(), kind: .home, greeting: mood, start: CACurrentMediaTime())
        }
        mutatePresentation {
            mascotInBar = away
            if let home { mascotVisit = home }
        }
        guard let home else { return }
        mascotVisitWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(home.duration + 0.1, work)
    }

    /// A notice that carries the companion arrives while it rests in view:
    /// it stays in sight and steps into the notice, from beside the camera
    /// to the notice's end, a little smaller, as the notice comes in. Its
    /// centre's offset from the camera's before, nil when it is not there.
    package func mascotNoticeBridgeStart(for incoming: NotchNotice) -> CGFloat? {
        // Another notice in place of the one it stepped into ends its step.
        if mascotBridging, notice != nil { endMascotBridgeNow() }
        guard incoming.mascot != nil, notice == nil, noticeCanPresent, mascotVisit == nil,
              NotchMascotSupport.isEnabled(in: defaults), geometry.isNotched, !geometry.floats,
              !reducesMotion(),
              mascotRestsInView, canHostMascotVisit() else { return nil }
        endMascotBridgeNow()
        let from = mascotClosedOffset
        mascotBridgeLift = mascotClosedTrack.hop(0.22)
        showMascotBridge(from: from, to: from, duration: 0)
        mascotBridgeTarget = .notice(incoming)
        mascotBridging = true
        return from
    }

    package func bridgeMascotIntoNotice(_ shown: NotchNotice, from: CGFloat) {
        guard notice == shown, let reaction = shown.mascot else { endMascotBridgeNow(); return }
        let scale = mascotNoticeScale
        // As long as the notice takes to come in.
        let duration: TimeInterval = 0.45
        showMascotBridge(from: from, to: shown.mascotOffset(in: geometry), duration: duration, scale: (1, scale),
                         trailsGrowth: true)
        // On the way it plays the notice's reaction, in step with the notice's own.
        if NotchMascotSupport.reacts(in: defaults) {
            windowHost?.reactMascotBridge(NotchMascotReactionEvent(id: UUID(), reaction: reaction,
                                                                   start: CACurrentMediaTime()),
                                          lift: NotchMascotSupport.noticeSize * 0.32 / scale)
        }
        scheduleMascotBridgeEnd(after: duration)
    }

    /// The notice it stood in leaves while it rests in view: it steps back
    /// out to its place beside the camera, growing to its size there. Its
    /// centre's offset in the notice, nil when it was not in one.
    package func mascotNoticeBridgeBackStart(from ending: NotchNotice?) -> CGFloat? {
        guard let ending, ending.mascot != nil, NotchMascotSupport.isEnabled(in: defaults), mascotVisit == nil,
              geometry.isNotched, !geometry.floats, !reducesMotion(),
              mascotRestsInView else { return nil }
        // Where the notice draws it, before the notice starts to leave.
        endMascotBridgeNow()
        let from = ending.mascotOffset(in: geometry)
        let scale = mascotNoticeScale
        mascotBridgeLift = mascotClosedTrack.hop(0.22)
        showMascotBridge(from: from, to: from, duration: 0, scale: (scale, scale))
        mascotBridgeTarget = .rest
        mascotBridging = true
        return from
    }

    package func bridgeMascotHome(from: CGFloat) {
        // Only with nothing over the resting island once the notice is gone.
        guard mascotRestsInView, canHostMascotVisit() else { endMascotBridgeNow(); return }
        // The notice fades out, and the resting island back in, meanwhile.
        let duration: TimeInterval = 0.45
        // A little hop home, over the notice's words as they fade.
        showMascotBridge(from: from, to: mascotClosedOffset, duration: duration, scale: (mascotNoticeScale, 1),
                         hop: mascotClosedTrack.hop(0.22))
        scheduleMascotBridgeEnd(after: duration)
    }

    /// How much smaller a notice draws it than its resting place does.
    private var mascotNoticeScale: CGFloat {
        NotchMascotSupport.noticeSize / NotchMascotSupport.size(stripHeight: geometry.stripHeight, floats: false)
    }

    private func showMascotBridge(from: CGFloat, to: CGFloat, duration: TimeInterval,
                                  scale: (from: CGFloat, to: CGFloat) = (1, 1), trailsGrowth: Bool = false,
                                  hop: CGFloat = 0) {
        windowHost?.bridgeMascot(look: NotchMascotSupport.look(in: defaults),
                                 size: NotchMascotSupport.size(stripHeight: geometry.stripHeight, floats: false),
                                 mood: mascotRestingMood, from: from, to: to,
                                 baseline: geometry.stripHeight / 2 + 0.5, duration: duration, scale: scale,
                                 trailsGrowth: trailsGrowth, hop: hop)
    }

    /// Once the content it stood in for has come in: the strip or notice
    /// beneath shows it again, and a frame later the stand-in goes.
    private func scheduleMascotBridgeEnd(after duration: TimeInterval) {
        mascotBridgeWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            self.mascotBridgeWork = nil
            self.mascotBridging = false
            self.mascotBridgeTarget = nil
            self.schedule(0.05, DispatchWorkItem { [weak self] in
                guard let self, !self.mascotBridging else { return }
                self.windowHost?.endMascotBridge()
            })
        }
        mascotBridgeWork = work
        schedule(duration, work)
    }

    /// A step under way ends at once, the companion back where it is drawn.
    private func endMascotBridgeNow(fading: Bool = false) {
        mascotBridgeWork?.cancel(); mascotBridgeWork = nil
        mascotBridgeTarget = nil
        if mascotBridging { mascotBridging = false }
        windowHost?.endMascotBridge(fading: fading)
    }

    /// Whether what the stand-in is headed for still draws the companion.
    private var mascotBridgeTargetShows: Bool {
        switch mascotBridgeTarget {
        case .rest: return mascotRestsInView && canHostMascotVisit()
        case .notice(let shown): return notice == shown && !noticeExpanded && noticeCanPresent
        case nil: return true
        }
    }

    /// Where it rests in the closed island.
    private var mascotClosedTrack: NotchMascotTrack {
        NotchMascotSupport.track(stripWidth: geometry.collapsed.width, stripHeight: geometry.stripHeight,
                                 wing: geometry.restingWingWidth, cameraWidth: geometry.cameraWidth,
                                 floats: false, bodyHeight: geometry.stripBodyHeight, side: mascotSide)
    }

    /// Its centre's offset from the camera's where it rests closed.
    private var mascotClosedOffset: CGFloat { mascotClosedTrack.rest - geometry.collapsed.width / 2 }

    /// The companion moved to the camera's other side in Settings: from where
    /// it rested it goes behind the camera, across, and out on the new side.
    private func syncMascotSide() {
        let side = NotchMascotSupport.side(in: defaults)
        let previous = mascotSideAtSync
        // A visit under way finishes on the side it set out on, or its path
        // would turn around mid-way; the side chosen since follows once it
        // is over.
        guard previous == nil || mascotVisit == nil else { return }
        mascotSideAtSync = side
        // Across, behind the camera, where it rests closed.
        guard let previous, previous != side, !geometry.floats,
              !reducesMotion(),
              mascotRestsInView, canHostMascotVisit() else { return }
        let cross = NotchMascotVisit(id: UUID(), kind: .cross, greeting: .wink, start: CACurrentMediaTime())
        mutatePresentation { mascotVisit = cross }
        mascotVisitWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(cross.duration + 0.1, work)
    }

    /// Keep Awake starting or ending. Checked as the island refreshes too: a
    /// timed session sets its end first, and the refresh for that can draw
    /// the session's strip before word of the session itself arrives, too
    /// late for the companion to stay and react where it rested.
    fileprivate func syncMascotKeepAwake() {
        let active = services.keepAwakeActive
        let saw = mascotSawKeepAwake
        // Noted first: the reaction refreshes the island, which looks again.
        mascotSawKeepAwake = active
        // The value it starts with is no news.
        guard let saw, saw != active, NotchMascotSupport.isEnabled(in: defaults) else { return }
        objectWillChange.send()
        reactMascot(active ? .perk : .yawn)
    }

    /// An AI agent getting to work where the companion rests: it stays in its
    /// wing with a ready face as the agent's strip takes its place, then
    /// goes behind the camera and leaves the agent's mark there. Checked as
    /// the island refreshes, before that strip is drawn, at most once in a
    /// while.
    fileprivate func syncMascotAgents() {
        // Agents already at work when the app opens are no news: their logs
        // are read after the island first shows.
        guard services.agentUsage.loaded else { return }
        let working = hasAgentActivity
        let saw = mascotSawAgents
        mascotSawAgents = working
        guard saw == false, working, mascotRestedInView, NotchMascotSupport.reacts(in: defaults) else { return }
        let now = CACurrentMediaTime()
        guard now - lastMascotAgentStart > NotchMascotSupport.agentStartInterval else { return }
        lastMascotAgentStart = now
        reactMascot(.ready, patience: 1)
    }

    /// The event the island counted down to begins: the companion bounces,
    /// beside its time left or where it rests.
    fileprivate func syncMascotCalendar() {
        let countdown = services.calendarCountdown
        defer { mascotSawCountdown = countdown }
        guard NotchMascotSupport.eventBegan(from: mascotSawCountdown, to: countdown, at: Date()) else { return }
        reactMascot(.bounce)
    }

    /// Music started: once the song's strip has settled, the companion comes
    /// out to bob along, if the music still plays, at most once in a while.
    fileprivate func mascotHearsMusic() {
        let now = CACurrentMediaTime()
        guard NotchMascotSupport.reacts(in: defaults), now - lastMascotGroove > NotchMascotSupport.grooveInterval else { return }
        schedule(NotchMascotSupport.grooveDelay, DispatchWorkItem { [weak self] in
            guard let self, self.services.playback?.isPlaying == true else { return }
            self.reactMascot(.groove, patience: 3)
        })
    }

    /// Something happened the companion can react to. It plays where it
    /// rests, or out from behind the camera over whatever the closed island
    /// shows, now or as soon as the island closes again, if it does soon
    /// enough, and never twice in a row.
    /// `delay` holds it back a moment, so a reaction asked for right after
    /// takes its place, as a command's own does the Command Bar's cheer.
    package func reactMascot(_ reaction: NotchMascotReaction, patience: TimeInterval = NotchMascotReactionGate.patience,
                             after delay: TimeInterval = 0) {
        guard NotchMascotSupport.reacts(in: defaults) else { return }
        // A notice on screen that shows the companion plays it there already.
        if notice?.mascot == reaction, noticeCanPresent {
            _ = mascotReactionGate.admits(reaction, at: CACurrentMediaTime())
            return
        }
        let now = CACurrentMediaTime()
        pendingMascotReaction = (reaction, now + delay + patience, now + delay)
        flushMascotReaction()
    }

    /// Hands a waiting reaction to the companion once the closed island shows
    /// with room for it, and no visit is under way. A countdown it watches
    /// ends once the timer's strip is no longer the one the island shows.
    fileprivate func flushMascotReaction() {
        if mascotVisit?.kind.watchesTimer == true, compactActivity != .timer {
            endMascotCountdown(retreating: false)
        }
        guard let pending = pendingMascotReaction else { return }
        let now = CACurrentMediaTime()
        guard now <= pending.deadline, NotchMascotSupport.reacts(in: defaults) else { pendingMascotReaction = nil; return }
        guard now >= pending.notBefore else {
            mascotReactionFlushWork?.cancel()
            let work = DispatchWorkItem { [weak self] in
                self?.mascotReactionFlushWork = nil
                self?.flushMascotReaction()
            }
            mascotReactionFlushWork = work
            schedule((pending.notBefore - now), work)
            return
        }
        guard mascotVisit == nil, canHostMascotVisit() else { return }
        // Back at rest as the activity that held its place leaves, it
        // crossfades in there first, and a hop played at once would be half
        // seen over the strip going away: the reaction waits until the island
        // draws it at rest and the crossfade is over.
        if mascotRestsInView, !mascotBridging {
            guard mascotRestedInView else { return }
            let shows = mascotBackAtRest + NotchMascotMotion.restCrossfade
            if now < shows {
                pendingMascotReaction = (pending.reaction, max(pending.deadline, shows + 0.5), shows)
                flushMascotReaction()
                return
            }
        }
        pendingMascotReaction = nil
        guard mascotReactionGate.admits(pending.reaction, at: now) else { return }
        // Its wait for the next song counts from a groove it played, not one
        // that never came, as when music started right after another reaction.
        if pending.reaction == .groove { lastMascotGroove = now }
        // An activity that has just taken its place finds it still there.
        if mascotRestsInView {
            let event = NotchMascotReactionEvent(id: UUID(), reaction: pending.reaction, start: now)
            mascotReaction = event
            // Standing in the window's own layer as it steps into a notice or
            // back out, it plays the reaction there too, in step with the one
            // the strip shows once the island settles.
            if mascotBridging { windowHost?.reactMascotBridge(event, lift: mascotBridgeLift) }
        } else {
            beginMascotCameo(pending.reaction, lingering: mascotJustRested && compactActivity != nil)
        }
    }

    /// The last seconds of a countdown the closed island shows: the companion
    /// comes out over the timer's mark and watches the reading run out. A
    /// capsule has no camera to come from, so it stays as it is.
    package func watchMascotCountdown(remaining: TimeInterval) {
        guard NotchMascotSupport.reacts(in: defaults), remaining > 1, mascotVisit == nil, compactActivity == .timer,
              !geometry.floats, canHostMascotVisit() else { return }
        let watch = NotchMascotVisit(id: UUID(), kind: .countdown(remaining), greeting: .idle,
                                     start: CACurrentMediaTime())
        setMascotVisit(watch)
        mascotVisitWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(watch.duration, work)
    }

    /// The countdown it watches ran out, stopped or went away. Paused, with
    /// its strip still there, it goes back behind the camera; otherwise the
    /// strip that held it is gone and so is it.
    package func endMascotCountdown(retreating: Bool) {
        guard let visit = mascotVisit, case .countdown = visit.kind else { return }
        guard retreating, compactActivity == .timer, !geometry.floats else { endMascotVisit(); return }
        let retreat = NotchMascotVisit(id: UUID(), kind: .retreat, greeting: .idle, start: CACurrentMediaTime())
        setMascotVisit(retreat)
        mascotVisitWork?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(retreat.duration, work)
    }

    /// Over what the closed island shows, the companion comes out from behind
    /// the camera, plays `reaction` where it would rest, and goes back.
    private func beginMascotCameo(_ reaction: NotchMascotReaction, lingering: Bool = false) {
        let cameo = NotchMascotVisit(id: UUID(), kind: lingering ? .linger(reaction) : .cameo(reaction), greeting: .idle,
                                     start: CACurrentMediaTime())
        setMascotVisit(cameo)
        mascotVisitWork?.cancel()
        // Its last frame puts it behind the camera, and what it covered comes back.
        let work = DispatchWorkItem { [weak self] in self?.endMascotVisit() }
        mascotVisitWork = work
        schedule(cameo.duration, work)
    }

    /// A visit starting or ending changes no shape, so what it walks over
    /// steps aside and comes back with its strip's short fade.
    private func setMascotVisit(_ visit: NotchMascotVisit?) {
        mascotStepBackWork?.cancel(); mascotStepBackWork = nil
        mascotVisit = visit
        mascotStepsAside = visit != nil
        refreshPresentation()
        // A cameo hands the strip back on its way home, timed from the
        // visit's own start, which its drawing follows.
        guard let visit, let handBack = NotchMascotMotion.handBack(of: visit.kind, floats: geometry.floats) else { return }
        let work = DispatchWorkItem { [weak self] in
            self?.mascotStepBackWork = nil
            self?.mascotStepsAside = false
        }
        mascotStepBackWork = work
        schedule(max(0, visit.start + handBack - CACurrentMediaTime()), work)
    }

    /// Puts `window` just under the island's, so what grows out of its edge
    /// comes from behind it, and what rises into it goes behind it.
    package func orderBelowIsland(_ window: NSWindow) {
        guard let panel, panel.isVisible else { window.orderFrontRegardless(); return }
        window.order(.below, relativeTo: panel.windowNumber)
    }

    /// The bar closed itself, and the island closes with it.
    package func dismissCommandBar() {
        guard showingCommandBar else { return }
        collapse()
    }

    /// The island closed around the bar, from a click away or a page opened
    /// in its place, and the bar closes too.
    fileprivate func commandBarDidClose() {
        commandBarHeight = nil
        measuredCommandBarHeight = nil
        Self.collaborators.commandBarIslandDidClose()
    }

    package func updateCommandBarHeight(_ height: CGFloat) {
        guard showingCommandBar, height.isFinite, height > 0 else { return }
        let measured = ceil(height)
        guard (measuredCommandBarHeight ?? commandBarHeight) != measured else { return }
        let waiting = measuredCommandBarHeight != nil
        measuredCommandBarHeight = measured
        guard !waiting else { return }
        // SwiftUI measures the bar while it draws the rows, and a resize asked
        // for here reaches the screen only with them, tens of milliseconds
        // later: the opening island then jumped back to where it had been.
        // On the next turn of the main loop the resize goes out at once.
        DispatchQueue.main.async { [weak self] in
            guard let self, let measured = self.measuredCommandBarHeight else { return }
            self.measuredCommandBarHeight = nil
            guard self.showingCommandBar, self.commandBarHeight != measured else { return }
            self.commandBarHeight = measured
            self.refreshPresentation()
        }
    }
}

extension NSScreen {
    package var notchDisplayID: CGDirectDisplayID {
        (deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value ?? 0
    }
}
