// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import SwiftUI
import VitruvianCourierCore
import XCTest

@testable import VitruvianCourier

/// The selected message's look (a tint and a 2-point accent bar, over any background), the several-selected state
/// reaching the table's rows, the bar above the composer, and ⌘1 to ⌘9 in the command bar, against the real views.
/// Look at selection-row-*, selection-bar-*.
@MainActor
final class KeyboardSelectionViewTests: XCTestCase {
    private var suites: [String] = []

    override func tearDown() async throws {
        for name in suites { ScratchDefaults.suite(named: name)?.removePersistentDomain(forName: name) }
        suites = []
        AppLockGate.shared.resetForTesting()
    }

    private func defaults() -> UserDefaults {
        let name = "courier.keyboard-selection.\(UUID().uuidString)"
        suites.append(name)
        return ScratchDefaults.suite(named: name)!
    }

    private func offlineApp() -> AppModel {
        AppModel(supervisor: EngineSupervisor(
            enginePath: "/nonexistent/vitruvian-courier-engine",
            dataDir: FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-courier-keyboard-selection"),
            environment: [:], launcher: FoundationProcessLauncher()))
    }

    // MARK: - The row

    private let accentHex = "#0D9488"
    private let rowWidth: CGFloat = 400

    private func bitmap(_ name: String, _ suffix: String) throws -> NSBitmapImageRep {
        let url = Snapshot.directory.appendingPathComponent("\(name)-\(suffix).png")
        return try XCTUnwrap(NSBitmapImageRep(data: Data(contentsOf: url)))
    }

    /// The colour at (`x` points from the left, the middle of the height). The pixels are in whatever colour space
    /// the screen has (Display P3 on a Mac laptop), which is why every expectation below is a swatch drawn the same
    /// way, never a number worked out from the hex.
    private func pixel(_ rep: NSBitmapImageRep, x: CGFloat, width: CGFloat? = nil) throws -> NSColor {
        let scale = CGFloat(rep.pixelsWide) / (width ?? rowWidth)
        return try XCTUnwrap(rep.colorAt(x: Int(x * scale), y: rep.pixelsHigh / 2)?.usingColorSpace(.sRGB))
    }

    private func render(_ name: String, isSelected: Bool = false, isInSelection: Bool = false) throws {
        // Mine, so the left of the row is free of avatar and bubble.
        let item = try XCTUnwrap(Fixture.items([Fixture.text("$m", "Hello there", mine: true, ts: 3)]).first {
            if case .message = $0 { true } else { false }
        })
        let ui = MessageUI()
        let actions = VitruvianCourier.MessageActions(now: { Fixture.now })
        try Snapshot.render(name, width: rowWidth) {
            TimelineItemView(item: item, isSelected: isSelected, isInSelection: isInSelection, showsSent: false,
                             actions: actions, ui: ui)
                .environment(\.themeAccentHex, accentHex)
        }
    }

    /// A swatch of `colour` over the window's background, drawn like the rows are, for the pixel to be compared with.
    private func swatch(_ name: String, _ colour: Color) throws {
        try Snapshot.render(name, width: 20, height: 20) { colour.frame(width: 20, height: 20) }
    }

    private func isClose(_ a: NSColor, _ b: NSColor, within tolerance: CGFloat = 0.02) -> Bool {
        abs(a.redComponent - b.redComponent) < tolerance && abs(a.greenComponent - b.greenComponent) < tolerance
            && abs(a.blueComponent - b.blueComponent) < tolerance
    }

    private func describe(_ c: NSColor) -> String {
        String(format: "(%.3f, %.3f, %.3f)", c.redComponent, c.greenComponent, c.blueComponent)
    }

