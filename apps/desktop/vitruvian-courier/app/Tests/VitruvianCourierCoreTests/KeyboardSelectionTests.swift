// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Selecting several messages from the keyboard (Shift+↑ / Shift+↓) into the one selection the Copy, Forward and
/// Delete bar and ⌘C act on, and the hotkeys that come with it (Multi Select Previous / Next Message, Show Unread
/// Threads, Reload App, Send Feedback). All data here is made up.
@MainActor
final class KeyboardSelectionTests: XCTestCase {
    private var harnesses: [ConversationHarness] = []
    private var suites: [String] = []

    override func tearDown() async throws {
        for harness in harnesses { await harness.stop() }
        harnesses = []
        for name in suites { UserDefaults.standard.removePersistentDomain(forName: name) }
        suites = []
        AppLockGate.shared.resetForTesting()
    }

    /// Chat !a with four messages: $1 Ann "One", $2 mine "Two", $3 Ann "Three", $4 mine "Four".
    private func start() async throws -> (ConversationHarness, MessageActionsModel, FakePasteboard) {
        let h = try await startConversation(
            ["!a": [textEvent(id: "$1", room: "!a", at: 1, body: "One"),
                    textEvent(id: "$2", room: "!a", at: 2, body: "Two", mine: true),
                    textEvent(id: "$3", room: "!a", at: 3, body: "Three"),
                    textEvent(id: "$4", room: "!a", at: 4, body: "Four", mine: true)]],
            features: ["!a": featuresJSON()],
            rows: ["!a": chatRow("!a", name: "Ann")])
        harnesses.append(h)
        h.script.rooms = [room("!b", ts: 1, name: "Chat B"), room("!c", ts: 1, name: "Chat C")]
        try await h.open("!a")
        let pasteboard = FakePasteboard()
        let actions = MessageActionsModel(conversation: h.conversation, appModel: h.app, preferences: h.preferences,
                                          pasteboard: pasteboard)
        return (h, actions, pasteboard)
    }

    // MARK: - Extending the selection

    func testShiftUpFromNothingSelectsTheNewestAndThenExtendsUpward() async throws {
        let (h, _, _) = try await start()
        let chat = h.conversation
        XCTAssertEqual(chat.selectedMessageIDs, [])
        XCTAssertFalse(chat.isMultiSelecting)

        XCTAssertTrue(chat.extendSelectionToOlder())
        XCTAssertEqual(chat.selectedMessageIDs, ["$4"], "the newest first, as ↑ does")
        XCTAssertFalse(chat.isMultiSelecting, "one message is the ordinary selection, with its action bar")

        XCTAssertTrue(chat.extendSelectionToOlder())
        XCTAssertTrue(chat.extendSelectionToOlder())
        XCTAssertEqual(chat.selectedMessageIDs, ["$2", "$3", "$4"], "oldest first")
        XCTAssertTrue(chat.isMultiSelecting)
        XCTAssertEqual(chat.selectedMessageID, "$2", "the end that moves")
        XCTAssertEqual(chat.rangeAnchorID, "$4")

        XCTAssertTrue(chat.extendSelectionToOlder())
        XCTAssertTrue(chat.extendSelectionToOlder(), "the oldest loaded stays")
        XCTAssertEqual(chat.selectedMessageIDs, ["$1", "$2", "$3", "$4"])
    }

    func testShiftDownTakesMessagesBackOutAndCanPassTheAnchor() async throws {
        let (h, _, _) = try await start()
        let chat = h.conversation
        chat.selectedMessageID = "$2"

        XCTAssertTrue(chat.extendSelectionToOlder())
        XCTAssertEqual(chat.selectedMessageIDs, ["$1", "$2"])
        XCTAssertTrue(chat.extendSelectionToNewer())
        XCTAssertEqual(chat.selectedMessageIDs, ["$2"], "back to the anchor: one message, no bar")
        XCTAssertFalse(chat.isMultiSelecting)
        XCTAssertNil(chat.rangeAnchorID)

        XCTAssertTrue(chat.extendSelectionToNewer())
        XCTAssertTrue(chat.extendSelectionToNewer())
        XCTAssertEqual(chat.selectedMessageIDs, ["$2", "$3", "$4"], "past the anchor the other way")
        XCTAssertTrue(chat.extendSelectionToNewer(), "the newest stays")
        XCTAssertEqual(chat.selectedMessageIDs, ["$2", "$3", "$4"])
    }

