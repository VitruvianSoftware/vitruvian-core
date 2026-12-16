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
@testable import VitruvianSpeaker
@testable import VitruvianSpeakerCore

@MainActor
final class StyleChoiceViewSnapshotTests: XCTestCase {
    private var tempRoot: URL!

    override func setUpWithError() throws {
        tempRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("vitruvian-speaker-view-style-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        if let tempRoot {
            try? FileManager.default.removeItem(at: tempRoot)
        }
    }

    private func makeFixture(
        style: AnnouncementStyle? = nil,
        model: StyleModel? = nil,
        hasGeminiKey: Bool = false
    ) throws -> (
        configManager: ConfigManager,
        monitor: ChatMonitorService,
        door: AppDoor,
        switcher: AppSwitch
    ) {
        // Each fixture its own files: a key saved for one is not another's.
        let root = tempRoot.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let settingsURL = root.appendingPathComponent("settings.json")
        let historyURL = root.appendingPathComponent("history.json")
        let secretsURL = root.appendingPathComponent("secrets.json")
        let queueURL = root.appendingPathComponent("snooze_queue.json")
        let doorURL = root.appendingPathComponent("door.json")

        var config = SpeakerConfig(
            enabled: true,
            defaultTarget: "kitchen",
            structureId: "s1",
            structureName: "Home",
            targets: [
                "kitchen": SpeakerDevice(id: "d1", type: "SpeakerDevice", name: "Kitchen", room: "Kitchen"),
            ],
            quietHoursEnabled: false
        )
        config.effectiveSpeakHome = false
        config.effectiveSpeakLocal = false
        config.effectiveSpeakPhone = false
        config.announceClaudeCode = true
        config.announcementStyle = style
        config.styleModel = model
        try SpeakerConfigFile(url: settingsURL).write(config)

        let secrets = SecretStore(fileURL: secretsURL)
        if hasGeminiKey {
            try secrets.save(Secrets(geminiApiKey: "test-gemini-key")) // gitleaks:allow
        }
        let queue = SnoozeQueue(fileURL: queueURL)
        let configManager = ConfigManager(
            configPath: settingsURL,
            history: BroadcastHistory(fileURL: historyURL),
            secrets: secrets,
            snoozeQueue: queue
        )
        configManager.isConnectedToGoogle = true
        configManager.googleEmail = "alex@example.com"

        let monitor = ChatMonitorService(
            configManager: configManager,
            secrets: secrets
        )

        let profile = VitruvianSpeakerProfile(
            door: .app,
            settingsURL: settingsURL,
            historyURL: historyURL,
            secretsURL: secretsURL,
            messagePrefix: "test.\(UUID().uuidString).vitruvian-speaker",
            liveLockURL: nil,
            toolFolder: nil
        )
        let check = DoorCheck(
            file: DoorFile(url: doorURL),
            appInstalled: { true },
            fileExists: { _ in false }
        )
        let door = AppDoor(
            check: check,
            bundlePath: { "/Applications/Vitruvian Speaker.app" },
            monitor: monitor,
            effects: AppDoor.Effects(
                repairHooks: { _ in },
                startMonitorIfConfigured: {},
                stopMonitor: {},
                startListening: {},
                stopListening: {}
            ),
            extensionReadsChat: { _ in false },
            later: { _ in }
        )
        let switcher = AppSwitch(
            door: door,
            parts: AppSwitch.Parts(
                appProfile: profile,
                home: root,
                now: Date.init,
                copy: { _, _ in throw DoorCopyError.unreadableSecrets(path: "") },
                credentialsChangedIn: { _ in },
                turnOffLoginItem: {},
                moveToTrash: {},
                quit: {},
                openVitruvian: { false }
            )
        )

        return (configManager, monitor, door, switcher)
    }

    private func expectSensible(_ sizes: [NSSize], minWidth: CGFloat, _ name: String) {
        XCTAssertEqual(sizes.count, 2, name)
        for size in sizes {
            XCTAssertGreaterThanOrEqual(size.width, minWidth, name)
            XCTAssertGreaterThan(size.height, 120, name)
            XCTAssertLessThan(size.height, 2000, name)
        }
    }

    private func menuBar(_ fx: (configManager: ConfigManager, monitor: ChatMonitorService, door: AppDoor, switcher: AppSwitch)) -> MenuBarView {
        MenuBarView(configManager: fx.configManager, monitorService: fx.monitor, viewModel: MenuBarViewModel(),
                    door: fx.door, switcher: fx.switcher)
    }

    private func settings(_ fx: (configManager: ConfigManager, monitor: ChatMonitorService, door: AppDoor, switcher: AppSwitch)) -> SettingsView {
        SettingsView(configManager: fx.configManager, monitorService: fx.monitor, viewModel: SettingsViewModel(),
                     door: fx.door, switcher: fx.switcher)
    }

