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

    func testTheStepsFollowTheOpenPanelTheSidecarFollows() {
        let row = PermissionRequirement(.screenRecording, reason: "r", origin: .helper(appURL: relay))
        let center = PermissionCenter(requirements: [row], local: FakeSource(), asker: FakeAsker(), pollInterval: 60)
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: sidecarEnvironment(openPanel: true),
            dropGuide: dropEnvironment(macOS27_3), spotlight: FakeSpotlight(), onClose: nil)
        XCTAssertFalse(controller.guide.openPanelVisible)
        let settings = WindowInfo(number: 7, pid: 100, bounds: CGRect(x: 300, y: 100, width: 800, height: 600))
        let openPanel = WindowInfo(
            number: 9, pid: 100, bounds: CGRect(x: 500, y: 200, width: 600, height: 400), layer: 8)
        controller.sidecar.join(target: .settings)
        controller.sidecar.apply(snapshot: [settings])
        controller.sidecar.apply(snapshot: [settings])
        XCTAssertEqual(controller.sidecar.target, .settings)
        XCTAssertFalse(controller.guide.openPanelVisible)
        controller.sidecar.apply(snapshot: [openPanel, settings])
        XCTAssertEqual(controller.sidecar.target, .openPanel)
        XCTAssertTrue(controller.guide.openPanelVisible, "up as soon as it is seen, before it settles")
        controller.sidecar.apply(snapshot: [openPanel, settings])
        controller.sidecar.apply(snapshot: [openPanel, settings])
        XCTAssertTrue(controller.guide.openPanelVisible, "docked beside it")
        controller.sidecar.apply(snapshot: [settings])
        XCTAssertEqual(controller.sidecar.target, .settings, "the Open panel closed")
        XCTAssertFalse(controller.guide.openPanelVisible)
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