    func testASelectedRowIsTintedWithTheAccentAtTheDesignedStrengthWithAnAccentBarOnItsLeadingEdge() throws {
        try render("selection-row-none")
        try render("selection-row-in-range", isInSelection: true)
        try render("selection-row-selected", isSelected: true)
        for (suffix, isDark) in [("light", false), ("dark", true)] {
            let barHex = SelectionHighlight.barHex(accent: accentHex, isDark: isDark)
            try swatch("selection-swatch-tint-\(isDark)",
                       try XCTUnwrap(Color(hex: accentHex)).opacity(SelectionHighlight.fillOpacity(isDark: isDark)))
            try swatch("selection-swatch-bar-\(isDark)", try XCTUnwrap(Color(hex: barHex)))
            try swatch("selection-swatch-none-\(isDark)", .clear)
            let tint = try pixel(try bitmap("selection-swatch-tint-\(isDark)", suffix), x: 10, width: 20)
            let bar = try pixel(try bitmap("selection-swatch-bar-\(isDark)", suffix), x: 10, width: 20)
            let background = try pixel(try bitmap("selection-swatch-none-\(isDark)", suffix), x: 10, width: 20)
            XCTAssertFalse(isClose(tint, background), "\(suffix): the swatches differ (\(describe(tint)) \(describe(background)))")

            let plain = try bitmap("selection-row-none", suffix)
            XCTAssertTrue(isClose(try pixel(plain, x: 30), background), "\(suffix): an unselected row is plain")
            XCTAssertTrue(isClose(try pixel(plain, x: 0.75), background), "\(suffix): and has no bar")

            for name in ["selection-row-in-range", "selection-row-selected"] {
                let rep = try bitmap(name, suffix)
                let tinted = try pixel(rep, x: 30)
                XCTAssertTrue(isClose(tinted, tint),
                              "\(name) \(suffix): the accent at \(SelectionHighlight.fillOpacity(isDark: isDark)): got \(describe(tinted)), expected \(describe(tint))")
                // The bar: the accent itself (moved only where it would hardly show), 2 points wide.
                let first = try pixel(rep, x: 0.5), second = try pixel(rep, x: 1.5)
                XCTAssertTrue(isClose(first, bar), "\(name) \(suffix): the bar is on the leading edge: got \(describe(first)), expected \(describe(bar))")
                XCTAssertTrue(isClose(second, bar), "\(name) \(suffix): and 2 points wide: got \(describe(second))")
                let after = try pixel(rep, x: 3.5)
                XCTAssertTrue(isClose(after, tint), "\(name) \(suffix): and no wider: got \(describe(after)), expected \(describe(tint))")
            }
        }
    }

    // MARK: - The table

    func testSeveralSelectedMessagesReachTheTablesRowsAsTintNotAsAnActionBar() throws {
        let app = offlineApp()
        let store = defaults()
        let prefs = ComposerPreferences(defaults: store)
        let conversation = ConversationModel(appModel: app, preferences: prefs)
        final class NoPasteboard: TextPasteboard { func setString(_: String) {} }
        let messageActions = MessageActionsModel(conversation: conversation, appModel: app, preferences: prefs,
                                                 pasteboard: NoPasteboard())
        let ui = MessageUI()
        let actions = MessageRowActions.make(
            conversation: conversation, messageActions: messageActions, preferences: prefs,
            composer: conversation.composer, ui: ui, source: .chat, select: { _ in })
        let env = TimelineRowEnvironment(
            appearance: nil, themeRoomID: nil, themeAccentHex: accentHex, redactNamesAndPictures: false,
            liquidGlass: false, timelineCovered: false, messagePointSize: 13, zoomMultiplier: 1.0,
            colorScheme: .light, reactionCardOverride: nil, clickTargetProbe: nil)
        let item = try XCTUnwrap(Fixture.items([Fixture.text("$t1", "Hello", mine: false, ts: 10)]).first {
            $0.id == "$t1"
        })
        func entry(inSelection: Bool, selected: Bool = false) -> TimelineRowEntry {
            TimelineRowEntry.item(
                item, isSelected: selected, isInSelection: inSelection, isHighlighted: false, showsSent: false,
                actions: actions, ui: ui, messageActions: messageActions,
                voiceNoteTranscripts: conversation.voiceNoteTranscripts, timerChoicesCount: 0, env: env,
                isPickingReaction: false)
        }
        let plain = entry(inSelection: false)
        let tinted = entry(inSelection: true)
        XCTAssertNotEqual(plain.visualHash, tinted.visualHash, "the row redraws when it joins the selection")
        XCTAssertEqual(plain.contentRevision, tinted.contentRevision, "but its height does not change")
        XCTAssertTrue(tinted.isInSelection)
        XCTAssertFalse(tinted.isSelected)
        XCTAssertFalse(tinted.isRaised, "no action bar to raise the row for")
        XCTAssertTrue(entry(inSelection: false, selected: true).isRaised, "a single selected message still has its bar")
    }

    // MARK: - The bar above the composer

