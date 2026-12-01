// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Reopening the last chat, a chat's own name and photo, Message yourself, and account nicknames.
@MainActor
final class ChatsAndAccountsTests: XCTestCase {
    private var harnesses: [InboxHarness] = []
    private var conversations: [ConversationHarness] = []
    private let defaults = TestDefaults()

    override func tearDown() async throws {
        AccountNicknameStore.useSharedStoreForTesting(nil)
        for harness in harnesses {
            await harness.app.stop()
            harness.cleanUp()
        }
        harnesses = []
        for harness in conversations { await harness.stop() }
        conversations = []
        defaults.remove()
    }

    private func start(rooms: [[String: Any]] = [], accounts: [[String: Any]] = [account("whatsapp", "CONNECTED")],
                       lastOpenChat: String?? = .none) async throws -> InboxHarness {
        let h = try await startInbox(rooms: rooms, accounts: accounts, autoRelease: true, lastOpenChat: lastOpenChat)
        harnesses.append(h)
        return h
    }

    // MARK: - Reopen the last chat

    func testTheLastOpenChatIsKeptPerWindowKey() {
        let main = LastOpenChatStore(defaults: defaults.defaults)
        let other = LastOpenChatStore(defaults: defaults.defaults, window: "second")
        XCTAssertNil(main.load())
        main.save("!a")
        other.save("!b")
        XCTAssertEqual(main.load(), "!a")
        XCTAssertEqual(other.load(), "!b")
        main.save(nil)
        XCTAssertNil(main.load(), "a window with no chat open keeps none")
        XCTAssertEqual(other.load(), "!b")
        XCTAssertEqual(LastOpenChatStore(defaults: defaults.defaults, window: "second").load(), "!b", "kept across launches")
    }

    func testTheChatOpenAtTheLastQuitOpensAgain() async throws {
        let h = try await start(rooms: [room("!a", ts: 300), room("!b", ts: 200), room("!c", ts: 100)],
                                lastOpenChat: .some("!b"))
        try await waitUntil { h.app.selectedRoomID == "!b" }
        XCTAssertEqual(h.inbox.selectedRoomID, "!b")
    }

    func testAChatOutsideTheFirstPageOpensAgainToo() async throws {
        let h = try await start(rooms: manyRooms(250), lastOpenChat: .some("!r249"))
        try await waitUntil { h.app.selectedRoomID == "!r249" }
    }

    func testAChatThatIsGoneIsForgottenAndTheInboxShows() async throws {
        let h = try await start(rooms: [room("!a", ts: 300)], lastOpenChat: .some("!gone"))
        let store = LastOpenChatStore(defaults: h.store.defaults)
        try await waitUntil { store.load() == nil }
        XCTAssertNil(h.app.selectedRoomID, "no chat opens; the inbox shows as before")
    }

    func testNothingOpensWhenNoChatWasOpen() async throws {
        let h = try await start(rooms: [room("!a", ts: 300)], lastOpenChat: .some(nil))
        XCTAssertNil(h.app.selectedRoomID)
    }

    func testTheChatOpenedIsRememberedForTheNextLaunch() async throws {
        let h = try await start(rooms: [room("!a", ts: 300), room("!b", ts: 200)], lastOpenChat: .some(nil))
        let store = LastOpenChatStore(defaults: h.store.defaults)
        h.inbox.select("!b")
        XCTAssertEqual(store.load(), "!b")
        h.inbox.select("!a")
        XCTAssertEqual(store.load(), "!a")
        h.inbox.select(nil)
        XCTAssertNil(store.load(), "closing the chat leaves the inbox for next time")
    }

    func testStartingWithNoChatDoesNotWipeTheChatToReopen() async throws {
        // The app starts with nothing selected; that must not be remembered before the last chat is looked for.
        let h = try await start(rooms: [room("!a", ts: 300)], lastOpenChat: .some("!a"))
        try await waitUntil { h.app.selectedRoomID == "!a" }
        XCTAssertEqual(LastOpenChatStore(defaults: h.store.defaults).load(), "!a")
    }

