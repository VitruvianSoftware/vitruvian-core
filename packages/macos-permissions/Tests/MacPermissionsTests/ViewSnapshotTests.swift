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
import XCTest

@testable import MacPermissions

/// Draws the onboarding step and the Settings view with one row in every state,
/// in light and dark mode, and saves PNGs to the test outputs for a person to look at.
@MainActor
final class ViewSnapshotTests: XCTestCase {
    private let calculator = URL(fileURLWithPath: "/System/Applications/Calculator.app")

    private func everyStateCenter() async -> PermissionCenter {
        let music = AutomationTarget(bundleID: "com.apple.Music", name: "Music")
        let spotify = AutomationTarget(bundleID: "com.spotify.client", name: "Spotify")
        let requirements = [
            PermissionRequirement(.camera, reason: "Shows you in video calls."),
            PermissionRequirement(.microphone, reason: "Lets the people on a call hear you."),
            PermissionRequirement(
                .automation, reason: "Pauses your music while it reads a message aloud.",
                automationTargets: [music, spotify]),
            PermissionRequirement(
                .screenRecording, reason: "Sends a picture of your screen to your phone.",
                origin: .helper(appURL: calculator)),
            PermissionRequirement(
                .contacts, reason: "Shows names instead of numbers. Only needed for chats.", isOptional: true),
        ]
        let local = FakeSource(
            [
                "camera": RequirementStatus(overall: .granted),
                "microphone": RequirementStatus(overall: .denied),
                "contacts": RequirementStatus(overall: .notDetermined),
                "automation": RequirementStatus(
                    overall: .unknown,
                    targets: ["com.apple.Music": .granted, "com.spotify.client": .unknown],
                    note: "Open Spotify to check"),
            ],
            responsiblePath: "/Applications/Example.app/Contents/MacOS/Example")
        let helper = FakeSource(
            ["screen_recording": RequirementStatus(overall: .notDetermined)],
            responsiblePath: "/Applications/Calculator.app/Contents/MacOS/Calculator")
        let center = PermissionCenter(
            requirements: requirements, local: local, helper: helper, asker: FakeAsker(), pollInterval: 60)
        await center.refresh()
        return center
    }

    func testRowsRenderEveryState() async throws {
        let center = await everyStateCenter()
        let appearances: [(String, NSAppearance.Name)] = [("light", .aqua), ("dark", .darkAqua)]
        for (name, appearance) in appearances {
            let onboarding = host(
                PermissionsOnboardingView(appName: "Example", center: center, onFinish: {}), appearance: appearance)
            XCTAssertGreaterThan(onboarding.fittingSize.height, 200, "onboarding, \(name)")
            try writePNG(of: onboarding, named: "onboarding-\(name).png")

            let settings = host(PermissionsSettingsView(center: center), appearance: appearance)
            XCTAssertGreaterThan(settings.fittingSize.height, 200, "settings, \(name)")
            try writePNG(of: settings, named: "settings-\(name).png")
        }
    }

    func testCheckingStateRendersBeforeTheFirstRefresh() throws {
        let center = PermissionCenter(
            requirements: [PermissionRequirement(.camera, reason: "Shows you in video calls.")],
            local: FakeSource(), asker: FakeAsker(), pollInterval: 60)
        let row = host(
            PermissionRow(
                requirement: center.requirements[0], status: nil, onAllow: {}, onOpenSettings: {}),
            appearance: .aqua)
        XCTAssertGreaterThan(row.fittingSize.height, 20)
        try writePNG(of: row, named: "row-checking-light.png")
    }

    /// While Allow… runs, the row shows a spinner and its button is disabled.
    func testAskingStateRenders() throws {
        let row = host(
            PermissionRow(
                requirement: PermissionRequirement(.camera, reason: "Shows you in video calls."),
                status: RequirementStatus(overall: .notDetermined), isAsking: true, onAllow: {}, onOpenSettings: {}),
            appearance: .aqua)
        XCTAssertGreaterThan(row.fittingSize.height, 20)
        try writePNG(of: row, named: "row-asking-light.png")
    }

    /// A local Full Disk Access row offers this app's icon to drag in.
    func testLocalFullDiskAccessRenders() throws {
        let row = host(
            PermissionRow(
                requirement: PermissionRequirement(
                    .fullDiskAccess, reason: "Lets agents open files anywhere without asking."),
                status: RequirementStatus(overall: .notDetermined), onAllow: {}, onOpenSettings: {}),
            appearance: .aqua)
        XCTAssertGreaterThan(row.fittingSize.height, 60, "the row holds the icon and the hint")
        try writePNG(of: row, named: "row-local-full-disk-access-light.png")
    }