    func testTheBarAboveTheComposerCountsTheSelectedMessagesAndRenders() throws {
        XCTAssertEqual(MessageSelectionBar.countTitle(3), "3 messages selected")

        let app = offlineApp()
        let prefs = ComposerPreferences(defaults: defaults())
        let conversation = ConversationModel(appModel: app, preferences: prefs)
        conversation.setSnapshotItemsForTesting(Fixture.items([
            Fixture.text("$a", "One", mine: false, ts: 12), Fixture.text("$b", "Two", mine: true, ts: 11),
            Fixture.text("$c", "Three", mine: false, ts: 10),
        ]))
        final class NoPasteboard: TextPasteboard { func setString(_: String) {} }
        let actions = MessageActionsModel(conversation: conversation, appModel: app, preferences: prefs,
                                          pasteboard: NoPasteboard())
        XCTAssertTrue(conversation.extendSelectionToOlder())
        XCTAssertTrue(conversation.extendSelectionToOlder())
        XCTAssertTrue(conversation.extendSelectionToOlder())
        XCTAssertEqual(conversation.selectedMessageIDs.count, 3)
        let sizes = try Snapshot.render("selection-bar", width: 480) {
            MessageSelectionBar(ids: conversation.selectedMessageIDs, actions: actions, cancel: {})
        }
        XCTAssertEqual(sizes.count, 2)
        XCTAssertGreaterThan(try XCTUnwrap(sizes.first).height, 10, "the bar has height: it drew")
    }

    func testTheBarsHelpNamesTheShareThatCanDoTheAction() {
        XCTAssertEqual(MessageSelectionBar.partial(3, of: 5, "Delete the selected messages"),
                       "Delete the selected messages (3 of 5 can)")
        XCTAssertEqual(MessageSelectionBar.partial(5, of: 5, "Delete the selected messages"),
                       "Delete the selected messages")
    }

    // MARK: - The thread pane

    /// The thread pane with three replies of mine, `selected` of them selected together from the newest up: the pixels
    /// on the rows' leading edge that are the accent bar.
    private func barPixelRows(selected: Int, name: String) throws -> Int {
        let app = offlineApp()
        let prefs = ComposerPreferences(defaults: defaults())
        let conversation = ConversationModel(appModel: app, preferences: prefs)
        final class NoPasteboard: TextPasteboard { func setString(_: String) {} }
        let actions = MessageActionsModel(conversation: conversation, appModel: app, preferences: prefs,
                                          pasteboard: NoPasteboard())
        let focus = MessageFocus()
        actions.focus = focus
        conversation.thread.setSnapshotStateForTesting(roomID: Fixture.room, rootID: "$a", items: Fixture.items([
            Fixture.text("$a", "First reply", mine: true, ts: 12), Fixture.text("$b", "Second reply", mine: true, ts: 11),
            Fixture.text("$c", "Third reply", mine: true, ts: 10),
        ]))
        let ids = conversation.thread.messageIDs
        XCTAssertEqual(ids, ["$a", "$b", "$c"])
        for _ in 0 ..< selected { XCTAssertTrue(focus.extendPaneSelection(by: -1, in: ids)) }
        XCTAssertEqual(focus.paneSelectedIDs(in: ids).count, selected)
        try Snapshot.render(name, width: 380, height: 520) {
            ThreadPane(thread: conversation.thread, conversation: conversation, composer: conversation.thread.composer,
                       messageActions: actions, preferences: prefs, focus: focus)
                .environment(\.themeAccentHex, accentHex)
        }
        try swatch("\(name)-bar", try XCTUnwrap(Color(hex: SelectionHighlight.barHex(accent: accentHex, isDark: false))))
        let bar = try pixel(try bitmap("\(name)-bar", "light"), x: 10, width: 20)
        let rep = try bitmap(name, "light")
        let scale = CGFloat(rep.pixelsWide) / 380
        var rows = 0
        for y in 0 ..< rep.pixelsHigh {
            // The rows start 14 points in (the pane's padding); the bar is the first 2 points of the row.
            if let colour = rep.colorAt(x: Int(14.5 * scale), y: y)?.usingColorSpace(.sRGB), isClose(colour, bar) {
                rows += 1
            }
        }
        return rows
    }

