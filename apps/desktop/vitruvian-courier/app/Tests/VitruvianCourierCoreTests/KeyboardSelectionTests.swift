// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import MacTestSupport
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

    // MARK: - Some of the selected messages can't take the action

    /// Chat !a with five messages in a row where two ($2, $4: mine, not sent) offer neither Forward nor Delete.
    private func startMixed() async throws -> (ConversationHarness, MessageActionsModel, Toasts) {
        let h = try await startConversation(
            ["!a": [textEvent(id: "$1", room: "!a", at: 1, body: "One"),
                    textEvent(id: "$2", room: "!a", at: 2, body: "Two", mine: true, status: "failed", reason: "no"),
                    textEvent(id: "$3", room: "!a", at: 3, body: "Three"),
                    textEvent(id: "$4", room: "!a", at: 4, body: "Four", mine: true, status: "failed", reason: "no"),
                    textEvent(id: "$5", room: "!a", at: 5, body: "Five")]],
            features: ["!a": featuresJSON()],
            rows: ["!a": chatRow("!a", name: "Ann")])
        harnesses.append(h)
        h.script.rooms = [room("!b", ts: 1, name: "Chat B")]
        try await h.open("!a")
        let actions = MessageActionsModel(conversation: h.conversation, appModel: h.app, preferences: h.preferences,
                                          pasteboard: FakePasteboard())
        let toasts = Toasts()
        actions.onToast = { toasts.all.append($0) }
        h.conversation.selectedMessageID = "$5"
        for _ in 0 ..< 4 { _ = h.conversation.extendSelectionToOlder() }
        XCTAssertEqual(h.conversation.selectedMessageIDs, ["$1", "$2", "$3", "$4", "$5"])
        return (h, actions, toasts)
    }

    @MainActor final class Toasts { var all: [String] = [] }

    func testDeleteSaysHowManyCanBeDeletedAndTheCountsAgree() async throws {
        let (h, actions, _) = try await startMixed()
        XCTAssertEqual(actions.selectedMessageIDs().count, 5, "the bar says 5")
        XCTAssertEqual(actions.selectedMessageIDs(offering: .deleteForMe), ["$1", "$3", "$5"])

        actions.requestDeleteSelectedMessages()
        guard case let .confirmDeleteMany(ids, prompt)? = actions.request else {
            return XCTFail("a question first: \(String(describing: actions.request))")
        }
        XCTAssertEqual(ids, ["$1", "$3", "$5"])
        XCTAssertEqual(prompt, "Delete 3 of 5 messages from this Mac? 2 can’t be deleted.",
                       "the prompt names both counts and the ones left out")

        await actions.confirm()
        XCTAssertEqual(dicts(h.server.receivedParams("message.deleteForMe")),
                       dicts([["event_id": "$1"], ["event_id": "$3"], ["event_id": "$5"]]), "only those that can go")
    }

    func testDeletePromptWordingForEveryMix() {
        XCTAssertEqual(MessageActionsModel.deletePrompt(eligible: 1, total: 1, reachesPhone: false),
                       "Delete this message from this Mac?")
        XCTAssertEqual(MessageActionsModel.deletePrompt(eligible: 1, total: 1, reachesPhone: true),
                       "Delete this message from this Mac and your phone?")
        XCTAssertEqual(MessageActionsModel.deletePrompt(eligible: 4, total: 4, reachesPhone: false),
                       "Delete 4 messages from this Mac?", "all of them: no mention of the rest")
        XCTAssertEqual(MessageActionsModel.deletePrompt(eligible: 3, total: 5, reachesPhone: true),
                       "Delete 3 of 5 messages from this Mac and your phone? 2 can’t be deleted.")
        XCTAssertEqual(MessageActionsModel.deletePrompt(eligible: 2, total: 3, reachesPhone: false),
                       "Delete 2 of 3 messages from this Mac? 1 can’t be deleted.")
        XCTAssertEqual(MessageActionsModel.deletePrompt(eligible: 1, total: 3, reachesPhone: false),
                       "Delete 1 of 3 messages from this Mac? 2 can’t be deleted.",
                       "one that can go among several is still a question about 1 of 3")
    }

    func testOneDeletableAmongSeveralStillAsksAboutOneOfN() async throws {
        let (h, actions, _) = try await startMixed()
        h.conversation.selectedMessageID = "$2"
        _ = h.conversation.extendSelectionToOlder()
        XCTAssertEqual(h.conversation.selectedMessageIDs, ["$1", "$2"])
        actions.requestDeleteSelectedMessages()
        XCTAssertEqual(actions.request, .confirm(.deleteForMe, messageID: "$1",
                                                  prompt: "Delete 1 of 2 messages from this Mac? 1 can’t be deleted."))
    }

    func testForwardSaysHowManyCanBeForwardedAndNothingToDoIsToldToo() async throws {
        let (h, actions, toasts) = try await startMixed()
        actions.forwardSelectedMessages()
        XCTAssertEqual(actions.request, .forwardMany(messageIDs: ["$1", "$3", "$5"]))
        XCTAssertEqual(toasts.all.last, "Forwarding 3 of 5 messages. 2 can’t be forwarded.")

        actions.dismissRequest()
        toasts.all = []
        h.conversation.selectedMessageID = "$2"
        h.conversation.extendSelection(to: "$4")
        XCTAssertEqual(h.conversation.selectedMessageIDs, ["$2", "$3", "$4"])
        actions.forwardSelectedMessages()
        XCTAssertEqual(actions.request, .forward(messageID: "$3"))
        XCTAssertEqual(toasts.all.last, "Forwarding 1 of 3 messages. 2 can’t be forwarded.")

        actions.dismissRequest()
        h.conversation.selectedMessageID = "$2"
        // $2 alone is one message that cannot go: the old toast, no picker.
        toasts.all = []
        actions.forwardSelectedMessages()
        XCTAssertNil(actions.request)
        XCTAssertEqual(toasts.all, ["Select messages that can be forwarded"])
    }

    // MARK: - An anchor that goes

    func testAnAnchorThatIsDeletedLeavesTheMovingEndAsTheSelection() async throws {
        let (h, actions, _) = try await start()
        let chat = h.conversation
        chat.selectedMessageID = "$4"
        _ = chat.extendSelectionToOlder()
        _ = chat.extendSelectionToOlder()
        XCTAssertEqual(chat.selectedMessageIDs, ["$2", "$3", "$4"])
        XCTAssertEqual(chat.rangeAnchorID, "$4")

        await actions.perform(.deleteForMe, on: "$4")
        await actions.confirm()
        try await waitUntil { h.message("$4") == nil }

        XCTAssertEqual(chat.selectedMessageID, "$2", "the moving end stays")
        XCTAssertEqual(chat.rangeAnchorID, "$2", "the anchor that went is reset to it")
        XCTAssertEqual(chat.selectedMessageIDs, ["$2"])
        XCTAssertFalse(chat.isMultiSelecting)
        // And Shift+↑ goes on from there, not from a message that is not there.
        XCTAssertTrue(chat.extendSelectionToOlder())
        XCTAssertEqual(chat.selectedMessageIDs, ["$1", "$2"])
    }

    func testTheRulesDropAnAnchorThatIsNotThere() {
        let ids = ["a", "b", "c"]
        XCTAssertEqual(MessageRangeSelection.anchorAfterPruning(focus: "b", anchor: "z", in: ids), "b")
        XCTAssertNil(MessageRangeSelection.anchorAfterPruning(focus: "b", anchor: "c", in: ids))
        XCTAssertNil(MessageRangeSelection.anchorAfterPruning(focus: "b", anchor: nil, in: ids))
        XCTAssertEqual(MessageRangeSelection.selected(focus: "b", anchor: "z", in: ids), ["b"],
                       "a stale anchor never makes a run")
    }

    // MARK: - The thread pane

    /// Chat !a with a thread root and three replies ($t1 Ann's, $t2 and $t3 mine), all open in the thread pane.
    private func startPane() async throws -> (ConversationHarness, MessageActionsModel, MessageFocus, Toasts) {
        let h = try await startConversation(
            ["!a": [threadRoot(id: "$r", room: "!a", at: 1, replies: 3),
                    threadReply(id: "$t1", root: "$r", room: "!a", at: 2, body: "Reply one"),
                    threadReply(id: "$t2", root: "$r", room: "!a", at: 3, body: "Reply two", mine: true),
                    threadReply(id: "$t3", root: "$r", room: "!a", at: 4, body: "Reply three", mine: true)]],
            features: ["!a": featuresJSON(replyIsThread: true)],
            rows: ["!a": chatRow("!a", name: "Team", network: "slack", direct: false)])
        harnesses.append(h)
        h.script.rooms = [room("!b", ts: 1, name: "Chat B")]
        try await h.open("!a")
        let pasteboard = FakePasteboard()
        let actions = MessageActionsModel(conversation: h.conversation, appModel: h.app, preferences: h.preferences,
                                          pasteboard: pasteboard)
        let focus = MessageFocus()
        actions.focus = focus
        let toasts = Toasts()
        actions.onToast = { toasts.all.append($0) }
        h.conversation.openThread("$r")
        try await waitUntil { h.conversation.thread.message("$t3") != nil }
        paneBoards[ObjectIdentifier(actions)] = pasteboard
        return (h, actions, focus, toasts)
    }

    private var paneBoards: [ObjectIdentifier: FakePasteboard] = [:]

    func testShiftArrowsSelectInThePaneByTheSameRulesAsInTheChat() async throws {
        let (h, _, focus, _) = try await startPane()
        let ids = h.conversation.thread.messageIDs
        XCTAssertEqual(ids.suffix(3), ["$t1", "$t2", "$t3"])

        XCTAssertFalse(focus.extendPaneSelection(by: 1, in: ids), "↓ with nothing selected is not used")
        XCTAssertTrue(focus.extendPaneSelection(by: -1, in: ids))
        XCTAssertEqual(focus.paneSelectedIDs(in: ids), ["$t3"], "the newest first")
        XCTAssertFalse(focus.isMultiSelectingInPane(in: ids))
        XCTAssertTrue(focus.extendPaneSelection(by: -1, in: ids))
        XCTAssertTrue(focus.extendPaneSelection(by: -1, in: ids))
        XCTAssertEqual(focus.paneSelectedIDs(in: ids), ["$t1", "$t2", "$t3"])
        XCTAssertTrue(focus.isMultiSelectingInPane(in: ids))
        XCTAssertEqual(focus.paneRangeAnchorID, "$t3")
        XCTAssertTrue(focus.extendPaneSelection(by: 1, in: ids))
        XCTAssertEqual(focus.paneSelectedIDs(in: ids), ["$t2", "$t3"], "Shift+↓ takes one back out")

        focus.extendPaneSelection(to: "$t1", in: ids)
        XCTAssertEqual(focus.paneSelectedIDs(in: ids), ["$t1", "$t2", "$t3"], "Shift-click, from the same anchor")
    }

    func testClickingOrEscapeEndsThePaneSelectionAndGoneRepliesAreLetGoOf() async throws {
        let (h, _, focus, _) = try await startPane()
        let ids = h.conversation.thread.messageIDs
        focus.paneSelection = "$t3"
        _ = focus.extendPaneSelection(by: -1, in: ids)
        XCTAssertEqual(focus.paneSelectedIDs(in: ids), ["$t2", "$t3"])

        focus.paneSelection = "$t1"
        XCTAssertEqual(focus.paneSelectedIDs(in: ids), ["$t1"], "a click on one message is one message")
        XCTAssertNil(focus.paneRangeAnchorID)

        focus.paneSelection = "$t3"
        _ = focus.extendPaneSelection(by: -1, in: ids)
        _ = focus.extendPaneSelection(by: -1, in: ids)
        focus.prunePaneSelection(in: ids.filter { $0 != "$t3" })
        XCTAssertEqual(focus.paneSelection, "$t1", "the moving end stays")
        XCTAssertEqual(focus.paneRangeAnchorID, "$t1", "an anchor that went is reset to it")
        XCTAssertEqual(focus.paneSelectedIDs(in: ids.filter { $0 != "$t3" }), ["$t1"])

        focus.prunePaneSelection(in: ["$r"])
        XCTAssertNil(focus.paneSelection, "a selected reply that went ends the selection")

        focus.paneSelection = "$t3"
        _ = focus.extendPaneSelection(by: -1, in: ids)
        focus.paneSelection = nil
        XCTAssertEqual(focus.paneSelectedIDs(in: ids), [])
        XCTAssertNil(focus.paneRangeAnchorID, "Esc clears the whole selection")
    }

    func testTheDispatcherSendsShiftArrowsToThePaneWhileItHasTheKeyboard() async throws {
        let (h, _, _, _) = try await startPane()
        let dispatcher = makeDispatcher(h)
        let chat = h.conversation
        let focus = dispatcher.focus
        focus.inPane = true
        XCTAssertTrue(dispatcher.perform(HotkeyID.multiSelectPrevious))
        XCTAssertTrue(dispatcher.perform(HotkeyID.multiSelectPrevious))
        XCTAssertEqual(focus.paneSelectedIDs(in: chat.thread.messageIDs), ["$t2", "$t3"])
        XCTAssertNil(chat.selectedMessageID, "the chat's own selection is not touched")

        focus.inPane = false
        XCTAssertTrue(dispatcher.perform(HotkeyID.multiSelectPrevious))
        XCTAssertEqual(chat.selectedMessageIDs.count, 1, "with the keyboard in the chat, the chat takes it")
        XCTAssertEqual(focus.paneSelectedIDs(in: chat.thread.messageIDs), ["$t2", "$t3"], "and the pane's stays")
    }

    func testThePaneBarCopiesForwardsAndDeletesTheSelectedReplies() async throws {
        let (h, actions, focus, toasts) = try await startPane()
        let ids = h.conversation.thread.messageIDs
        focus.paneSelection = "$t3"
        _ = focus.extendPaneSelection(by: -1, in: ids)
        _ = focus.extendPaneSelection(by: -1, in: ids)
        XCTAssertEqual(actions.selectedMessageIDs(from: .thread), ["$t1", "$t2", "$t3"])
        XCTAssertEqual(actions.selectedMessageIDs(from: .chat), [], "the chat has nothing selected")

        XCTAssertTrue(actions.copySelectedMessages(from: .thread))
        let board = try XCTUnwrap(paneBoards[ObjectIdentifier(actions)])
        XCTAssertEqual(board.strings.last, "Reply one\nReply two\nReply three")

        actions.forwardSelectedMessages(from: .thread)
        XCTAssertEqual(actions.request, .forwardMany(messageIDs: ["$t1", "$t2", "$t3"]))
        await actions.forward(["$t1", "$t2", "$t3"], to: ["!b"])
        XCTAssertEqual(dicts(h.server.receivedParams("message.forward")).count, 3)
        XCTAssertNil(focus.paneSelection, "forwarded: the pane's selection ends")

        focus.paneSelection = "$t2"
        _ = focus.extendPaneSelection(by: -1, in: ids)
        actions.requestDeleteSelectedMessages(from: .thread)
        guard case let .confirmDeleteMany(deleting, prompt)? = actions.request else {
            return XCTFail("a question first: \(String(describing: actions.request))")
        }
        XCTAssertEqual(deleting, ["$t1", "$t2"])
        XCTAssertEqual(prompt, "Delete 2 messages from this Mac?")
        await actions.confirm()
        XCTAssertEqual(dicts(h.server.receivedParams("message.deleteForMe")), dicts([["event_id": "$t1"], ["event_id": "$t2"]]))
        XCTAssertNil(focus.paneSelection)
        XCTAssertTrue(toasts.all.contains { $0.hasPrefix("Forwarded 3 messages") })
    }

    func testOpeningAnotherChatEndsThePaneSelection() async throws {
        let (h, _, focus, _) = try await startPane()
        let chat = h.conversation
        focus.paneSelection = "$t3"
        _ = focus.extendPaneSelection(by: -1, in: chat.thread.messageIDs)
        XCTAssertEqual(focus.paneSelectedIDs(in: chat.thread.messageIDs), ["$t2", "$t3"])

        h.script.add("!b", textEvent(id: "$b1", room: "!b", at: 1, body: "Hello"))
        try await h.open("!b")
        XCTAssertNil(chat.thread.rootID, "the thread closed with the chat")
        XCTAssertNil(focus.paneSelection, "and its selection with it, in the model, whether or not the pane is on screen")
        XCTAssertNil(focus.paneRangeAnchorID)
        try await h.open("!a")
        chat.openThread("$r")
        try await waitUntil { chat.thread.message("$t3") != nil }
        XCTAssertEqual(focus.paneSelectedIDs(in: chat.thread.messageIDs), [], "nothing stays selected from before")
    }

    func testClosingTheThreadOrOpeningAnotherEndsThePaneSelection() async throws {
        let (h, _, focus, _) = try await startPane()
        let chat = h.conversation
        focus.paneSelection = "$t3"
        _ = focus.extendPaneSelection(by: -1, in: chat.thread.messageIDs)
        chat.thread.close()
        XCTAssertNil(focus.paneSelection)
        XCTAssertNil(focus.paneRangeAnchorID)

        chat.openThread("$r")
        try await waitUntil { chat.thread.message("$t3") != nil }
        focus.paneSelection = "$t2"
        chat.thread.open("$t1", in: "!a")
        XCTAssertNil(focus.paneSelection, "another thread opening lets go of the old one's selection")
    }

    func testCommandCAndForwardKeyActOnTheWholePaneSelection() async throws {
        let (h, actions, focus, _) = try await startPane()
        let ids = h.conversation.thread.messageIDs
        focus.inPane = true
        focus.paneSelection = "$t3"
        _ = focus.extendPaneSelection(by: -1, in: ids)
        let choice = await actions.copySelected(responderCanCopy: false, inConversation: true, focus: focus)
        XCTAssertEqual(choice, .message(id: "$t2", source: .thread))
        let board = try XCTUnwrap(paneBoards[ObjectIdentifier(actions)])
        XCTAssertEqual(board.strings.last, "Reply two\nReply three")

        actions.forwardSelected()
        XCTAssertEqual(actions.request, .forwardMany(messageIDs: ["$t2", "$t3"]))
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

    /// Reload App (⌘⇧⌥R) with the engine backing off after a crash starts the engine again at once, instead of waiting
    /// out the back-off; with it up it only reads everything again. It is the engine that is restarted, never the app.
    func testReloadAppRestartsAnEngineThatIsBackingOffAndOnlyThatOne() async throws {
        let server = try TestEngineServer(handler: TestEngineServer.standard)
        defer { server.stop() }
        let launcher = FakeLauncher { index, process in
            if index == 0 { process.exit(1) } else { process.printReady(socket: server.path) }
        }
        let supervisor = EngineSupervisor(
            enginePath: "/Applications/Vitruvian Courier.app/Contents/Helpers/vitruvian-courier-engine",
            dataDir: URL(fileURLWithPath: "/tmp/vitruvian-courier-test-data"), environment: [:], launcher: launcher,
            credentials: InMemoryCredentialStore(), clientName: "Vitruvian Courier/test",
            timing: EngineSupervisor.Timing(
                readyTimeout: 10, stopGrace: 2, sleep: { _ in try await Task.sleep(nanoseconds: 60_000_000_000) }))
        let app = AppModel(supervisor: supervisor)
        var reads = 0
        app.onConnect { _ in reads += 1 }
        app.start()
        try await waitUntil { app.engineState == .reconnecting(attempt: 1) }
        XCTAssertEqual(launcher.count, 1, "backing off for a minute: no second engine yet")
        XCTAssertNil(app.client)

        await app.reloadApp()
        try await waitUntil { launcher.count == 2 && app.engineState == .connected }
        XCTAssertEqual(launcher.count, 2, "one new engine, started at once")
        try await waitUntil { reads == 1 }

        // Up: it reads everything again and starts nothing.
        await app.reloadApp()
        XCTAssertEqual(launcher.count, 2, "an engine that is up is not restarted")
        XCTAssertEqual(reads, 2, "every on-connect hook ran again")
        XCTAssertEqual(app.engineState, .connected)

        supervisor.stop()
        await supervisor.waitUntilStopped()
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
        let dispatcher = HotkeyDispatcher(
            inbox: inbox, spaces: spaces, conversation: h.conversation, messageActions: messageActions,
            search: search, lifecycle: lifecycle,
            menuCoordinator: AppMenuCoordinator(inbox: inbox, lifecycle: lifecycle),
            hotkeys: HotkeyRegistry(defaults: defaults, isAppLocked: { lifecycle.isLocked }))
        messageActions.focus = dispatcher.focus
        return dispatcher
    }
}

private extension Result where Failure == HotkeyConflictError {
    var isSuccess: Bool {
        if case .success = self { true } else { false }
    }
}