    func testATransientErrorDoesNotMakeTheLastChatForgotten() async throws {
        let h = try await startInbox(rooms: manyRooms(250), autoRelease: true, lastOpenChat: .some("!r249"),
                                     failRoomLookups: true)
        harnesses.append(h)
        let store = LastOpenChatStore(defaults: h.store.defaults)
        try await waitUntil { !h.inbox.isRestoringLastChat }
        XCTAssertNil(h.app.selectedRoomID, "the inbox shows meanwhile, no chat jumps open")
        XCTAssertEqual(store.load(), "!r249", "an error is not the engine saying the chat is gone")

        // The next load of the list asks once more, and the chat opens.
        h.script.failRoomLookups = false
        h.server.notify(["kind": "room"])
        try await waitUntil { h.app.selectedRoomID == "!r249" }
        XCTAssertEqual(store.load(), "!r249")
    }

    func testTheLastChatIsGivenUpOnAfterTwoErrorsButNotForgotten() async throws {
        let h = try await startInbox(rooms: manyRooms(250), autoRelease: true, lastOpenChat: .some("!r249"),
                                     failRoomLookups: true)
        harnesses.append(h)
        let store = LastOpenChatStore(defaults: h.store.defaults)
        func lookups() -> Int { h.server.receivedParams("inbox.list").filter { $0["room_ids"] != nil }.count }
        try await waitUntil { lookups() >= 1 }
        h.server.notify(["kind": "room"])
        try await waitUntil { lookups() >= 2 }
        let asked = lookups()
        // The engine is well again, but the asking is over: once more was the allowance.
        h.script.failRoomLookups = false
        h.server.notify(["kind": "room"])
        try await waitUntil { h.count("inbox.list") > 0 && !h.inbox.isRestoringLastChat }
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(lookups(), asked)
        XCTAssertNil(h.app.selectedRoomID)
        XCTAssertEqual(store.load(), "!r249", "never forgotten for an error")
    }

    func testTheLoadingStateShowsWhileTheLastChatIsFound() async throws {
        let h = try await start(rooms: [room("!a", ts: 1)])
        let withChat = LastOpenChatStore(defaults: h.store.defaults)
        withChat.save("!a")
        XCTAssertTrue(InboxModel(appModel: h.app, preferences: h.preferences, lastOpenChat: withChat)
            .isRestoringLastChat, "no empty-state flash before the chat opens")
        withChat.save(nil)
        XCTAssertFalse(InboxModel(appModel: h.app, preferences: h.preferences, lastOpenChat: withChat)
            .isRestoringLastChat, "nothing to find: the inbox as before")
        XCTAssertFalse(InboxModel(appModel: h.app, preferences: h.preferences).isRestoringLastChat)
        XCTAssertFalse(h.inbox.isRestoringLastChat)
    }

    func testAChatOpenedByANotificationAtLaunchWinsAndIsRemembered() async throws {
        let opened = try await startInbox(rooms: [room("!a", ts: 300), room("!b", ts: 200)], autoRelease: true,
                                          lastOpenChat: .some("!b"), openBeforeLoad: "!a")
        harnesses.append(opened)
        XCTAssertEqual(opened.app.selectedRoomID, "!a", "the notification's chat, not the last session's")
        XCTAssertEqual(LastOpenChatStore(defaults: opened.store.defaults).load(), "!a", "and it is the last chat now")
    }

    func testTheLastChatOpensAfterUnlockWhenTheAppWasLockedAtLaunch() async throws {
        struct Biometric: BiometricAuthService {
            func canEvaluateBiometricsOrWatch() -> Bool { true }
            func authenticate(reason _: String) async throws -> Bool { true }
        }
        struct NoLoginItem: LoginItemService {
            func status() -> LoginItemRegistrationStatus { .notRegistered }
            func register() throws {}
            func unregister() throws {}
        }
        let lockSuite = TestDefaults()
        defer { lockSuite.remove(); AppLockGate.shared.resetForTesting() }
        let lifecycle = SystemLifecycleModel(defaults: lockSuite.defaults, loginItem: NoLoginItem(), biometrics: Biometric())
        lifecycle.lockNow()
        let h = try await startInbox(rooms: [room("!a", ts: 300), room("!b", ts: 200)], autoRelease: true,
                                     lastOpenChat: .some("!b"), lifecycle: lifecycle)
        harnesses.append(h)
        XCTAssertNil(h.app.selectedRoomID, "locked: nothing opens")
        XCTAssertEqual(LastOpenChatStore(defaults: h.store.defaults).load(), "!b", "and nothing is forgotten")
        let unlocked = await lifecycle.unlock()
        XCTAssertTrue(unlocked)
        try await waitUntil { h.app.selectedRoomID == "!b" }
    }

