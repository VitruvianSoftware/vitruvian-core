// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import MacTestSupport
import XCTest

@testable import VitruvianCourierCore

/// ⌘1 to ⌘9 in the command bar (Select First 9 Commands Modifier) pick the nth result, and the first nine rows say so.
@MainActor
final class CommandBarNumberKeysTests: XCTestCase {
    private var suiteName: String!
    private var defaults: UserDefaults!
    private var ran: [String] = []

    override func setUp() async throws {
        suiteName = "CommandBarNumberKeysTests.\(UUID().uuidString)"
        defaults = ScratchDefaults.suite(named: suiteName)!
        ran = []
    }

    override func tearDown() async throws {
        AppLockGate.shared.resetForTesting()
        UserDefaults.standard.removePersistentDomain(forName: suiteName)
    }

    private func command(_ n: Int) -> CourierCommand {
        CourierCommand(id: "test.\(n)", title: "Command \(String(format: "%02d", n))", category: .chat,
                       run: { [unowned self] in ran.append("test.\(n)") })
    }

    private func model(commands count: Int = 12) -> CommandBarModel {
        let commands = (1 ... count).map(command)
        let model = CommandBarModel(defaults: defaults, commandsProvider: { commands },
                                    recentChatsProvider: {
                                        [chatRow("!r1", name: "Alice", network: "signal"), chatRow("!r2", name: "Bob", network: "signal")]
                                    })
        return model
    }

    func testTheFirstNineRowsHaveANumberHintAndTheRestHaveNone() {
        let model = model()
        model.open()
        XCTAssertEqual((0 ..< 11).map { model.numberHint(forRowAt: $0) },
                       ["⌘1", "⌘2", "⌘3", "⌘4", "⌘5", "⌘6", "⌘7", "⌘8", "⌘9", nil, nil])
    }

    func testTheHintFollowsTheModifierSetInShortcutsAndIsGoneWhenItIsOff() {
        let model = model()
        model.open()
        model.numberChord = { KeyChord(key: "", option: true, control: true) }
        XCTAssertEqual(model.numberHint(forRowAt: 0), "⌃⌥1")
        model.numberChord = { nil }
        XCTAssertNil(model.numberHint(forRowAt: 0))
        XCTAssertFalse(model.executeNumbered(1), "off means the keys do nothing")
        XCTAssertEqual(ran, [])
    }

    func testANumberRunsThatResultAndClosesTheBar() {
        let model = model()
        model.open()
        XCTAssertTrue(model.executeNumbered(3))
        XCTAssertEqual(ran, ["test.3"])
        XCTAssertFalse(model.isPresented)
    }

    func testNumbersCountResultsAsTheyAreShownNotAsTheyAreRegistered() {
        let model = model()
        model.open(initialQuery: "Command 1")
        let shown = model.displayedCommands.map(\.id)
        XCTAssertGreaterThan(shown.count, 1)
        XCTAssertTrue(model.executeNumbered(2))
        XCTAssertEqual(ran, [shown[1]], "⌘2 is the second row on screen")
    }

    func testANumberWithNoRowThereDoesNothing() {
        let model = model(commands: 3)
        model.open()
        XCTAssertFalse(model.executeNumbered(4))
        XCTAssertFalse(model.executeNumbered(0))
        XCTAssertFalse(model.executeNumbered(10))
        XCTAssertEqual(ran, [])
        XCTAssertTrue(model.isPresented, "the bar stays open")
    }

    func testNumbersPickRecentChatsInThatList() {
        let model = model()
        var opened: [String] = []
        model.onSelectRecentChat = { opened.append($0) }
        model.openInRecentChatsMode()
        XCTAssertEqual(model.numberHint(forRowAt: 1), "⌘2")
        XCTAssertTrue(model.executeNumbered(2))
        XCTAssertEqual(opened, ["!r2"])
        XCTAssertFalse(model.executeNumbered(3), "only two chats are listed")
    }

    func testNumbersDoNothingWhileTheBarIsClosed() {
        let model = model()
        XCTAssertFalse(model.executeNumbered(1), "⌘1 belongs to the spaces then")
        XCTAssertEqual(ran, [])
    }
}