    func testShiftDownWithNothingSelectedIsNotUsed() async throws {
        let (h, _, _) = try await start()
        XCTAssertFalse(h.conversation.extendSelectionToNewer())
        XCTAssertEqual(h.conversation.selectedMessageIDs, [])
    }

    func testChoosingOneMessageAnyOtherWayEndsTheSelection() async throws {
        let (h, _, _) = try await start()
        let chat = h.conversation
        chat.selectedMessageID = "$4"
        _ = chat.extendSelectionToOlder()
        _ = chat.extendSelectionToOlder()
        XCTAssertEqual(chat.selectedMessageIDs, ["$2", "$3", "$4"])

        // A click (the row sets the ID) or ↑ is one message again.
        chat.selectedMessageID = "$1"
        XCTAssertEqual(chat.selectedMessageIDs, ["$1"])
        XCTAssertNil(chat.rangeAnchorID)

        chat.selectedMessageID = "$4"
        _ = chat.extendSelectionToOlder()
        XCTAssertTrue(chat.selectOlderMessage())
        XCTAssertEqual(chat.selectedMessageIDs, ["$2"], "↑ moves the end and drops the rest")
    }

    func testEscapeClearsTheWholeSelection() async throws {
        let (h, _, _) = try await start()
        let chat = h.conversation
        _ = chat.extendSelectionToOlder()
        _ = chat.extendSelectionToOlder()
        XCTAssertTrue(chat.isMultiSelecting)

        XCTAssertTrue(chat.deselectMessage(), "Esc is used by the selection")
        XCTAssertEqual(chat.selectedMessageIDs, [])
        XCTAssertNil(chat.selectedMessageID)
        XCTAssertNil(chat.rangeAnchorID)
        XCTAssertFalse(chat.deselectMessage(), "a second Esc goes on to its next use")
    }

    func testShiftClickSelectsFromTheSelectedMessageToTheClickedOne() async throws {
        let (h, _, _) = try await start()
        let chat = h.conversation
        chat.extendSelection(to: "$3")
        XCTAssertEqual(chat.selectedMessageIDs, ["$3"], "with nothing selected it selects the message alone")
        chat.extendSelection(to: "$1")
        XCTAssertEqual(chat.selectedMessageIDs, ["$1", "$2", "$3"])
        chat.extendSelection(to: "$4")
        XCTAssertEqual(chat.selectedMessageIDs, ["$3", "$4"], "from the same anchor, the other way")
    }

    func testOpeningAnotherChatEndsTheSelection() async throws {
        let (h, _, _) = try await start()
        let chat = h.conversation
        _ = chat.extendSelectionToOlder()
        _ = chat.extendSelectionToOlder()
        XCTAssertTrue(chat.isMultiSelecting)

        h.script.add("!b", textEvent(id: "$b1", room: "!b", at: 1, body: "Hello"))
        try await h.open("!b")
        XCTAssertEqual(chat.selectedMessageIDs, [], "nothing stays selected from the other chat")
        XCTAssertNil(chat.rangeAnchorID)
        XCTAssertFalse(chat.isMultiSelecting)
    }

    func testMessagesArrivingWhileSeveralAreSelectedLeaveTheSelectionAlone() async throws {
        let (h, _, _) = try await start()
        let chat = h.conversation
        chat.selectedMessageID = "$3"
        _ = chat.extendSelectionToOlder()
        XCTAssertEqual(chat.selectedMessageIDs, ["$2", "$3"])

        h.script.add("!a", textEvent(id: "$5", room: "!a", at: 5, body: "Five"))
        chat.refresh()
        try await waitUntil { h.messageIDs(chat.items).contains("$5") }
        XCTAssertEqual(chat.selectedMessageIDs, ["$2", "$3"], "the new message is not pulled in")
        XCTAssertTrue(chat.isMultiSelecting)

        // Shift+↓ then walks toward it, one at a time, without skipping.
        XCTAssertTrue(chat.extendSelectionToNewer())
        XCTAssertEqual(chat.selectedMessageIDs, ["$3"])
        XCTAssertTrue(chat.extendSelectionToNewer())
        XCTAssertTrue(chat.extendSelectionToNewer())
        XCTAssertEqual(chat.selectedMessageIDs, ["$3", "$4", "$5"])
    }