    func testAnInboxThatRemembersNothingOpensNothing() async throws {
        let h = try await start(rooms: [room("!a", ts: 300)])
        XCTAssertNil(h.app.selectedRoomID)
        h.inbox.select("!a")
        XCTAssertNil(LastOpenChatStore(defaults: h.store.defaults).load())
    }

    // MARK: - Rename and photo for me

    private func menuItems(_ row: InboxRow, features: ((InboxRow) -> ChatFeatures?)? = nil) -> [ChatMenuItem] {
        var context = ChatMenuContext(rows: [row])
        if let features { context.features = features }
        return ChatMenuPlan.sections(context).flatMap { $0 }
    }

    private func directRow(localName: String = "", localAvatarPath: String = "") -> InboxRow {
        var row = InboxRow(roomID: "!a", network: "whatsapp", name: localName.isEmpty ? "Sam" : localName,
                           avatarPath: "", isDirect: true, lastTS: 1, preview: "", previewKind: .text,
                           previewMine: false, unread: 0, muted: false)
        row.remoteName = "Sam"
        row.localName = localName
        row.localAvatarPath = localAvatarPath
        return row
    }

    func testTheChatMenuOffersRenameAndChangePhotoForMe() throws {
        let items = menuItems(directRow())
        let rename = try XCTUnwrap(items.first { $0.title == "Rename for Me…" })
        XCTAssertEqual(rename.command, .renameForMe(roomID: "!a"))
        XCTAssertEqual(rename.help, "Only on this Mac. Nothing is sent to WhatsApp.")
        let photo = try XCTUnwrap(items.first { $0.title == "Change Photo for Me…" })
        XCTAssertEqual(photo.command, .changePhotoForMe(roomID: "!a"))
        XCTAssertFalse(items.contains { $0.title == "Reset Name and Photo" }, "nothing to reset yet")
    }

    func testResetAppearsOnlyForAChatWithANameOrPhotoOfItsOwn() throws {
        XCTAssertEqual(try XCTUnwrap(menuItems(directRow(localName: "Mum")).first { $0.id == "resetNameAndPhoto" }).command,
                       .resetNameAndPhoto(roomID: "!a"))
        XCTAssertNotNil(menuItems(directRow(localAvatarPath: "/tmp/p.png")).first { $0.id == "resetNameAndPhoto" })
        XCTAssertNil(menuItems(directRow()).first { $0.id == "resetNameAndPhoto" })
    }

    func testAMergedChatHasNoNameOrPhotoOfItsOwn() {
        var merged = directRow()
        merged.mergeID = "merge:1"
        XCTAssertNil(menuItems(merged).first { $0.id == "renameForMe" })
    }

    func testChatInfoSaysWhenTheNameIsTheirOwn() {
        var info = RoomInfoResult(roomID: "!a", name: "Mum", remoteName: "Sam", localName: "Mum", network: "whatsapp",
                                  isDirect: true, features: .noFeatures)
        XCTAssertEqual(ChatInfoPresentation.localOverrideNote(info), "Renamed to Mum for you")
        XCTAssertTrue(ChatInfoPresentation.hasLocalOverride(info))
        info.localName = ""
        XCTAssertNil(ChatInfoPresentation.localOverrideNote(info))
        XCTAssertFalse(ChatInfoPresentation.hasLocalOverride(info))
        info.localName = "Sam"
        XCTAssertNil(ChatInfoPresentation.localOverrideNote(info), "the network's own name is no rename")
        info.localName = ""
        info.localAvatarURI = "mxc://x/y"
        XCTAssertNil(ChatInfoPresentation.localOverrideNote(info))
        XCTAssertTrue(ChatInfoPresentation.hasLocalOverride(info), "a photo alone can be reset")
    }

