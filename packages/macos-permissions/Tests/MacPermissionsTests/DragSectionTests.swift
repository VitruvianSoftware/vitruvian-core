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

    func testBefore27_3TheIconGoesIntoTheList() {
        for permission in GuideConstants.dragPermissions {
            for status in [PermissionStatus.notDetermined, .unknown] {
                for panel in [false, true] {
                    let instructions = Instructions.for(
                        permission: permission, status: status, osVersion: macOS27_2_1, openPanelVisible: panel)
                    XCTAssertEqual(instructions, .text("Drag the icon into the list in System Settings."))
                    XCTAssertEqual(instructions.caption, "Drag the icon into the list in System Settings.")
                    XCTAssertEqual(instructions.destination, "the list in System Settings")
                    XCTAssertTrue(instructions.wantsDrag)
                }
            }
        }
    }

    func testFrom27_3ThreeStepsThatFollowTheOpenPanel() {
        for version in [macOS27_3, macOS28] {
            let before = Instructions.for(
                permission: .screenRecording, status: .notDetermined, osVersion: version, openPanelVisible: false)
            XCTAssertEqual(
                before,
                .steps([
                    Step(number: 1, text: "Click + below the list in System Settings.", state: .current),
                    Step(number: 2, text: "Drag the icon into the window that opens.", state: .upcoming),
                    Step(number: 3, text: "Click Add.", state: .upcoming),
                ]))
            XCTAssertEqual(
                before.caption, "Click + below the list, then drag the icon into the window that opens.")

            let panelUp = Instructions.for(
                permission: .screenRecording, status: .notDetermined, osVersion: version, openPanelVisible: true)
            XCTAssertEqual(
                panelUp,
                .steps([
                    Step(number: 1, text: "Click + below the list in System Settings.", state: .done),
                    Step(number: 2, text: "Drag the icon into the window that opens.", state: .current),
                    Step(number: 3, text: "Click Add.", state: .upcoming),
                ]), "+ is done once its panel is up")
            XCTAssertEqual(panelUp.caption, "Drag the icon into the window that's open, then click Add.")
            XCTAssertTrue(panelUp.wantsDrag)
        }
    }

    func testAfterADropIntoTheOpenPanelAddIsTheStepAtHand() {
        let dropped = Instructions.for(
            permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: true,
            droppedIntoOpenPanel: true)
        XCTAssertEqual(
            dropped,
            .steps([
                Step(number: 1, text: "Click + below the list in System Settings.", state: .done),
                Step(number: 2, text: "Drag the icon into the window that opens.", state: .done),
                Step(number: 3, text: "Click Add.", state: .current),
            ]))
        XCTAssertEqual(dropped.caption, "Click Add in the window that's open.")
        // A drop counts only while its Open panel is up, and not before 27.3.
        XCTAssertEqual(
            Instructions.for(
                permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: false,
                droppedIntoOpenPanel: true),
            .for(permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: false))
        XCTAssertEqual(
            Instructions.for(
                permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_2_1, openPanelVisible: true,
                droppedIntoOpenPanel: true),
            .text(Instructions.dragIntoList))
    }

    func testADropIsTakenWhenTheDestinationDidAnything() {
        XCTAssertFalse(AppIconDragSource.wasTaken([]), "cancelled or refused")
        XCTAssertTrue(AppIconDragSource.wasTaken(.copy))
        XCTAssertTrue(AppIconDragSource.wasTaken(.link))
        XCTAssertTrue(AppIconDragSource.wasTaken(.generic))
    }

    // MARK: The row's own hint

    /// The hint under a row's icon says what this macOS does: the list before
    /// 27.3, "+" and the window it opens from 27.3.
    func testRowHintFollowsTheMacOSVersion() {
        for version in [
            macOS27_2_1, OperatingSystemVersion(majorVersion: 26, minorVersion: 4, patchVersion: 0),
        ] {
            XCTAssertEqual(
                PermissionRow.dragHint(for: version), "Drag the icon into the list in System Settings.", "\(version)")
        }
        for version in [macOS27_3, macOS28] {
            XCTAssertEqual(
                PermissionRow.dragHint(for: version),
                "Click + below the list in System Settings, then drag the icon above into the window that opens.",
                "\(version)")
            XCTAssertEqual(PermissionRow.dragHint(for: version), PermissionRow.dragHint)
        }
    }

    func testDeniedMeansSwitchItOnInTheList() {
        for version in [macOS27_2_1, macOS27_3] {
            for permission in GuideConstants.dragPermissions {
                for panel in [false, true] {
                    let instructions = Instructions.for(
                        permission: permission, status: .denied, osVersion: version, openPanelVisible: panel)
                    XCTAssertEqual(
                        instructions,
                        .text(
                            "The app is in the list already, switched off. Switch it on in the list in System Settings."
                        ), "\(version) \(permission)")
                    XCTAssertFalse(instructions.wantsDrag, "nothing to drag in")
                }
            }
        }
        let denied = Instructions.for(
            permission: .fullDiskAccess, status: .denied, osVersion: macOS27_2_1, openPanelVisible: false)
        XCTAssertEqual(
            DragSection.title(app: relay, permission: .fullDiskAccess, instructions: denied),
            "Switch on Vitruvian Desktop Relay in Full Disk Access")
        let add = Instructions.for(
            permission: .fullDiskAccess, status: .notDetermined, osVersion: macOS27_2_1, openPanelVisible: false)
        XCTAssertEqual(
            DragSection.title(app: relay, permission: .fullDiskAccess, instructions: add),
            "Add Vitruvian Desktop Relay to Full Disk Access")
    }

    func testDragSectionReadsItsOwnInstructions() {
        let section = DragSection(
            permission: .accessibility, status: .unknown, appURL: relay, openPanelVisible: true,
            osVersion: macOS27_3)
        XCTAssertEqual(
            section.instructions,
            .for(permission: .accessibility, status: .unknown, osVersion: macOS27_3, openPanelVisible: true))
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
            .for(permission: .screenRecording, status: .notDetermined, osVersion: macOS27_3, openPanelVisible: true))
        guard case .steps(let list) = steps else { return XCTFail("steps from 27.3") }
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
        guard case .steps(let steps) = instructions else { return XCTFail("steps from 27.3") }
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

    /// The row turns out to be listed but off (denied) mid-drag: there is
    /// nothing to drag in any more, so the drag guidance ends.
    func testADragEndsWhenTheRowTurnsOutToBeListedAlready() async throws {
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
        XCTAssertFalse(guide.dropGuide.isDragging, "nothing to drag in")
        XCTAssertEqual(spotlight.log.last, .hide)
        XCTAssertEqual(panel.level, .floating)
        controller.window?.close()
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