    /// An Automation row whose closed target shows its remembered answer: all
    /// on, so no button, and the note says how old the answer is.
    func testRememberedAutomationRenders() throws {
        let row = host(
            PermissionRow(
                requirement: PermissionRequirement(
                    .automation, reason: "Pauses your music while it reads a message aloud.",
                    automationTargets: [
                        AutomationTarget(bundleID: "com.apple.Music", name: "Music"),
                        AutomationTarget(bundleID: "com.spotify.client", name: "Spotify"),
                    ]),
                status: RequirementStatus(
                    overall: .granted, targets: ["com.apple.Music": .granted, "com.spotify.client": .granted],
                    note: "Spotify: allowed as of 2 days ago"),
                onAllow: {}, onOpenSettings: {}),
            appearance: .aqua)
        XCTAssertGreaterThan(row.fittingSize.height, 60, "the row holds both targets and the note")
        try writePNG(of: row, named: "row-automation-remembered-light.png")
    }

    /// The drag section in each of its forms: the list drag before macOS 27.3,
    /// the steps from 27.3 before and after "+", and a denied row, which still offers the icon.
    func testDragSectionRendersEachForm() throws {
        let relay = URL(fileURLWithPath: "/System/Applications/Calculator.app")
        let before = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 1)
        let from = OperatingSystemVersion(majorVersion: 27, minorVersion: 3, patchVersion: 0)
        let forms: [(String, PermissionStatus, OperatingSystemVersion, Bool)] = [
            ("list", .notDetermined, before, false),
            ("steps", .notDetermined, from, false),
            ("steps-panel-up", .notDetermined, from, true),
            ("denied", .denied, before, false),
            ("denied-steps", .denied, from, false),
        ]
        for (name, status, version, panelUp) in forms {
            let view = host(
                DragSection(
                    permission: .screenRecording, status: status, appURL: relay, openPanelVisible: panelUp,
                    osVersion: version),
                appearance: .aqua)
            XCTAssertGreaterThan(view.fittingSize.height, 40, name)
            try writePNG(of: view, named: "drag-section-\(name)-light.png")
        }
    }

    /// In the docked panel, the row whose pane is open leaves its icon to the
    /// drag section above the list.
    func testPanelWithTheDragSectionRenders() async throws {
        let center = await everyStateCenter()
        let controller = PermissionsWindowController(
            appName: "Example", center: center, sidecar: quietSidecar(), dropGuide: quietDropGuide(),
            spotlight: FakeSpotlight(), onClose: nil)
        let before = host(
            PermissionsOnboardingView(appName: "Example", center: center, guide: controller.guide, onFinish: {}),
            appearance: .aqua)
        center.openSettings("screen_recording")
        XCTAssertNotNil(controller.guide.section)
        let after = host(
            PermissionsOnboardingView(appName: "Example", center: center, guide: controller.guide, onFinish: {}),
            appearance: .aqua)
        XCTAssertGreaterThan(after.fittingSize.height, before.fittingSize.height, "the section shows")
        try writePNG(of: after, named: "onboarding-drag-section-light.png")
        controller.window?.close()
    }

    private func quietSidecar() -> SidecarEnvironment {
        var environment = SidecarEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [] }
        environment.schedulesPolls = false
        return environment
    }

    private func quietDropGuide() -> DropGuideEnvironment {
        var environment = DropGuideEnvironment()
        environment.windows = FakeWindowList()
        environment.settingsPIDs = { [] }
        environment.osVersion = OperatingSystemVersion(majorVersion: 27, minorVersion: 2, patchVersion: 1)
        environment.schedulesPolls = false
        return environment
    }

    /// Puts the view in a window 560 points wide, the onboarding window's width,
    /// and sizes it to fit its content. The window's own background is drawn
    /// behind it, as in a real window, so the PNG shows what a person sees.
    private func host<V: View>(_ view: V, appearance: NSAppearance.Name) -> NSView {
        let hosting = NSHostingView(
            rootView: view.frame(width: 560).background(Color(nsColor: .windowBackgroundColor)))
        hosting.appearance = NSAppearance(named: appearance)
        hosting.frame = NSRect(x: 0, y: 0, width: 560, height: 400)
        hosting.layoutSubtreeIfNeeded()
        hosting.frame.size = NSSize(width: 560, height: hosting.fittingSize.height)
        let window = NSWindow(
            contentRect: hosting.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: appearance)
        window.contentView = hosting
        hosting.layoutSubtreeIfNeeded()
        hosting.displayIfNeeded()
        return hosting
    }

    private func writePNG(of view: NSView, named name: String) throws {
        let rep = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: view.bounds))
        view.cacheDisplay(in: view.bounds, to: rep)
        let data = try XCTUnwrap(rep.representation(using: .png, properties: [:]))
        let directory = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"]
            .map { URL(fileURLWithPath: $0, isDirectory: true) } ?? FileManager.default.temporaryDirectory
        try data.write(to: directory.appendingPathComponent(name))
    }
}