    func testRenameForMeOpensTheSheetOnJustForMeAndChangePhotoOpensTheChooser() async throws {
        var features = featuresJSON()
        features["can_set_name"] = true
        let h = try await startConversation(
            ["!a": [textEvent(id: "$1", room: "!a", at: 1)]],
            features: ["!a": features],
            rows: ["!a": chatRow("!a", name: "Sam")])
        conversations.append(h)
        try await h.open("!a")

        await h.conversation.beginEditChat(roomID: "!a")
        XCTAssertEqual(h.conversation.activeEditGroupDraft?.scope, .forEveryone, "the plain Edit Chat… as before")

        await h.conversation.beginEditChat(roomID: "!a", scope: .justForMe)
        XCTAssertEqual(h.conversation.activeEditGroupDraft?.scope, .justForMe)
        XCTAssertEqual(h.conversation.activeEditGroupDraft?.opensPhotoPicker, false)

        await h.conversation.beginEditChat(roomID: "!a", scope: .justForMe, choosingPhoto: true)
        XCTAssertEqual(h.conversation.activeEditGroupDraft?.scope, .justForMe)
        XCTAssertEqual(h.conversation.activeEditGroupDraft?.opensPhotoPicker, true)
    }

    func testTheNameIsSavedLocallyAndNeverSentToTheNetwork() async throws {
        let h = try await startConversation(
            ["!a": [textEvent(id: "$1", room: "!a", at: 1)]],
            features: ["!a": featuresJSON()],
            rows: ["!a": chatRow("!a", name: "Sam")])
        conversations.append(h)
        try await h.open("!a")
        await h.conversation.beginEditChat(roomID: "!a", scope: .justForMe)
        var draft = try XCTUnwrap(h.conversation.activeEditGroupDraft)
        draft.name = "Mum"
        let saved = await h.conversation.saveGroupEdit(draft)
        XCTAssertTrue(saved)
        XCTAssertEqual(dicts(h.server.receivedParams("room.setLocalOverride")),
                       dicts([["room_id": "!a", "local_name": "Mum", "local_avatar_path": ""]]))
        XCTAssertEqual(h.count("room.setName"), 0, "nothing goes to the network")
        XCTAssertEqual(h.count("room.setAvatar"), 0)
    }

    func testTheCommandBarRenamesAndResetsForMe() async throws {
        let h = try await startConversation(
            ["!a": [textEvent(id: "$1", room: "!a", at: 1)]],
            features: ["!a": featuresJSON()],
            rows: ["!a": chatRow("!a", name: "Sam")])
        conversations.append(h)
        try await h.open("!a")
        let commands = CommandSet.localOverrideCommands(conversation: h.conversation, hasOpenRoom: { true })
        XCTAssertEqual(commands.map(\.title), ["Rename for Me…", "Change Photo for Me…"])
        try XCTUnwrap(commands.first).run()
        try await waitUntil { h.conversation.activeEditGroupDraft?.scope == .justForMe }
        XCTAssertEqual(h.conversation.activeEditGroupDraft?.opensPhotoPicker, false)
        try XCTUnwrap(commands.last).run()
        try await waitUntil { h.conversation.activeEditGroupDraft?.opensPhotoPicker == true }
    }

    /// The local name is the one every other place shows: the notification's title is the row's name, which the engine
    /// answers as the local name when there is one.
    func testANotificationUsesTheNameTheRowShows() {
        let renamed = directRow(localName: "Mum")
        let event = Event(eventID: "$1", roomID: "!a", sender: "@o:courier.local", senderName: "Sam", mine: false,
                          type: "m.room.message",
                          content: .object(["msgtype": .string("m.text"), "body": .string("hi")]),
                          ts: 1_020_000, seq: 1, status: .sent)
        let context = NotificationPolicy.Context(me: Timeline.meUserID, connectedAt: 1_000_000, now: 1_030_000,
                                                 openRoomID: nil, isLooking: false)
        XCTAssertEqual(NotificationPolicy.evaluate(event: event, room: renamed, context: context).content?.title, "Mum")
    }

    // MARK: - Message yourself

