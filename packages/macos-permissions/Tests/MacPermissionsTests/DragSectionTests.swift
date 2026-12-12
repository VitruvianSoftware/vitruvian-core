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
@testable import MacPermissions
import XCTest

/// The drag section: which rows get it, what it says by macOS version and row
/// state, and the icon's drag.
@MainActor
final class DragSectionTests: XCTestCase {
    private let relay = URL(fileURLWithPath: "/Applications/Vitruvian Desktop Relay.app")
    private let thisApp = URL(fileURLWithPath: "/Applications/Example.app")
    private let macOS27_2_1 = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 1)
    private let macOS27_3 = OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0)
    private let macOS28 = OperatingSystemVersion(majorVersion: 28, minorVersion: 0, patchVersion: 0)

    // MARK: Constants

    func testConstants() {
        XCTAssertEqual(GuideConstants.dragPermissions, [.fullDiskAccess, .screenRecording, .accessibility])
        XCTAssertEqual(GuideConstants.dragThreshold, 4)
        XCTAssertEqual(GuideConstants.dragLevelRaise, 2)
        XCTAssertEqual(GuideConstants.spotlightDim, 0.5)
        XCTAssertEqual(GuideConstants.ringWidth, 2)
        XCTAssertEqual(GuideConstants.ringOpacity, 0.55)
        XCTAssertEqual(GuideConstants.spotlightFadeIn, 0.18)
        XCTAssertEqual(GuideConstants.dropTargetInterval, 1.0 / 30, accuracy: 1e-12)
        XCTAssertEqual(GuideConstants.listHoleCornerRadius, 12)
        XCTAssertEqual(GuideConstants.openPanelHoleCornerRadius, 14)
        XCTAssertEqual(GuideConstants.parkedTimeout, 600)
        // Between the panel at rest (floating) and the panel lifted for a drag (floating + 2),
        // and below modal panels, so the Open panel shows above the dim.
        XCTAssertEqual(GuideConstants.spotlightLevel.rawValue, NSWindow.Level.floating.rawValue + 1)
        XCTAssertLessThan(GuideConstants.spotlightLevel.rawValue, NSWindow.Level.modalPanel.rawValue)
    }

    /// Task 6's numbers live in GuideConstants too, and the old names are the same values.
    func testDockingNumbersAreGuideConstants() {
        XCTAssertEqual(GuideConstants.settingsMainLayer, 0)
        XCTAssertEqual(GuideConstants.minimumWindowAlpha, 0.05)
        XCTAssertEqual(GuideConstants.minimumWindowSize, CGSize(width: 300, height: 200))
        XCTAssertEqual(GuideConstants.settingsSidebarWidth, 232)
        XCTAssertEqual(GuideConstants.settingsToolbarHeight, 52)
        XCTAssertEqual(GuideConstants.settingsPaneInset, 12)
        XCTAssertEqual(GuideConstants.settlePollInterval, 0.1)
        XCTAssertEqual(GuideConstants.settleTimeout, 6)
        XCTAssertEqual(GuideConstants.dockGap, 16)
        XCTAssertEqual(GuideConstants.dockInDuration, 0.35)
        XCTAssertEqual(GuideConstants.followDuration, 0.25)
        XCTAssertEqual(GuideConstants.followInterval, 1.0 / 30, accuracy: 1e-12)
        XCTAssertEqual(GuideConstants.parkedInterval, 0.1)
        XCTAssertEqual(GuideConstants.moveGrace, 2)
        XCTAssertEqual(GuideConstants.frameTolerance, 1)
        XCTAssertEqual(GuideConstants.coverageGridSize, 12)
        XCTAssertEqual(GuideConstants.coverageHiddenThreshold, 0.6)
        XCTAssertEqual(GuideConstants.openPanelWatchInterval, 0.1)

        XCTAssertEqual(SettingsWindowLocator.mainLayer, GuideConstants.settingsMainLayer)
        XCTAssertEqual(SettingsWindowLocator.minimumAlpha, GuideConstants.minimumWindowAlpha)
        XCTAssertEqual(SettingsWindowLocator.minimumSize, GuideConstants.minimumWindowSize)
        XCTAssertEqual(Coverage.sidebarWidth, GuideConstants.settingsSidebarWidth)
        XCTAssertEqual(Coverage.toolbarHeight, GuideConstants.settingsToolbarHeight)
        XCTAssertEqual(Coverage.inset, GuideConstants.settingsPaneInset)
        XCTAssertEqual(Coverage.gridSize, GuideConstants.coverageGridSize)
        XCTAssertEqual(Coverage.hiddenThreshold, GuideConstants.coverageHiddenThreshold)
        XCTAssertEqual(SettleDetector.pollInterval, GuideConstants.settlePollInterval)
        XCTAssertEqual(SettleDetector.timeout, GuideConstants.settleTimeout)
        XCTAssertEqual(DockGeometry.gap, GuideConstants.dockGap)
        XCTAssertEqual(DockMove.dockIn.duration, GuideConstants.dockInDuration)
        XCTAssertEqual(DockMove.home.duration, GuideConstants.dockInDuration)
        XCTAssertEqual(DockMove.follow.duration, GuideConstants.followDuration)
        XCTAssertEqual(SidecarEngine.followInterval, GuideConstants.followInterval)
        XCTAssertEqual(SidecarEngine.parkedInterval, GuideConstants.parkedInterval)
        XCTAssertEqual(SidecarEngine.grace, GuideConstants.moveGrace)
        XCTAssertEqual(SidecarEngine.tolerance, GuideConstants.frameTolerance)
    }

    func testTheOpenPanelArrivesWithMacOS27_3() {
        let cases: [(OperatingSystemVersion, Bool)] = [
            (OperatingSystemVersion(majorVersion: 26, minorVersion: 9, patchVersion: 9), false),
            (macOS27_2_1, false),
            (OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 9), false),
            (macOS27_3, true),
            (OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 1), true),
            (macOS28, true),
        ]
        for (version, expected) in cases {
            XCTAssertEqual(GuideConstants.usesOpenPanel(version), expected, "\(version)")
        }
    }

    // MARK: Which rows get the section

    func testOnlyDragPermissionsGetTheSectionAndOnlyWhileNotOn() {
        let drag: Set<MacPermission> = [.fullDiskAccess, .screenRecording, .accessibility]
        for permission in MacPermission.allCases {
            for status in [PermissionStatus.notDetermined, .denied, .unknown] {
                XCTAssertEqual(
                    DragSection.shows(permission: permission, status: status), drag.contains(permission),
                    "\(permission) \(status)")
            }
            XCTAssertFalse(DragSection.shows(permission: permission, status: .granted), "\(permission) granted")
            XCTAssertFalse(DragSection.shows(permission: permission, status: nil), "\(permission) still checking")
        }
    }

    func testTheSectionIsForTheRowWhosePaneOpenedLast() {
        let screen = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: relay))
        let disk = PermissionRequirement(.fullDiskAccess, reason: "r")
        let camera = PermissionRequirement(.camera, reason: "r")
        let unplaced = PermissionRequirement(.accessibility, reason: "r", origin: .helper(appURL: nil))
        let rows = [screen, disk, camera, unplaced]
        let off = RequirementStatus(overall: .notDetermined)
        let statuses = [screen.id: off, disk.id: RequirementStatus(overall: .denied), camera.id: off, unplaced.id: off]
        func state(_ lastOpened: String?, _ statuses: [String: RequirementStatus] = statuses) -> DragSectionState? {
            DragSection.state(requirements: rows, statuses: statuses, lastOpened: lastOpened, localAppURL: thisApp)
        }

        XCTAssertNil(state(nil), "no pane opened yet")
        XCTAssertEqual(
            state(screen.id),
            DragSectionState(rowID: screen.id, permission: .screenRecording, status: .notDetermined, appURL: relay),
            "a helper's row drags the helper")
        XCTAssertEqual(
            state(disk.id),
            DragSectionState(rowID: disk.id, permission: .fullDiskAccess, status: .denied, appURL: thisApp),
            "this app's own row drags this app")
        XCTAssertNil(state(camera.id), "not a drag permission")
        XCTAssertNil(state(unplaced.id), "a helper with no known location has nothing to drag")
        XCTAssertNil(state("gone"), "no such row")
        var granted = statuses
        granted[screen.id] = RequirementStatus(overall: .granted)
        XCTAssertNil(state(screen.id, granted), "on: nothing to do")
        granted[screen.id] = nil
        XCTAssertNil(state(screen.id, granted), "not checked yet")
    }

    // MARK: Instructions

    private let relayName = "Vitruvian Desktop Relay"
    private let relayAlreadyListed = "If Vitruvian Desktop Relay is already there, switch it on."

    /// Before 27.3 the icon goes into the list, or "+" adds the app; either
    /// way it may be there already. The same for every status that isn't on.
    func testBefore27_3TheIconGoesIntoTheListOrPlusAddsIt() {
        let line =
            "Drag the icon into the list in System Settings, or click + below the list and choose "
            + "Vitruvian Desktop Relay. If it's already there, switch it on."
        for permission in GuideConstants.dragPermissions {
            for status in [PermissionStatus.notDetermined, .denied, .unknown] {
                for panel in [false, true] {
                    let instructions = Instructions.for(
                        permission: permission, status: status, osVersion: macOS27_2_1, openPanelVisible: panel,
                        appName: relayName)
                    XCTAssertEqual(instructions, .text(line), "\(permission) \(status)")
                    XCTAssertEqual(instructions.caption, line)
                    XCTAssertEqual(instructions.destination, "the list in System Settings")
                }
            }
        }
    }

    func testFrom27_3ThreeStepsThatFollowTheOpenPanel() {
        for version in [macOS27_3, macOS28] {
            let before = Instructions.for(
                permission: .screenRecording, status: .notDetermined, osVersion: version, openPanelVisible: false,
                appName: relayName)
            XCTAssertEqual(
                before,
                .steps(
                    [
                        Step(number: 1, text: "Click + below the list in System Settings.", state: .current),
                        Step(number: 2, text: "Drag the icon into the window that opens.", state: .upcoming),
                        Step(number: 3, text: "Click Add.", state: .upcoming),
                    ], alreadyListed: relayAlreadyListed))
            XCTAssertEqual(
                before.caption, "Click + below the list, then drag the icon into the window that opens.")

            let panelUp = Instructions.for(
                permission: .screenRecording, status: .notDetermined, osVersion: version, openPanelVisible: true,
                appName: relayName)
            XCTAssertEqual(
                panelUp,
                .steps(
                    [
                        Step(number: 1, text: "Click + below the list in System Settings.", state: .done),
                        Step(number: 2, text: "Drag the icon into the window that opens.", state: .current),
                        Step(number: 3, text: "Click Add.", state: .upcoming),
                    ], alreadyListed: relayAlreadyListed), "+ is done once its panel is up")
            XCTAssertEqual(panelUp.caption, "Drag the icon into the window that's open, then click Add.")
        }
    }

    func testAfterADropIntoTheOpenPanelAddIsTheStepAtHand() {
        let dropped = Instructions.for(
            permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: true,
            droppedIntoOpenPanel: true, appName: relayName)
        XCTAssertEqual(
            dropped,
            .steps(
                [
                    Step(number: 1, text: "Click + below the list in System Settings.", state: .done),
                    Step(number: 2, text: "Drag the icon into the window that opens.", state: .done),
                    Step(number: 3, text: "Click Add.", state: .current),
                ], alreadyListed: relayAlreadyListed))
        XCTAssertEqual(dropped.caption, "Click Add in the window that's open.")
        // A drop counts only while its Open panel is up, and not before 27.3.
        XCTAssertEqual(
            Instructions.for(
                permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: false,
                droppedIntoOpenPanel: true, appName: relayName),
            .for(
                permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: false,
                appName: relayName))
        XCTAssertEqual(
            Instructions.for(
                permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_2_1, openPanelVisible: true,
                droppedIntoOpenPanel: true, appName: relayName),
            .text(Instructions.dragOrPlus(appName: relayName)))
    }

    func testADropIsTakenWhenTheDestinationDidAnything() {
        XCTAssertFalse(AppIconDragSource.wasTaken([]), "cancelled or refused")
        XCTAssertTrue(AppIconDragSource.wasTaken(.copy))
        XCTAssertTrue(AppIconDragSource.wasTaken(.link))
        XCTAssertTrue(AppIconDragSource.wasTaken(.generic))
    }

    // MARK: The row's own hint

    /// The hint under a row's icon says what this macOS does: the list or "+"
    /// before 27.3, "+" and the window it opens from 27.3. Both say to switch
    /// the app on if it is there already, naming the app the icon is.
    func testRowHintFollowsTheMacOSVersion() {
        for version in [
            macOS27_2_1, OperatingSystemVersion(majorVersion: 26, minorVersion: 4, patchVersion: 0),
        ] {
            XCTAssertEqual(
                PermissionRow.dragHint(for: version, appURL: relay),
                "Drag the icon into the list in System Settings, or click + below the list and choose "
                    + "Vitruvian Desktop Relay. If it's already there, switch it on.", "\(version)")
        }
        for version in [macOS27_3, macOS28] {
            XCTAssertEqual(
                PermissionRow.dragHint(for: version, appURL: relay),
                "Click + below the list in System Settings, then drag the icon above into the window that opens. "
                    + "If Vitruvian Desktop Relay is already there, switch it on.",
                "\(version)")
        }
        // The name comes from the app the icon is, not a fixed one.
        let agent = URL(fileURLWithPath: "/Applications/Example Agent.app")
        XCTAssertEqual(
            PermissionRow.dragHint(for: macOS27_2_1, appURL: agent),
            "Drag the icon into the list in System Settings, or click + below the list and choose Example Agent. "
                + "If it's already there, switch it on.")
        let stepsHint = PermissionRow.dragHint(for: macOS27_3, appURL: agent)
        XCTAssertTrue(stepsHint.hasSuffix("If Example Agent is already there, switch it on."), stepsHint)
    }

    /// `denied` is no proof the app is in the list: macOS says "not allowed"
    /// for Full Disk Access whether or not it is listed, and keeps a denied
    /// Accessibility record for an app the list doesn't show. So a denied row
    /// reads exactly like one never asked: the icon to drag, and the "if it's
    /// already there" line. Seen live on macOS 27.2.1.
    func testDeniedStillOffersTheIconAndSaysToSwitchItOnIfListed() {
        for version in [macOS27_2_1, macOS27_3, macOS28] {
            for permission in GuideConstants.dragPermissions {
                for panel in [false, true] {
                    let denied = Instructions.for(
                        permission: permission, status: .denied, osVersion: version, openPanelVisible: panel,
                        appName: relayName)
                    XCTAssertEqual(
                        denied,
                        .for(
                            permission: permission, status: .notDetermined, osVersion: version,
                            openPanelVisible: panel, appName: relayName), "\(version) \(permission)")
                    switch denied {
                    case .text(let text): XCTAssertTrue(text.hasSuffix("If it's already there, switch it on."))
                    case .steps(_, let alreadyListed): XCTAssertEqual(alreadyListed, relayAlreadyListed)
                    }
                }
            }
        }
        XCTAssertEqual(
            DragSection.title(app: relay, permission: .fullDiskAccess),
            "Add Vitruvian Desktop Relay to Full Disk Access")
        XCTAssertEqual(Instructions.appName(relay), relayName)
        XCTAssertEqual(Instructions.alreadyListed(appName: "Example"), "If Example is already there, switch it on.")
    }

    func testDragSectionReadsItsOwnInstructions() {
        let section = DragSection(
            permission: .accessibility, status: .unknown, appURL: relay, openPanelVisible: true,
            osVersion: macOS27_3)
        XCTAssertEqual(
            section.instructions,
            .for(
                permission: .accessibility, status: .unknown, osVersion: macOS27_3, openPanelVisible: true,
                appName: relayName))
        // The name in the words is the app being dragged.
        let other = DragSection(
            permission: .accessibility, status: .denied,
            appURL: URL(fileURLWithPath: "/Applications/Example Agent.app"), openPanelVisible: false,
            osVersion: macOS27_2_1)
        XCTAssertEqual(other.instructions, .text(Instructions.dragOrPlus(appName: "Example Agent")))
    }

    func testStepsReadAsOneLineEach() {
        XCTAssertEqual(
            PickerSteps.accessibilityLabel(Step(number: 1, text: "Click Add.", state: .done)),
            "Step 1, done: Click Add.")
        XCTAssertEqual(
            PickerSteps.accessibilityLabel(Step(number: 2, text: "Click Add.", state: .current)),
            "Step 2, now: Click Add.")
        XCTAssertEqual(
            PickerSteps.accessibilityLabel(Step(number: 3, text: "Click Add.", state: .upcoming)),
            "Step 3: Click Add.")
    }

    // MARK: The icon

    func testADragStartsAfterFourPoints() {
        let start = CGPoint(x: 10, y: 10)
        XCTAssertFalse(DragThreshold.isReached(from: start, to: start))
        XCTAssertFalse(DragThreshold.isReached(from: start, to: CGPoint(x: 13.99, y: 10)))
        XCTAssertTrue(DragThreshold.isReached(from: start, to: CGPoint(x: 14, y: 10)), "exactly 4 points")
        XCTAssertTrue(DragThreshold.isReached(from: start, to: CGPoint(x: 10, y: 6)), "any direction")
        // Diagonal: the distance, not each axis, counts.
        XCTAssertFalse(DragThreshold.isReached(from: start, to: CGPoint(x: 12.8, y: 12.8)), "3.96 points")
        XCTAssertTrue(DragThreshold.isReached(from: start, to: CGPoint(x: 12.9, y: 12.9)), "4.1 points")
    }

    func testTheDragCarriesTheAppsFileURL() throws {
        let icon = AppIconDragSource(appURL: relay)
        icon.frame = NSRect(x: 0, y: 0, width: 48, height: 48)
        let item = icon.draggingItem()
        let url = try XCTUnwrap(item.item as? URL)
        XCTAssertEqual(url, relay)
        XCTAssertTrue(url.isFileURL)
        XCTAssertEqual(item.draggingFrame, NSRect(x: 0, y: 0, width: 48, height: 48), "the icon as drawn")
    }

    func testTheIconIsOnlyADragSource() {
        let icon = AppIconDragSource(appURL: relay)
        XCTAssertFalse(icon.isEditable)
        XCTAssertTrue(icon.registeredDraggedTypes.isEmpty, "nothing drops onto it")
        XCTAssertTrue(icon.acceptsFirstMouse(for: nil), "the panel never activates the app: the first click drags")
        XCTAssertFalse(icon.mouseDownCanMoveWindow, "dragging the icon doesn't move the panel")
        XCTAssertNotNil(icon.image)
    }

    func testTheIconSaysWhatItIsAndWhereItGoes() {
        XCTAssertEqual(
            DraggableAppIcon.accessibilityLabel(appURL: relay, destination: "the list in System Settings"),
            "Vitruvian Desktop Relay app icon. Drag it into the list in System Settings.")
        XCTAssertEqual(
            DraggableAppIcon.help(destination: "the list in System Settings"),
            "Drag into the list in System Settings")
    }

    // MARK: The section in the panel

    /// A sidecar over fakes that the test drives by hand.
    private func sidecarEnvironment(openPanel: Bool = false) -> SidecarEnvironment {
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [100] }
        environment.ownPID = 1
        environment.screens = {
            [
                ScreenGeometry(
                    frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
                    visibleFrame: CGRect(x: 0, y: 0, width: 1920, height: 1055))
            ]
        }
        environment.isMouseDown = { false }
        environment.now = { 0 }
        environment.openPanelLayer = 8
        environment.openPanelSupported = openPanel
        environment.schedulesPolls = false
        return environment
    }

    private func dropEnvironment(_ version: OperatingSystemVersion) -> DropGuideEnvironment {
        var environment = DropGuideEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [100] }
        environment.screens = {
            [
                ScreenGeometry(
                    frame: CGRect(x: 0, y: 0, width: 1920, height: 1080),
                    visibleFrame: CGRect(x: 0, y: 0, width: 1920, height: 1055))
            ]
        }
        environment.openPanelLayer = 8
        environment.osVersion = version
        environment.schedulesPolls = false
        return environment
    }

    func testOpeningADragPaneShowsTheSectionUntilTheRowIsOn() async throws {
        let row = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: relay))
        let camera = PermissionRequirement(.camera, reason: "r")
        let helper = ChangingSource([row.id: RequirementStatus(overall: .notDetermined)])
        let local = FakeSource([camera.id: RequirementStatus(overall: .notDetermined)])
        let center = PermissionCenter(
            requirements: [row, camera], local: local, helper: helper, asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        let spotlight = FakeSpotlight()
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: sidecarEnvironment(), dropGuide: dropEnvironment(macOS27_2_1),
            spotlight: spotlight, onClose: nil)
        XCTAssertNil(controller.guide.section, "no pane opened yet")
        XCTAssertNil(center.lastOpenedPane)

        center.openSettings(row.id)
        XCTAssertEqual(center.lastOpenedPane, row.id)
        XCTAssertEqual(controller.guide.section?.rowID, row.id)
        XCTAssertEqual(controller.guide.section?.appURL, relay)

        // Allow… on Camera shows a macOS dialog, not a pane: the section stays.
        await center.request(camera.id)
        XCTAssertEqual(controller.guide.section?.rowID, row.id)

        helper.set(row.id, RequirementStatus(overall: .granted))
        await center.refresh()
        XCTAssertNil(controller.guide.section, "the row is on")
        controller.window?.close()
    }

    private let settingsWindow = WindowInfo(
        number: 7, pid: 100, bounds: CGRect(x: 300, y: 100, width: 800, height: 600))
    private let openPanelWindow = WindowInfo(
        number: 9, pid: 100, bounds: CGRect(x: 500, y: 200, width: 600, height: 400), layer: 8)

    /// A panel over fakes with a not-yet-allowed helper Screen Recording row, its pane opened.
    private func openedPanel(
        _ version: OperatingSystemVersion, spotlight: FakeSpotlight? = nil
    ) async -> (PermissionsWindowController, PermissionCenter, ChangingSource) {
        let row = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: relay))
        let helper = ChangingSource([row.id: RequirementStatus(overall: .notDetermined)])
        let center = PermissionCenter(
            requirements: [row], local: FakeSource(), helper: helper, asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: sidecarEnvironment(openPanel: true),
            dropGuide: dropEnvironment(version), spotlight: spotlight ?? FakeSpotlight(), onClose: nil)
        center.openSettings(row.id)
        return (controller, center, helper)
    }

    /// System Settings going away (its window closes or its process ends)
    /// drops the drag section: nothing is left to drag into. Parked (covered,
    /// minimised, another Space) keeps it, and opening a pane brings it back.
    func testTheSectionGoesWhenSettingsIsGoneButStaysWhileItIsOnlyParked() async throws {
        let (controller, center, _) = await openedPanel(macOS27_2_1)
        let guide = controller.guide
        let rowID = try XCTUnwrap(center.lastOpenedPane)
        // The window settles over a few polls (one more after parking).
        func dock() {
            for _ in 0..<3 { controller.sidecar.apply(snapshot: [settingsWindow]) }
        }
        dock()
        XCTAssertEqual(controller.sidecar.target, .settings)
        XCTAssertNotNil(guide.section)

        // Minimised or on another Space: the panel parks and the section stays.
        var minimised = settingsWindow
        minimised.isOnScreen = false
        controller.sidecar.apply(snapshot: [minimised])
        XCTAssertTrue(controller.sidecar.isFollowing, "waiting for it to come back")
        XCTAssertEqual(center.lastOpenedPane, rowID)
        XCTAssertNotNil(guide.section, "parked: it expects a return")

        // The window is back, then closes: gone, so the section goes.
        dock()
        XCTAssertNotNil(guide.section)
        controller.sidecar.apply(snapshot: [])
        XCTAssertFalse(controller.sidecar.isFollowing)
        XCTAssertNil(center.lastOpenedPane)
        XCTAssertNil(guide.section, "no System Settings window to drag into")

        // A row opening a pane brings it back.
        center.openSettings(rowID)
        XCTAssertEqual(guide.section?.rowID, rowID)
        controller.window?.close()
    }

    /// The host replaced its center while the panel is open: the drag
    /// section, docking and System Settings going away all follow the new
    /// center from then on, and the old center's rows no longer reach the
    /// panel. Its pane was this panel's, so it is forgotten.
    func testAPanelMovedToAnotherCenterFollowsItsRows() async throws {
        let rowA = PermissionRequirement(.fullDiskAccess, reason: "r", origin: .helper(appURL: relay))
        let a = PermissionCenter(
            requirements: [rowA], local: FakeSource(),
            helper: ChangingSource([rowA.id: RequirementStatus(overall: .denied)]), asker: FakeAsker(), pollInterval: 60)
        await a.refresh()
        let rowB = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: relay))
        let b = PermissionCenter(
            requirements: [rowB], local: FakeSource(),
            helper: ChangingSource([rowB.id: RequirementStatus(overall: .notDetermined)]), asker: FakeAsker(),
            pollInterval: 60)
        await b.refresh()
        let controller = PermissionsWindowController(
            appName: "Example", center: a, sidecar: sidecarEnvironment(), dropGuide: dropEnvironment(macOS27_2_1),
            spotlight: FakeSpotlight(), onClose: nil)
        let guide = controller.guide
        a.openSettings(rowA.id)
        XCTAssertEqual(guide.section?.rowID, rowA.id)
        XCTAssertTrue(controller.sidecar.isFollowing)
        // Stopped, so the next pane to open shows whether it docks the panel.
        controller.sidecar.stop()

        controller.replaceCenter(with: b, appName: "Example")
        XCTAssertNil(guide.section, "B hasn't opened a pane")
        XCTAssertNil(a.lastOpenedPane, "A's pane was this panel's")
        XCTAssertNil(a.askPresenter)
        XCTAssertTrue(b.askPresenter === controller.promptGuide)

        a.openSettings(rowA.id)
        XCTAssertNil(guide.section, "A's rows no longer reach the panel")
        XCTAssertFalse(controller.sidecar.isFollowing, "nor does A opening a pane")

        b.openSettings(rowB.id)
        XCTAssertEqual(guide.section?.rowID, rowB.id, "B's rows pick the section")
        XCTAssertTrue(controller.sidecar.isFollowing, "B opening a pane docks the panel")

        // System Settings closes: B's drag steps go, A's pane isn't touched.
        for _ in 0..<3 { controller.sidecar.apply(snapshot: [settingsWindow]) }
        controller.sidecar.apply(snapshot: [])
        XCTAssertFalse(controller.sidecar.isFollowing)
        XCTAssertNil(b.lastOpenedPane)
        XCTAssertNil(guide.section)
        XCTAssertEqual(a.lastOpenedPane, rowA.id)

        // The same center again changes nothing.
        b.openSettings(rowB.id)
        controller.replaceCenter(with: b, appName: "Example")
        XCTAssertEqual(b.lastOpenedPane, rowB.id)
        XCTAssertEqual(guide.section?.rowID, rowB.id)

        // Closing tears down B's side and leaves A alone.
        controller.window?.close()
        XCTAssertNil(b.lastOpenedPane)
        XCTAssertNil(b.askPresenter)
        XCTAssertEqual(a.lastOpenedPane, rowA.id, "closing leaves A alone")
    }

    /// Moving to a center whose row has a pane open goes straight from the
    /// old center's drag steps to the new one's, without hiding the section
    /// in between: the guide follows the new center before the old center's
    /// pane is forgotten.
    func testMovingToAnotherCenterGoesStraightToItsSection() async throws {
        let rowA = PermissionRequirement(.fullDiskAccess, reason: "r", origin: .helper(appURL: relay))
        let a = PermissionCenter(
            requirements: [rowA], local: FakeSource(),
            helper: ChangingSource([rowA.id: RequirementStatus(overall: .denied)]), asker: FakeAsker(), pollInterval: 60)
        await a.refresh()
        let rowB = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: relay))
        let b = PermissionCenter(
            requirements: [rowB], local: FakeSource(),
            helper: ChangingSource([rowB.id: RequirementStatus(overall: .notDetermined)]), asker: FakeAsker(),
            pollInterval: 60)
        await b.refresh()
        let controller = PermissionsWindowController(
            appName: "Example", center: a, sidecar: sidecarEnvironment(), dropGuide: dropEnvironment(macOS27_2_1),
            spotlight: FakeSpotlight(), onClose: nil)
        a.openSettings(rowA.id)
        // B's pane opened before the panel moved to it (another window of the app opened it).
        b.openSettings(rowB.id)
        var shown: [String?] = []
        let recording = controller.guide.$section.sink { shown.append($0?.rowID) }
        defer { recording.cancel() }

        controller.replaceCenter(with: b, appName: "Example")
        XCTAssertEqual(shown, [rowA.id, rowB.id], "A's steps, then B's, with no blank in between")
        XCTAssertNil(a.lastOpenedPane, "A's pane is still forgotten")
        controller.window?.close()
    }

    /// Minimised and then quit: the parked panel finds it gone.
    func testTheSectionGoesWhenSettingsQuitsWhileParked() async throws {
        let (controller, center, _) = await openedPanel(macOS27_2_1)
        controller.sidecar.apply(snapshot: [settingsWindow])
        controller.sidecar.apply(snapshot: [settingsWindow])
        var minimised = settingsWindow
        minimised.isOnScreen = false
        controller.sidecar.apply(snapshot: [minimised])
        XCTAssertNotNil(controller.guide.section)
        controller.sidecar.apply(snapshot: [])
        XCTAssertNil(center.lastOpenedPane)
        XCTAssertNil(controller.guide.section)
        controller.window?.close()
    }

    /// The steps follow the Open panel on screen, not the docking: after the
    /// person moved the panel (the sidecar left), "+" still ticks off.
    func testTheStepsFollowTheOpenPanelEvenAfterThePanelWasMoved() async throws {
        let (controller, _, _) = await openedPanel(macOS27_3)
        let guide = controller.guide
        XCTAssertNotNil(guide.section)
        XCTAssertTrue(guide.dropGuide.isWatching, "the 27.3 steps look for the Open panel")
        XCTAssertTrue(controller.sidecar.isFollowing)
        // The person moved the panel: the sidecar leaves it where they put it.
        controller.sidecar.stop()
        XCTAssertFalse(controller.sidecar.isFollowing)
        XCTAssertNil(controller.sidecar.target)

        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertFalse(guide.openPanelVisible)
        guide.dropGuide.apply(snapshot: [openPanelWindow, settingsWindow])
        XCTAssertTrue(guide.openPanelVisible, "the Open panel is up")
        let section = try XCTUnwrap(guide.section)
        let steps = DragSection(
            permission: section.permission, status: section.status, appURL: section.appURL,
            openPanelVisible: guide.openPanelVisible, osVersion: guide.osVersion
        ).instructions
        XCTAssertEqual(
            steps,
            .for(
                permission: .screenRecording, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: true,
                appName: relayName))
        guard case .steps(let list, _) = steps else { return XCTFail("steps from 27.3") }
        XCTAssertEqual(list.map(\.state), [.done, .current, .upcoming], "the steps advanced")

        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertFalse(guide.openPanelVisible, "the Open panel closed")
        controller.window?.close()
        XCTAssertFalse(guide.dropGuide.isWatching, "closing the panel stops looking")
    }

    /// Before 27.3 there are no steps and no Open panel: nothing to look for.
    func testNoOpenPanelLookupBefore27_3() async {
        let (controller, _, _) = await openedPanel(macOS27_2_1)
        XCTAssertNotNil(controller.guide.section)
        XCTAssertFalse(controller.guide.dropGuide.isWatching)
        XCTAssertNil(controller.guide.dropGuide.pollInterval)
        controller.window?.close()
    }

    /// A drop into the Open panel makes Add the step at hand. A cancelled drag
    /// doesn't, and a new Open panel starts over.
    func testADropIntoTheOpenPanelMakesAddTheNextStep() async throws {
        let spotlight = FakeSpotlight()
        let (controller, _, _) = await openedPanel(macOS27_3, spotlight: spotlight)
        let guide = controller.guide
        guide.dropGuide.apply(snapshot: [openPanelWindow, settingsWindow])
        XCTAssertTrue(guide.openPanelVisible)

        guide.dragBegan()
        XCTAssertEqual(
            spotlight.log, [.show(CGRect(x: 500, y: 480, width: 600, height: 400), cornerRadius: 14, screens: 1)],
            "a target already found is lit at once")
        guide.dragEnded(dropped: false)
        XCTAssertFalse(guide.droppedIntoOpenPanel, "cancelled: still step 2")

        guide.dragBegan()
        guide.dragEnded(dropped: true)
        XCTAssertTrue(guide.droppedIntoOpenPanel)
        let section = try XCTUnwrap(guide.section)
        let instructions = DragSection(
            permission: section.permission, status: section.status, appURL: section.appURL,
            openPanelVisible: guide.openPanelVisible, droppedIntoOpenPanel: guide.droppedIntoOpenPanel,
            osVersion: guide.osVersion
        ).instructions
        guard case .steps(let steps, _) = instructions else { return XCTFail("steps from 27.3") }
        XCTAssertEqual(steps.map(\.state), [.done, .done, .current], "Add is next")
        XCTAssertEqual(instructions.caption, "Click Add in the window that's open.")

        // Add closes the Open panel; the next "+" starts over.
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertFalse(guide.droppedIntoOpenPanel)
        guide.dropGuide.apply(snapshot: [openPanelWindow, settingsWindow])
        XCTAssertFalse(guide.droppedIntoOpenPanel)
        controller.window?.close()
    }

    /// Before 27.3 a drop goes into the list, so there is no Add to point at.
    func testADropIntoTheListIsNotAnOpenPanelDrop() async {
        let (controller, _, _) = await openedPanel(macOS27_2_1)
        let guide = controller.guide
        guide.dragBegan()
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertNotNil(guide.dropGuide.hole)
        guide.dragEnded(dropped: true)
        XCTAssertFalse(guide.droppedIntoOpenPanel)
        controller.window?.close()
    }

    /// The row reads `denied` mid-drag: that doesn't mean the app is in the
    /// list, so the drag and its spotlight carry on.
    func testADragCarriesOnWhenTheRowReadsDenied() async throws {
        let spotlight = FakeSpotlight()
        let (controller, center, helper) = await openedPanel(macOS27_2_1, spotlight: spotlight)
        let row = center.requirements[0]
        let guide = controller.guide
        let panel = try XCTUnwrap(controller.window)
        guide.dragBegan()
        guide.dropGuide.apply(snapshot: [settingsWindow])
        XCTAssertTrue(guide.dropGuide.isDragging)
        XCTAssertEqual(panel.level.rawValue, NSWindow.Level.floating.rawValue + 2)

        helper.set(row.id, RequirementStatus(overall: .denied))
        await center.refresh()
        XCTAssertEqual(guide.section?.rowID, row.id, "the same row")
        XCTAssertEqual(guide.section?.status, .denied)
        XCTAssertTrue(guide.dropGuide.isDragging, "still something to drag in")
        XCTAssertNotEqual(spotlight.log.last, .hide)
        XCTAssertEqual(panel.level.rawValue, NSWindow.Level.floating.rawValue + 2)
        guide.dragEnded()
        controller.window?.close()
    }

    /// A row that reads `denied` from the start gets everything a row never
    /// asked gets: the section with the icon, the ghost, and (from 27.3) the
    /// lookup for the Open panel. This is the live check's Full Disk Access row.
    func testADeniedRowGetsTheIconTheGhostAndTheDropGuide() async throws {
        for version in [macOS27_2_1, macOS27_3] {
            let row = PermissionRequirement(.fullDiskAccess, reason: "r", origin: .helper(appURL: relay))
            let helper = ChangingSource([row.id: RequirementStatus(overall: .denied)])
            let center = PermissionCenter(
                requirements: [row], local: FakeSource(), helper: helper, asker: FakeAsker(), pollInterval: 60)
            await center.refresh()
            let controller = PermissionsWindowController(
                appName: "Example", center: center, sidecar: sidecarEnvironment(openPanel: true),
                dropGuide: dropEnvironment(version), spotlight: FakeSpotlight(), onClose: nil)
            center.openSettings(row.id)
            let guide = controller.guide
            XCTAssertEqual(
                guide.section,
                DragSectionState(rowID: row.id, permission: .fullDiskAccess, status: .denied, appURL: relay))
            XCTAssertEqual(guide.ghost.section?.rowID, row.id, "the ghost runs for it")
            XCTAssertEqual(guide.dropGuide.isWatching, GuideConstants.usesOpenPanel(version), "\(version)")
            guide.dragBegan()
            guide.dropGuide.apply(snapshot: [settingsWindow])
            XCTAssertTrue(guide.dropGuide.isDragging, "the icon drags")
            guide.dragEnded()
            controller.window?.close()
        }
    }

    /// The pane a row opened goes with the panel: a panel opened later shows
    /// no stale drag steps and starts no lookups for them.
    func testClosingThePanelForgetsThePaneARowOpened() async throws {
        let row = PermissionRequirement(.fullDiskAccess, reason: "r")
        let center = PermissionCenter(
            requirements: [row], local: FakeSource([row.id: RequirementStatus(overall: .denied)]),
            asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        let first = PermissionsWindowController(
            appName: "Example", center: center, sidecar: sidecarEnvironment(), dropGuide: dropEnvironment(macOS27_3),
            spotlight: FakeSpotlight(), onClose: nil)
        center.openSettings(row.id)
        XCTAssertEqual(center.lastOpenedPane, row.id)
        XCTAssertNotNil(first.guide.section)
        first.window?.close()
        XCTAssertNil(center.lastOpenedPane)

        let second = PermissionsWindowController(
            appName: "Example", center: center, sidecar: sidecarEnvironment(), dropGuide: dropEnvironment(macOS27_3),
            spotlight: FakeSpotlight(), onClose: nil)
        XCTAssertNil(second.guide.section, "no drag steps until a row opens a pane again")
        XCTAssertFalse(second.guide.dropGuide.isWatching, "nothing looked for")
        XCTAssertNil(second.guide.ghost.section)
        second.window?.close()
    }

    /// The real panel goes two levels up while the icon is dragged, and back after.
    func testThePanelIsLiftedTwoLevelsDuringADragAndPutBackAfter() throws {
        let row = PermissionRequirement(.fullDiskAccess, reason: "r")
        let center = PermissionCenter(requirements: [row], local: FakeSource(), asker: FakeAsker(), pollInterval: 60)
        let spotlight = FakeSpotlight()
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: sidecarEnvironment(), dropGuide: dropEnvironment(macOS27_2_1),
            spotlight: spotlight, onClose: nil)
        let panel = try XCTUnwrap(controller.window)
        XCTAssertEqual(panel.level, .floating)
        controller.guide.dragBegan()
        XCTAssertEqual(panel.level.rawValue, NSWindow.Level.floating.rawValue + 2)
        XCTAssertGreaterThan(panel.level.rawValue, GuideConstants.spotlightLevel.rawValue, "above the spotlight")
        controller.guide.dragEnded()
        XCTAssertEqual(panel.level, .floating)

        // Closing the panel mid-drag ends the drag too.
        controller.guide.dragBegan()
        controller.guide.dropGuide.apply(snapshot: [
            WindowInfo(number: 7, pid: 100, bounds: CGRect(x: 300, y: 100, width: 800, height: 600))
        ])
        XCTAssertEqual(spotlight.log.count, 1)
        panel.close()
        XCTAssertFalse(controller.guide.dropGuide.isDragging)
        XCTAssertEqual(spotlight.log.last, .hide)
        XCTAssertEqual(panel.level, .floating)
    }
}

/// A spotlight that records what it was asked to do.
@MainActor
final class FakeSpotlight: SpotlightPresenting {
    enum Call: Equatable {
        case show(CGRect, cornerRadius: CGFloat, screens: Int)
        case hide
    }

    var log: [Call] = []

    func show(hole: CGRect, cornerRadius: CGFloat, on screens: [ScreenGeometry]) {
        log.append(.show(hole, cornerRadius: cornerRadius, screens: screens.count))
    }

    func hide() {
        log.append(.hide)
    }
}

/// A status source whose answers a test changes as it goes.
final class ChangingSource: PermissionStatusSource, @unchecked Sendable {
    private let lock = NSLock()
    private var statuses: [String: RequirementStatus]

    init(_ statuses: [String: RequirementStatus]) {
        self.statuses = statuses
    }

    func set(_ id: String, _ status: RequirementStatus) {
        lock.withLock { statuses[id] = status }
    }

    func status(for requirement: PermissionRequirement) async -> RequirementStatus {
        lock.withLock { statuses[requirement.id] } ?? RequirementStatus(overall: .unknown)
    }

    func responsiblePath() async -> String? { nil }
}