    // MARK: - Copy, Forward, Delete

    func testCopyWritesEverySelectedMessageInChatOrder() async throws {
        let (h, actions, pasteboard) = try await start()
        h.conversation.selectedMessageID = "$3"
        _ = h.conversation.extendSelectionToOlder()
        _ = h.conversation.extendSelectionToOlder()

        XCTAssertTrue(actions.copySelectedMessages())
        XCTAssertEqual(pasteboard.strings.last, "One\nTwo\nThree")
    }

    func testCommandCCopiesAllSelectedMessagesNotJustTheLastOne() async throws {
        let (h, actions, pasteboard) = try await start()
        h.conversation.selectedMessageID = "$4"
        _ = h.conversation.extendSelectionToOlder()

        let choice = await actions.copySelected(responderCanCopy: false, inConversation: true, focus: MessageFocus())
        XCTAssertEqual(choice, .message(id: "$3", source: .chat))
        XCTAssertEqual(pasteboard.strings.last, "Three\nFour")
    }

    func testForwardAsksForTheSelectedMessagesAndSendsEachToEachChat() async throws {
        let (h, actions, _) = try await start()
        h.conversation.selectedMessageID = "$3"
        _ = h.conversation.extendSelectionToOlder()

        actions.forwardSelectedMessages()
        XCTAssertEqual(actions.request, .forwardMany(messageIDs: ["$2", "$3"]))

        await actions.forward(["$2", "$3"], to: ["!b", "!c"])
        XCTAssertEqual(dicts(h.server.receivedParams("message.forward")),
                       dicts([["event_id": "$2", "room_ids": ["!b", "!c"]],
                              ["event_id": "$3", "room_ids": ["!b", "!c"]]]),
                       "oldest first, so they arrive in order")
        XCTAssertNil(actions.request)
        XCTAssertNil(h.conversation.selectedMessageID, "done: the selection ends")
    }

    func testDeleteAsksOnceForAllSelectedMessagesThenDeletesEach() async throws {
        let (h, actions, _) = try await start()
        h.conversation.selectedMessageID = "$3"
        _ = h.conversation.extendSelectionToOlder()
        _ = h.conversation.extendSelectionToOlder()

        actions.requestDeleteSelectedMessages()
        guard case let .confirmDeleteMany(ids, prompt)? = actions.request else {
            return XCTFail("a question first, not a deletion: \(String(describing: actions.request))")
        }
        XCTAssertEqual(ids, ["$1", "$2", "$3"])
        XCTAssertTrue(prompt.contains("3 messages"), prompt)
        XCTAssertEqual(h.server.receivedParams("message.deleteForMe").count, 0, "nothing goes before the yes")

        await actions.confirm()
        XCTAssertEqual(dicts(h.server.receivedParams("message.deleteForMe")),
                       dicts([["event_id": "$1"], ["event_id": "$2"], ["event_id": "$3"]]))
        XCTAssertNil(h.conversation.selectedMessageID)
    }

    // MARK: - The hotkeys

    func testTheNewHotkeysAreInTheRegistryWithBeepersIDsAndKeys() {
        let expected: [(id: String, chord: KeyChord)] = [
            ("Multi Select Previous Message", KeyChord(key: "up", shift: true)),
            ("Multi Select Next Message", KeyChord(key: "down", shift: true)),
            ("Select First 9 Commands Modifier", KeyChord(key: "", command: true)),
            ("Show Unread Threads", KeyChord(key: "u", command: true, option: true)),
            ("Reload App", KeyChord(key: "r", command: true, shift: true, option: true)),
            ("Send Feedback", KeyChord(key: "/", command: true, option: true)),
        ]
        let defaults = scratchDefaults()
        let registry = HotkeyRegistry(defaults: defaults)
        for (id, chord) in expected {
            XCTAssertEqual(registry.definition(for: id)?.id, id)
            XCTAssertEqual(registry.chords(for: id), [chord], id)
        }
        XCTAssertEqual(KeyChord(key: "u", command: true, option: true).symbols, "⌘⌥U")
        XCTAssertEqual(KeyChord(key: "r", command: true, shift: true, option: true).symbols, "⌘⌥⇧R")
        XCTAssertTrue(registry.activeConflicts().isEmpty,
                      "⌘ is the spaces' modifier and the command bar's, in different places: not a clash")
    }