    func testOnlyTheNetworksWithASelfChatOfferIt() {
        func target(_ network: String, accountID: String = "me1", remoteName: String = "+1 555 0100",
                    state: AccountState = .connected) -> [SelfChat.Target] {
            SelfChat.targets(accounts: [Account(network: network, displayName: network, flows: [], state: state,
                                                logins: [Login(accountID: accountID, remoteName: remoteName, state: state)])])
        }
        XCTAssertEqual(SelfChat.networks, ["signal", "telegram", "whatsapp", "slack", "gmessages"])
        XCTAssertEqual(target("signal", accountID: "aci-1").first?.identifier, "aci-1", "Signal: the account's own ID")
        XCTAssertEqual(target("telegram", accountID: "4242").first?.identifier, "4242")
        XCTAssertEqual(target("slack", accountID: "T1-U1", remoteName: "Work").first?.identifier, "T1-U1")
        XCTAssertEqual(target("whatsapp", accountID: "15550100", remoteName: "+1 555 0100").first?.identifier, "+15550100",
                       "WhatsApp: the account's own number")
        XCTAssertTrue(target("whatsapp", remoteName: "Work phone").isEmpty, "no number known")
        for network in ["gvoice", "gchat", "imessage", "discord", "facebook", "instagram", "twitter",
                        "linkedin", "bluesky"] {
            XCTAssertTrue(target(network).isEmpty, "\(network) has no self chat")
        }
        XCTAssertTrue(target("signal", state: .loggedOut).isEmpty, "only a connected account")

        // Google Messages: the phone's own number, from the bridge's state, never a chat's name.
        func gmessages(_ numbers: [String]) -> [SelfChat.Target] {
            SelfChat.targets(accounts: [Account(network: "gmessages", displayName: "Google Messages", flows: [], state: .connected,
                                                logins: [Login(accountID: "me@example.com/1", remoteName: "me@example.com",
                                                               state: .connected, ownNumbers: numbers)])])
        }
        XCTAssertEqual(gmessages(["(555) 010-0199"]).first?.identifier, "(555) 010-0199",
                       "a national number is passed through exactly as the bridge reports it")
        XCTAssertEqual(gmessages(["+15550100199", "+442079460958"]).first?.identifier, "+15550100199", "the first SIM")
        XCTAssertEqual(gmessages(["+15550100199", "+442079460958"]).first?.identifiers, ["+15550100199", "+442079460958"],
                       "each SIM, in turn")
        XCTAssertTrue(gmessages([]).isEmpty, "the bridge named no number: nothing to offer, whatever the chats are called")
        XCTAssertTrue(gmessages(["123"]).isEmpty)
        XCTAssertEqual(SelfChat.chatKind(network: "signal"), "Note to Self")
        XCTAssertEqual(SelfChat.chatKind(network: "telegram"), "Saved Messages")
    }

    func testTheCommandBarOffersMessageYourselfPerAccount() async throws {
        let h = try await start(accounts: [
            account("signal", "CONNECTED", logins: [login("aci-1", "+1 555 0101", "CONNECTED")]),
            account("whatsapp", "CONNECTED", logins: [login("a1", "+1 555 0102", "CONNECTED"),
                                                      login("b2", "+1 555 0103", "CONNECTED")]),
            account("gmessages", "CONNECTED", logins: [login("g1", "+1 555 0104", "CONNECTED")]),
        ])
        let commands = CommandSet.messageYourself(h.inbox)
        XCTAssertEqual(commands.map(\.id), [
            "chat.messageYourself.signal.aci-1", "chat.messageYourself.whatsapp.a1", "chat.messageYourself.whatsapp.b2",
        ], "Google Messages has none")
        XCTAssertEqual(commands.first?.title, "Message yourself on signal display")
        XCTAssertEqual(commands.first?.subtitle, "Note to Self")
        XCTAssertEqual(commands[1].title, "Message yourself on whatsapp display (+1 555 0102)",
                       "two accounts on a network say which")
        XCTAssertTrue(CommandSet.all(inbox: h.inbox).contains { $0.id == "chat.messageYourself.signal.aci-1" },
                      "and they are in the command bar")
    }

    func testMessageYourselfOpensTheChatTheNetworkGives() async throws {
        let h = try await start(rooms: [room("!self", ts: 100, network: "signal", name: "Signal Note to Self")],
                                accounts: [account("signal", "CONNECTED", logins: [login("aci-1", "+1 555 0101", "CONNECTED")])])
        h.script.resolvedRoomID = "!self"
        let target = try XCTUnwrap(SelfChat.targets(accounts: h.inbox.accounts).first)
        await h.inbox.messageYourself(target)
        XCTAssertEqual(h.app.selectedRoomID, "!self")
        XCTAssertEqual(dicts(h.server.receivedParams("people.resolve")),
                       dicts([["network": "signal", "account_id": "aci-1", "identifier": "aci-1", "start_chat": true]]))
    }