    func testTheThreadPaneTintsAndBarsSeveralSelectedReplies() throws {
        XCTAssertEqual(try barPixelRows(selected: 0, name: "selection-pane-none"), 0, "nothing selected: no bar")
        let several = try barPixelRows(selected: 2, name: "selection-pane-two")
        let three = try barPixelRows(selected: 3, name: "selection-pane-three")
        XCTAssertGreaterThan(several, 40, "two replies selected: each row has the bar on its leading edge")
        XCTAssertGreaterThan(three, several + 20, "three selected have more of it")
    }

    // MARK: - The command bar's number keys

    private func commandBarModel(ran: @escaping (String) -> Void) -> CommandBarModel {
        let commands = (1 ... 4).map { n in
            CourierCommand(id: "c\(n)", title: "Command \(n)", category: .chat, run: { ran("c\(n)") })
        }
        return CommandBarModel(defaults: defaults(), commandsProvider: { commands })
    }

    private func keyEvent(_ digit: String, modifiers: NSEvent.ModifierFlags, window: NSWindow) throws -> NSEvent {
        try XCTUnwrap(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: modifiers, timestamp: 0,
            windowNumber: window.windowNumber, context: nil, characters: digit, charactersIgnoringModifiers: digit,
            isARepeat: false, keyCode: 0x13))
    }

    func testCommandOneToNineInTheOpenCommandBarRunTheNthResult() throws {
        _ = NSApplication.shared
        var ran: [String] = []
        let model = commandBarModel { ran.append($0) }
        let host = NSHostingView(rootView: CommandBarOverlay(model: model))
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 640, height: 480), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        window.contentView = host
        host.frame = NSRect(x: 0, y: 0, width: 640, height: 480)
        window.setFrameOrigin(NSPoint(x: -10_000, y: -10_000))
        window.orderFrontRegardless()
        defer { window.orderOut(nil); window.contentView = nil }
        model.open()
        for _ in 0 ..< 30 {
            RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.01))
            host.layoutSubtreeIfNeeded()
        }

        XCTAssertTrue(window.performKeyEquivalent(with: try keyEvent("2", modifiers: [.command], window: window)),
                      "⌘2 is taken by the command bar, before the menu bar's Go to Space")
        XCTAssertEqual(ran, ["c2"])
        XCTAssertFalse(model.isPresented)
    }

    func testTheNumberKeysFollowTheModifierSetInShortcutsAndAreOffWithoutOne() throws {
        _ = NSApplication.shared
        var ran: [String] = []
        let model = commandBarModel { ran.append($0) }
        model.numberChord = { KeyChord(key: "", control: true) }
        let host = NSHostingView(rootView: CommandBarOverlay(model: model))
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 640, height: 480), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        window.contentView = host
        host.frame = NSRect(x: 0, y: 0, width: 640, height: 480)
        window.setFrameOrigin(NSPoint(x: -10_000, y: -10_000))
        window.orderFrontRegardless()
        defer { window.orderOut(nil); window.contentView = nil }
        model.open()
        for _ in 0 ..< 30 {
            RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.01))
            host.layoutSubtreeIfNeeded()
        }

        XCTAssertFalse(window.performKeyEquivalent(with: try keyEvent("3", modifiers: [.command], window: window)),
                       "⌘3 is not the modifier now")
        XCTAssertEqual(ran, [])
        XCTAssertTrue(window.performKeyEquivalent(with: try keyEvent("3", modifiers: [.control], window: window)))
        XCTAssertEqual(ran, ["c3"])
    }

    func testTheKeyChordFromAnEventNamesArrowsAndKeepsModifiers() throws {
        let window = NSWindow(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)
        func event(_ keyCode: UInt16, _ flags: NSEvent.ModifierFlags, _ characters: String) throws -> NSEvent {
            try XCTUnwrap(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: window.windowNumber,
                context: nil, characters: characters, charactersIgnoringModifiers: characters, isARepeat: false,
                keyCode: keyCode))
        }
        XCTAssertEqual(KeyChord(event: try event(126, [.shift], "\u{F700}")), KeyChord(key: "up", shift: true))
        XCTAssertEqual(KeyChord(event: try event(125, [.shift], "\u{F701}")), KeyChord(key: "down", shift: true))
        XCTAssertEqual(KeyChord(event: try event(126, [], "\u{F700}")), KeyChord(key: "up"))
        XCTAssertEqual(KeyChord(event: try event(0x2C, [.command, .option], "/")),
                       KeyChord(key: "/", command: true, option: true))
    }
}