    func testTheNewHotkeysCanBeRebound() {
        let registry = HotkeyRegistry(defaults: scratchDefaults())
        XCTAssertEqual(registry.record(KeyChord(key: "up", shift: true, option: true), for: HotkeyID.multiSelectPrevious).isSuccess, true)
        XCTAssertEqual(registry.chords(for: HotkeyID.multiSelectPrevious), [KeyChord(key: "up", shift: true, option: true)])
        XCTAssertEqual(registry.record(KeyChord(key: "", control: true), for: HotkeyID.selectFirstNineCommands).isSuccess, true,
                       "a modifier alone is accepted for the command bar's number keys")
        XCTAssertEqual(registry.record(KeyChord(key: "g", command: true, option: true), for: HotkeyID.reloadApp).isSuccess, true)
        XCTAssertTrue(HotkeyRegistry.isModifierOnlyDefinition(HotkeyID.selectFirstNineCommands))
        registry.setEnabled(false, for: HotkeyID.sendFeedback)
        XCTAssertEqual(registry.chords(for: HotkeyID.sendFeedback), [])
    }

    func testDispatcherRoutesMultiSelectAndKnowsWhichChordIsWhich() async throws {
        let (h, _, _) = try await start()
        let dispatcher = makeDispatcher(h)
        XCTAssertEqual(dispatcher.multiSelectStep(for: KeyChord(key: "up", shift: true)), -1)
        XCTAssertEqual(dispatcher.multiSelectStep(for: KeyChord(key: "down", shift: true)), 1)
        XCTAssertNil(dispatcher.multiSelectStep(for: KeyChord(key: "up")), "↑ alone is not it")
        XCTAssertNil(dispatcher.multiSelectStep(for: KeyChord(key: "up", shift: true, option: true)))

        XCTAssertTrue(dispatcher.perform(HotkeyID.multiSelectPrevious))
        XCTAssertTrue(dispatcher.perform(HotkeyID.multiSelectPrevious))
        XCTAssertEqual(h.conversation.selectedMessageIDs, ["$3", "$4"])
        XCTAssertTrue(dispatcher.perform(HotkeyID.multiSelectNext))
        XCTAssertEqual(h.conversation.selectedMessageIDs, ["$4"])

        // Rebinding moves the key: the old chord is no longer the step.
        dispatcher.hotkeys.record(KeyChord(key: "up", shift: true, option: true), for: HotkeyID.multiSelectPrevious)
        XCTAssertNil(dispatcher.multiSelectStep(for: KeyChord(key: "up", shift: true)))
        XCTAssertEqual(dispatcher.multiSelectStep(for: KeyChord(key: "up", shift: true, option: true)), -1)
        dispatcher.hotkeys.setEnabled(false, for: HotkeyID.multiSelectNext)
        XCTAssertNil(dispatcher.multiSelectStep(for: KeyChord(key: "down", shift: true)), "off means off")
    }

    func testReloadAppAndSendFeedbackAreDispatchedAndShowUnreadThreadsNeedsThreads() async throws {
        let (h, _, _) = try await start()
        let dispatcher = makeDispatcher(h)
        var reloads = 0
        dispatcher.onReloadApp = { reloads += 1 }

        XCTAssertTrue(dispatcher.perform(HotkeyID.reloadApp))
        XCTAssertEqual(reloads, 1)
        XCTAssertEqual(dispatcher.reloadAppInvocationCount, 1)

        XCTAssertTrue(dispatcher.perform(HotkeyID.sendFeedback))
        XCTAssertEqual(dispatcher.menuCoordinator.activeSettingsSection, .sendFeedback)
        XCTAssertEqual(dispatcher.menuCoordinator.settingsNavigation.problemReportKind, .feedback)
        XCTAssertTrue(dispatcher.menuCoordinator.settingsNavigation.isPresentingProblemReport)

        XCTAssertFalse(dispatcher.canPerform(HotkeyID.showUnreadThreads), "no thread has unread replies")
        XCTAssertFalse(dispatcher.perform(HotkeyID.showUnreadThreads))
        h.conversation.setUnreadThreadsForTesting([
            UnreadThread(rootID: "$3", unread: 1, firstUnreadID: "$3"),
        ])
        XCTAssertTrue(dispatcher.canPerform(HotkeyID.showUnreadThreads))
        XCTAssertTrue(dispatcher.perform(HotkeyID.showUnreadThreads))
        XCTAssertEqual(h.conversation.thread.rootID, "$3", "the thread with unread replies opens")
    }