    func testMessageYourselfSaysSoWhenTheNetworkGivesNoChat() async throws {
        let h = try await start(accounts: [account("signal", "CONNECTED", logins: [login("aci-1", "+1", "CONNECTED")])])
        h.script.resolvedRoomID = nil
        await h.inbox.messageYourself(try XCTUnwrap(SelfChat.targets(accounts: h.inbox.accounts).first))
        XCTAssertNil(h.app.selectedRoomID)
        XCTAssertEqual(h.inbox.toast?.message, "Couldn’t open your chat with yourself on signal display.")
    }

    // MARK: - Account nicknames

    func testANicknameIsKeptTrimmedAndCanBeTakenAway() {
        let store = AccountNicknameStore(defaults: defaults.defaults)
        XCTAssertNil(store.nickname(network: "whatsapp", accountID: "a1"))
        store.setNickname("  Work  ", network: "whatsapp", accountID: "a1")
        XCTAssertEqual(store.nickname(network: "whatsapp", accountID: "a1"), "Work")
        XCTAssertNil(store.nickname(network: "whatsapp", accountID: "b2"), "per account")
        XCTAssertNil(store.nickname(network: "signal", accountID: "a1"), "per network")
        XCTAssertEqual(store.label(network: "whatsapp", accountID: "a1", fallback: "+1 555 0101"), "Work")
        XCTAssertEqual(store.label(network: "whatsapp", accountID: "b2", fallback: "+1 555 0102"), "+1 555 0102")
        XCTAssertEqual(AccountNicknameStore(defaults: defaults.defaults).nickname(network: "whatsapp", accountID: "a1"),
                       "Work", "kept across launches")
        store.setNickname("   ", network: "whatsapp", accountID: "a1")
        XCTAssertNil(store.nickname(network: "whatsapp", accountID: "a1"), "an empty nickname takes it away")
        store.setNickname(String(repeating: "x", count: 100), network: "whatsapp", accountID: "a1")
        XCTAssertEqual(store.nickname(network: "whatsapp", accountID: "a1")?.count, AccountNicknameStore.maxLength)
    }

    func testANicknameReplacesTheAccountNameInTheInbox() async throws {
        let store = AccountNicknameStore(defaults: defaults.defaults)
        AccountNicknameStore.useSharedStoreForTesting(store)
        let h = try await start(accounts: [
            account("whatsapp", "CONNECTED", logins: [login("a1", "+1 555 0101", "LOGGED_OUT", error: "x"),
                                                      login("b2", "+1 555 0102", "CONNECTED")]),
        ])
        XCTAssertEqual(h.inbox.statusItems.map(\.accountName), ["+1 555 0101", "+1 555 0102"])
        XCTAssertEqual(h.inbox.accountTag(for: roomWithLogin("+1 555 0102")), "+1 555 0102")

        store.setNickname("Work", network: "whatsapp", accountID: "b2")
        XCTAssertEqual(h.inbox.statusItems.map(\.accountName), ["+1 555 0101", "Work"], "the strip and its tooltip")
        XCTAssertEqual(h.inbox.statusItems.last?.tooltip, "whatsapp display (Work)")
        XCTAssertEqual(h.inbox.accountTag(for: roomWithLogin("+1 555 0102")), "Work", "the tag after a chat's name")
        XCTAssertEqual(h.inbox.accountTag(for: roomWithLogin("+1 555 0101")), "+1 555 0101")
        XCTAssertNil(h.inbox.accountTag(for: roomWithLogin("")), "a chat with no tag has none")

        store.setNickname("Old phone", network: "whatsapp", accountID: "a1")
        XCTAssertEqual(h.inbox.banners.first?.accountName, "Old phone", "the banner names the account the same way")
    }

    func testANicknameNamesTheAccountInTheNewChatLookups() async throws {
        let store = AccountNicknameStore(defaults: defaults.defaults)
        AccountNicknameStore.useSharedStoreForTesting(store)
        store.setNickname("Work", network: "whatsapp", accountID: "a1")
        let draft = StartNewChatDraft(
            accounts: [Account(network: "whatsapp", displayName: "WhatsApp", flows: [], state: .connected, logins: [
                Login(accountID: "a1", remoteName: "+1 555 0101", state: .connected),
                Login(accountID: "b2", remoteName: "+1 555 0102", state: .connected),
            ])],
            query: "+15550100")
        XCTAssertEqual(draft.lookupActions.map(\.accountLabel), ["Work", "+1 555 0102"])
    }