    private static let macRows = [
        "Written for listening — on this Mac", "Plain summary — on this Mac", "Status update — on this Mac",
        "Conversational — on this Mac", "Custom — on this Mac…",
    ]
    private static let omlxRows = [
        "Written for listening — oMLX", "Plain summary — oMLX", "Status update — oMLX",
        "Conversational — oMLX", "Custom — oMLX…",
    ]
    private static let geminiRows = [
        "Written for listening — Gemini", "Plain summary — Gemini", "Status update — Gemini",
        "Conversational — Gemini", "Custom — Gemini…",
    ]

    private func labels(_ picker: StyleChoicePicker) -> [[String]] { picker.groups.map { $0.map(\.label) } }

    /// The menu bar cannot take a Gemini key: Gemini rows only once one is
    /// saved, and the row in use always. Read from the picker the menu bar
    /// places, not from the list it is built from.
    func testTheMenuBarOffersGeminiRowsOnlyWithASavedKey() throws {
        let noKey = try makeFixture(style: .listening, model: nil, hasGeminiKey: false)
        XCTAssertEqual(labels(menuBar(noKey).stylePicker), [["As written"], Self.macRows, Self.omlxRows])
        XCTAssertTrue(menuBar(noKey).stylePicker.hidesLabel, "the menu bar's caption names it")

        let withKey = try makeFixture(style: .listening, model: nil, hasGeminiKey: true)
        XCTAssertEqual(labels(menuBar(withKey).stylePicker), [["As written"], Self.macRows, Self.omlxRows, Self.geminiRows])

        let geminiNoKey = try makeFixture(style: .plain, model: .gemini, hasGeminiKey: false)
        XCTAssertEqual(labels(menuBar(geminiNoKey).stylePicker), [["As written"], Self.macRows, Self.omlxRows, ["Plain summary — Gemini"]],
                       "the saved Gemini row stays, so the picker shows what is set")
    }

    /// Settings sits beside the key field: every row, with a key or without.
    func testSettingsOffersEveryRowWithOrWithoutAKey() throws {
        for hasKey in [false, true] {
            let fx = try makeFixture(style: .listening, model: nil, hasGeminiKey: hasKey)
            XCTAssertEqual(labels(settings(fx).stylePicker), [["As written"], Self.macRows, Self.omlxRows, Self.geminiRows], "key: \(hasKey)")
            XCTAssertFalse(settings(fx).stylePicker.hidesLabel, "Settings shows the picker's own label")
        }
    }

    /// The key saved from Settings shows at once; one saved elsewhere shows
    /// the next time the menu or Settings opens (`checkConnection`), and no
    /// view reads the secrets file as it draws.
    func testAKeySavedInSettingsBringsTheGeminiRowsToTheMenuBar() throws {
        let fx = try makeFixture(style: .listening, model: nil, hasGeminiKey: false)
        XCTAssertEqual(labels(menuBar(fx).stylePicker).count, 3)
        try fx.configManager.saveGeminiKey("  test-gemini-key  ") // gitleaks:allow
        XCTAssertTrue(fx.configManager.hasGeminiKey)
        XCTAssertEqual(labels(menuBar(fx).stylePicker), [["As written"], Self.macRows, Self.omlxRows, Self.geminiRows])
        try fx.configManager.saveGeminiKey("")
        XCTAssertEqual(labels(menuBar(fx).stylePicker), [["As written"], Self.macRows, Self.omlxRows], "cleared: the Gemini rows go")
    }

    /// Settings and the menu bar render with the combined picker, as a person
    /// meets them: a legacy file (listening, no model), and a Gemini row with
    /// no key (Settings shows the key field under the picker). The rows
    /// themselves are checked above; this checks the screens still draw.
    func testSettingsAndMenuBarRenderWithTheCombinedStylePicker() throws {
        let legacy = try makeFixture(style: .listening, model: nil, hasGeminiKey: false)
        XCTAssertEqual(StyleChoice(config: legacy.configManager.config).label, "Written for listening — on this Mac")
        expectSensible(try Snapshot.render("settings-style-listening-on-this-mac", width: 540) {
            settings(legacy).generalTab
        }, minWidth: 540, "settings-style-listening-on-this-mac")
        expectSensible(try Snapshot.render("menubar-style-listening-on-this-mac", width: 340) {
            menuBar(legacy)
        }, minWidth: 340, "menubar-style-listening-on-this-mac")

        let gemini = try makeFixture(style: .listening, model: .gemini, hasGeminiKey: false)
        XCTAssertTrue(gemini.configManager.config.showsStyleGeminiKey, "a Gemini row brings the key field")
        let noKeySizes = try Snapshot.render("settings-style-listening-gemini-no-key", width: 540) {
            settings(gemini).generalTab
        }
        expectSensible(noKeySizes, minWidth: 540, "settings-style-listening-gemini-no-key")

        let apple = try makeFixture(style: .listening, model: .apple, hasGeminiKey: false)
        XCTAssertFalse(apple.configManager.config.showsStyleGeminiKey)
        let appleSizes = try Snapshot.render("settings-style-listening-apple", width: 540) {
            settings(apple).generalTab
        }
        XCTAssertGreaterThan(noKeySizes[0].height, appleSizes[0].height, "the key field adds rows under the picker")
    }
}