    func testReportAProblemSheetOpensAsFeedbackPrefilledAndBackAgain() {
        let model = ProblemReportModel()
        model.begin(kind: .feedback)
        XCTAssertEqual(model.kind, .feedback)
        XCTAssertEqual(model.descriptionText, ProblemReportKind.feedbackPrefill)
        XCTAssertTrue(model.descriptionText.hasPrefix("Feedback:"))

        model.descriptionText = "Feedback: the new key is great"
        model.begin(kind: .feedback)
        XCTAssertEqual(model.descriptionText, "Feedback: the new key is great", "what was typed is kept")

        model.descriptionText = ProblemReportKind.feedbackPrefill
        model.begin(kind: .problem)
        XCTAssertEqual(model.kind, .problem)
        XCTAssertEqual(model.descriptionText, "", "an untouched prefill goes when it is a problem again")

        model.descriptionText = "It crashed"
        model.begin(kind: .problem)
        XCTAssertEqual(model.descriptionText, "It crashed")
    }

    func testClosingTheSheetMakesTheNextOneAProblemReportAgain() {
        let navigation = SettingsNavigationModel()
        navigation.problemReportKind = .feedback
        navigation.isPresentingProblemReport = true
        navigation.isPresentingProblemReport = false
        XCTAssertEqual(navigation.problemReportKind, .problem)
    }

    func testReloadAppReadsEverythingAgainWithoutRestartingTheProcess() async throws {
        let (h, _, _) = try await start()
        var reads = 0
        h.app.onConnect { _ in reads += 1 }
        let before = h.count("accounts.list")

        await h.app.reloadApp()
        XCTAssertEqual(reads, 1, "every on-connect hook ran again")
        XCTAssertGreaterThan(h.count("accounts.list"), before, "the accounts were read again")
        XCTAssertNotNil(h.app.client, "the connection stayed up")
    }

    // MARK: - Helpers

    private func scratchDefaults() -> UserDefaults {
        let name = "KeyboardSelectionTests.\(UUID().uuidString)"
        suites.append(name)
        return ScratchDefaults.suite(named: name)!
    }

    private func makeDispatcher(_ h: ConversationHarness) -> HotkeyDispatcher {
        let defaults = scratchDefaults()
        let inbox = InboxModel(appModel: h.app, preferences: InboxPreferences(defaults: defaults))
        let spaces = SpacesModel(appModel: h.app, inbox: inbox)
        let search = SearchModel(appModel: h.app, recents: RecentSearches(defaults: defaults), open: { _ in })
        let lifecycle = SystemLifecycleModel(
            defaults: defaults,
            loginItem: FakeLoginItemService(currentStatus: .notRegistered),
            biometrics: FakeBiometricAuthService(available: true, result: .success(true)))
        let messageActions = MessageActionsModel(conversation: h.conversation, appModel: h.app,
                                                 preferences: h.preferences, pasteboard: FakePasteboard())
        return HotkeyDispatcher(
            inbox: inbox, spaces: spaces, conversation: h.conversation, messageActions: messageActions,
            search: search, lifecycle: lifecycle,
            menuCoordinator: AppMenuCoordinator(inbox: inbox, lifecycle: lifecycle),
            hotkeys: HotkeyRegistry(defaults: defaults, isAppLocked: { lifecycle.isLocked }))
    }
}

private extension Result where Failure == HotkeyConflictError {
    var isSuccess: Bool {
        if case .success = self { true } else { false }
    }
}