    func testTheCommandBarNamesAnAccountByItsNickname() async throws {
        let store = AccountNicknameStore(defaults: defaults.defaults)
        AccountNicknameStore.useSharedStoreForTesting(store)
        let h = try await start(accounts: [
            account("whatsapp", "CONNECTED", logins: [login("a1", "+1 555 0102", "CONNECTED"),
                                                      login("b2", "+1 555 0103", "CONNECTED")]),
        ])
        store.setNickname("Work", network: "whatsapp", accountID: "a1")
        XCTAssertEqual(CommandSet.messageYourself(h.inbox).map(\.title), [
            "Message yourself on whatsapp display (Work)", "Message yourself on whatsapp display (+1 555 0103)",
        ])
    }

    func testMergedChatSearchFindsAnAccountByItsNickname() {
        let store = AccountNicknameStore(defaults: defaults.defaults)
        AccountNicknameStore.useSharedStoreForTesting(store)
        store.setNickname("Work", network: "whatsapp", accountID: "b2")
        let accounts = [Account(network: "whatsapp", displayName: "WhatsApp", flows: [], state: .connected, logins: [
            Login(accountID: "a1", remoteName: "+1 555 0101", state: .connected),
            Login(accountID: "b2", remoteName: "+1 555 0102", state: .connected),
        ])]
        var personal = roomWithLogin("+1 555 0101")
        personal.roomID = "!p"
        var work = roomWithLogin("+1 555 0102")
        work.roomID = "!w"
        var draft = MergedChatEditorDraft(availableDirectRooms: [personal, work], accounts: accounts)
        XCTAssertEqual(draft.accountName(for: work), "Work", "the checklist names the account as the person does")
        XCTAssertEqual(draft.accountName(for: personal), "+1 555 0101")
        draft.searchQuery = "work"
        XCTAssertEqual(draft.filteredDirectRooms.map(\.roomID), ["!w"], "found by the nickname")
        draft.searchQuery = "0102"
        XCTAssertEqual(draft.filteredDirectRooms.map(\.roomID), ["!w"], "and still by the network's name for it")
    }

    func testGoogleMessagesIsOfferedFromTheBridgesOwnNumberNotAChatsName() async throws {
        let h = try await start(accounts: [
            account("gmessages", "CONNECTED", logins: [login("me@example.com/1", "me@example.com", "CONNECTED")]),
        ])
        XCTAssertTrue(CommandSet.messageYourself(h.inbox).isEmpty, "no number from the bridge: nothing offered")

        var withNumber = login("me@example.com/1", "me@example.com", "CONNECTED")
        withNumber["own_numbers"] = ["+15550100199", "+442079460958"]
        h.script.accounts = [account("gmessages", "CONNECTED", logins: [withNumber])]
        h.server.notify(["kind": "bridge", "network": "gmessages"])
        try await waitUntil { !CommandSet.messageYourself(h.inbox).isEmpty }
        let command = try XCTUnwrap(CommandSet.messageYourself(h.inbox).first)
        XCTAssertEqual(command.title, "Message yourself on gmessages display")

        // The first SIM's number gives no chat; the second's does.
        h.script.resolvedRooms = ["+442079460958": "!self"]
        command.run()
        try await waitUntil { h.app.selectedRoomID == "!self" }
        XCTAssertEqual(h.server.receivedParams("people.resolve").compactMap { $0["identifier"] as? String },
                       ["+15550100199", "+442079460958"], "E.164, each SIM in turn")
        XCTAssertEqual(h.server.receivedParams("people.resolve").first?["network"] as? String, "gmessages")
    }

    private func roomWithLogin(_ name: String) -> InboxRow {
        var row = InboxRow(roomID: "!a", network: "whatsapp", name: "Sam", avatarPath: "", isDirect: true, lastTS: 1,
                           preview: "", previewKind: .text, previewMine: false, unread: 0, muted: false)
        row.loginName = name
        return row
    }
}
