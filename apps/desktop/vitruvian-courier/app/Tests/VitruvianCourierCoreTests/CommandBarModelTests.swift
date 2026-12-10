// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import MacTestSupport
import VitruvianCourierCore
import Foundation
import XCTest

@MainActor
final class CommandBarModelTests: XCTestCase {
    private var suiteName: String!
    private var defaults: UserDefaults!

    override func setUp() async throws {
        suiteName = "CommandBarModelTests.\(UUID().uuidString)"
        defaults = ScratchDefaults.suite(named: suiteName)!
    }

    override func tearDown() async throws {
        AppLockGate.shared.resetForTesting()
        if let suiteName {
            UserDefaults.standard.removePersistentDomain(forName: suiteName)
        }
        defaults = nil
        suiteName = nil
    }

    func testRankingPrefersExactAndPrefixMatchesAndBoostsRecentCommandsOnEmptyQuery() {
        var archiveCount = 0
        var archiveAllCount = 0
        var settingsCount = 0

        let commands: [CourierCommand] = [
            CourierCommand(
                id: "inbox.archiveAll",
                title: "Archive all chats",
                category: .inbox,
                keywords: ["sweep", "clean"],
                shortcut: nil,
                run: { archiveAllCount += 1 }
            ),
            CourierCommand(
                id: "chat.archive",
                title: "Archive",
                category: .chat,
                keywords: ["done", "archive chat"],
                shortcut: "E",
                run: { archiveCount += 1 }
            ),
            CourierCommand(
                id: "settings.open",
                title: "Settings",
                category: .settings,
                keywords: ["preferences"],
                shortcut: "⌘,",
                run: { settingsCount += 1 }
            ),
        ]

        let model = CommandBarModel(defaults: defaults, commandsProvider: { commands })
        model.open()
        XCTAssertTrue(model.isPresented)

        // Exact title match "Archive" must rank above prefix match "Archive all chats".
        model.query = "archive"
        XCTAssertEqual(model.displayedCommands.first?.id, "chat.archive")
        XCTAssertEqual(model.displayedCommands.map(\.id), ["chat.archive", "inbox.archiveAll"])

        // Executing "Settings" records it in recentCommandIDs (persisted in UserDefaults, max 8).
        model.query = "settings"
        model.executeSelected()
        XCTAssertEqual(settingsCount, 1)
        XCTAssertFalse(model.isPresented, "Executing a leaf command closes the command bar")
        XCTAssertEqual(model.recentCommandIDs.first, "settings.open")

        // Re-opening with an empty query boosts recent commands to the top of displayedCommands.
        model.open()
        XCTAssertEqual(model.query, "")
        XCTAssertEqual(model.displayedCommands.first?.id, "settings.open")
        _ = (archiveCount, archiveAllCount)
    }

    func testNestedSubCommandsDrillDownAndBackspaceOnEmptyQueryPopsToParent() {
        var selectedFilter: String?
        let filterCommand = CourierCommand(
            id: "inbox.filterChats",
            title: "Filter Chats",
            category: .inbox,
            keywords: ["filter", "unread", "dms"],
            shortcut: "⌘P",
            children: [
                CourierCommand(
                    id: "inbox.filter.unread",
                    title: "Unread",
                    category: .inbox,
                    run: { selectedFilter = "unread" }
                ),
                CourierCommand(
                    id: "inbox.filter.dms",
                    title: "Direct Messages (DMs)",
                    category: .inbox,
                    run: { selectedFilter = "dms" }
                ),
            ],
            run: {}
        )

        let model = CommandBarModel(defaults: defaults, commandsProvider: { [filterCommand] })
        model.open()
        XCTAssertTrue(model.breadcrumb.isEmpty)
        XCTAssertEqual(model.displayedCommands.map(\.id), ["inbox.filterChats"])

        // Executing a parent command with children pushes onto breadcrumb and clears query.
        model.query = "filter"
        model.executeSelected()
        XCTAssertTrue(model.isPresented, "Drilling into sub-commands keeps the command bar open")
        XCTAssertEqual(model.breadcrumb.map(\.id), ["inbox.filterChats"])
        XCTAssertEqual(model.query, "")
        XCTAssertEqual(model.displayedCommands.map(\.id), ["inbox.filter.unread", "inbox.filter.dms"])

        // Backspace on empty query pops back to parent level.
        let popped = model.handleBackspaceOnEmptyQuery()
        XCTAssertTrue(popped)
        XCTAssertTrue(model.breadcrumb.isEmpty)
        XCTAssertEqual(model.displayedCommands.map(\.id), ["inbox.filterChats"])

        // Drill in again, filter to "dms", and execute child command.
        model.executeSelected()
        model.query = "dms"
        XCTAssertEqual(model.displayedCommands.map(\.id), ["inbox.filter.dms"])
        model.executeSelected()
        XCTAssertEqual(selectedFilter, "dms")
        XCTAssertFalse(model.isPresented)
    }

    func testOpenRecentlyViewedChatsFiltersAndSelectsRoomInInbox() {
        var openedRoomID: String?
        let recentRows = [
            InboxRow(
                roomID: "!r1:courier.local",
                network: "whatsapp",
                name: "Alice Johnson",
                avatarPath: "",
                isDirect: true,
                lastTS: 2000,
                preview: "See you soon",
                previewKind: .text,
                previewMine: false,
                unread: 1,
                muted: false
            ),
            InboxRow(
                roomID: "!r2:courier.local",
                network: "signal",
                name: "Design Critique",
                avatarPath: "",
                isDirect: false,
                lastTS: 1000,
                preview: "Updated mocks",
                previewKind: .text,
                previewMine: false,
                unread: 0,
                muted: false
            ),
        ]

        let model = CommandBarModel(
            defaults: defaults,
            commandsProvider: { [] },
            recentChatsProvider: { recentRows },
            onSelectRecentChat: { roomID in openedRoomID = roomID }
        )
        model.openInRecentChatsMode()
        XCTAssertTrue(model.isPresented)
        XCTAssertEqual(model.mode, .recentChats)
        XCTAssertEqual(model.displayedRecentChats.map(\.roomID), ["!r1:courier.local", "!r2:courier.local"])

        model.query = "design"
        XCTAssertEqual(model.displayedRecentChats.map(\.roomID), ["!r2:courier.local"])

        model.executeSelected()
        XCTAssertEqual(openedRoomID, "!r2:courier.local")
        XCTAssertFalse(model.isPresented)
    }

    func testDestructiveCommandSetsPendingConfirmationBeforeRunningAction() {
        var didArchiveAll = false
        let destructive = CourierCommand(
            id: "inbox.archiveAll",
            title: "Archive all chats",
            category: .inbox,
            confirmation: "Archive all chats in your inbox?",
            run: { didArchiveAll = true }
        )

        let model = CommandBarModel(defaults: defaults, commandsProvider: { [destructive] })
        model.open()
        model.executeSelected()

        XCTAssertFalse(didArchiveAll, "Destructive command must not run before confirmation")
        XCTAssertEqual(model.pendingConfirmation?.id, "inbox.archiveAll")

        model.confirmPendingCommand()
        XCTAssertTrue(didArchiveAll, "Confirming must execute the destructive command")
        XCTAssertNil(model.pendingConfirmation)
        XCTAssertFalse(model.isPresented)
    }

    func testBulkInboxCommandsGateOnConfirmationAndCancelLeavesActionUnrun() async throws {
        let h = try await startInbox(
            rooms: [room("!a", ts: 200, unread: 1)],
            autoRelease: true
        )
        defer {
            Task { await h.app.stop() }
            h.cleanUp()
        }
        h.script.spaces = [spaceJSON("inbox", chats: 1, unread: 1)]
        let spaces = SpacesModel(appModel: h.app, inbox: h.inbox, sleep: { _ in })
        try await waitUntil { !spaces.spaces.isEmpty }

        let search = SearchModel(
            appModel: h.app,
            recents: RecentSearches(defaults: defaults),
            open: { _ in },
            sleep: { _ in }
        )
        let all = CommandSet.all(inbox: h.inbox, spaces: spaces, search: search)
        let model = CommandBarModel(defaults: defaults, commandsProvider: { all })
        let bulkIDs = [
            "Archive all chats",
            "Archive all chats older than a week",
            "Archive all read chats",
            "Mark all chats as read",
        ]
        XCTAssertEqual(
            Array(all.suffix(bulkIDs.count).map(\.id)),
            bulkIDs,
            "Bulk inbox commands must be the last group in CommandSet.all, after search, message, and settings groups"
        )
        let firstBulkIndex = try XCTUnwrap(all.firstIndex { bulkIDs.contains($0.id) })
        let lastSearchIndex = try XCTUnwrap(all.lastIndex { $0.category == .search })
        let lastMessageIndex = try XCTUnwrap(all.lastIndex { $0.category == .message })
        let lastSettingsIndex = try XCTUnwrap(all.lastIndex { $0.category == .settings })
        XCTAssertGreaterThan(firstBulkIndex, lastSearchIndex)
        XCTAssertGreaterThan(firstBulkIndex, lastMessageIndex)
        XCTAssertGreaterThan(firstBulkIndex, lastSettingsIndex)

        for id in bulkIDs {
            model.open()
            let cmd = try XCTUnwrap(all.first { $0.id == id }, "Missing bulk command \(id)")
            XCTAssertNotNil(cmd.confirmation, "\(id) must require confirmation")
            model.execute(cmd)
            XCTAssertEqual(model.pendingConfirmation?.id, id, "\(id) must enter pendingConfirmation before running")
            XCTAssertTrue(model.isPresented, "Command bar stays open while awaiting confirmation for \(id)")
            model.cancelPendingConfirmation()
            XCTAssertNil(model.pendingConfirmation)
            XCTAssertTrue(model.isPresented)
        }
        XCTAssertEqual(h.count("inbox.archiveMatching"), 0, "Canceled bulk archive commands must not invoke RPC")
        XCTAssertEqual(h.count("inbox.markAllRead"), 0, "Canceled mark-all-read command must not invoke RPC")
    }

    func testCloseKeepsWhatTheBarShowedUntilTheFadeIsDone() {
        let commands = [
            CourierCommand(id: "chat.archive", title: "Archive", category: .chat, run: {}),
            CourierCommand(id: "settings.open", title: "Settings", category: .settings, run: {}),
        ]
        let model = CommandBarModel(defaults: defaults, commandsProvider: { commands })
        model.open()
        model.query = "arch"
        let shown = model.displayedCommands.map(\.id)
        XCTAssertEqual(shown, ["chat.archive"])

        model.close()
        XCTAssertFalse(model.isPresented)
        XCTAssertEqual(model.query, "arch", "the panel fades out showing the same query")
        XCTAssertEqual(model.displayedCommands.map(\.id), shown, "and the same results")

        model.finishClosing()
        XCTAssertEqual(model.query, "", "once the fade is done it is cleared")
        XCTAssertEqual(model.mode, .commands)
        XCTAssertTrue(model.breadcrumb.isEmpty)
    }

    func testOpeningAgainDuringTheFadeStartsFreshAndTheLateFinishLeavesItAlone() {
        let model = CommandBarModel(defaults: defaults, commandsProvider: { [] })
        model.open()
        model.query = "old words"
        model.close()
        XCTAssertEqual(model.query, "old words")

        model.open(initialQuery: "new")
        XCTAssertTrue(model.isPresented)
        XCTAssertEqual(model.query, "new", "open() resets at once: the old words never show in the reopened bar")

        model.finishClosing() // the fade-out's timer fires late
        XCTAssertTrue(model.isPresented)
        XCTAssertEqual(model.query, "new", "a finish that arrives after a reopen must not clear it")
    }

    func testCloseImmediatelyClearsAtOnceAndSaysNoFadeAndAnOrdinaryCloseOrOpenResetsThat() {
        let model = CommandBarModel(defaults: defaults, commandsProvider: { [] })
        model.open(initialQuery: "secret")
        model.closeImmediately()
        XCTAssertFalse(model.isPresented)
        XCTAssertEqual(model.query, "", "nothing lingers")
        XCTAssertTrue(model.closedImmediately, "the host must not fade it")

        model.open()
        XCTAssertFalse(model.closedImmediately)
        model.close()
        XCTAssertFalse(model.closedImmediately, "an ordinary close fades")
        model.open()
        model.closeImmediately()
        model.open(); model.close()
        XCTAssertFalse(model.closedImmediately)
    }

    func testRecentChatsModeAlsoStartsFreshWhenOpenedDuringTheFade() {
        let model = CommandBarModel(defaults: defaults, commandsProvider: { [] })
        model.open()
        model.query = "typed"
        model.close()
        model.openInRecentChatsMode()
        XCTAssertEqual(model.mode, .recentChats)
        XCTAssertEqual(model.query, "")
        model.finishClosing()
        XCTAssertEqual(model.mode, .recentChats)
    }

    func testAppLockDismissesCommandBarAndRefusesOpenOrExecute() {
        let lifecycle = SystemLifecycleModel(
            defaults: defaults,
            loginItem: FakeLoginItemService(currentStatus: .notRegistered),
            biometrics: FakeBiometricAuthService(available: true, result: .success(true))
        )
        var ran = false
        let cmd = CourierCommand(
            id: "chat.archive",
            title: "Archive",
            category: .chat,
            run: { ran = true }
        )
        let model = CommandBarModel(
            defaults: defaults,
            lifecycle: lifecycle,
            commandsProvider: { [cmd] }
        )
        model.open()
        XCTAssertTrue(model.isPresented)

        model.query = "arch"
        lifecycle.lockNow()
        XCTAssertFalse(model.isPresented, "Locking the app must immediately dismiss the command bar")
        XCTAssertEqual(model.query, "", "Locking must clear what the bar showed at once, not after a fade")

        model.open()
        XCTAssertFalse(model.isPresented, "CommandBarModel.open must be a no-op while locked")
        model.executeSelected()
        XCTAssertFalse(ran, "CommandBarModel.executeSelected must be a no-op while locked")
    }

    func testSearchPlaceholderForEveryDrillableCommandHasNoDoubledVerbOrEllipsis() async throws {
        let h = try await startInbox(rooms: [room("!a", ts: 100)], autoRelease: true)
        defer {
            Task { await h.app.stop() }
            h.cleanUp()
        }
        let spaces = SpacesModel(appModel: h.app, inbox: h.inbox, sleep: { _ in })
        let appearance = AppearancePreferences(defaults: defaults)
        let all = CommandSet.all(inbox: h.inbox, spaces: spaces, appearance: appearance)

        let drillable = all.filter { !$0.children.isEmpty }
        let drillableIDs = Set(drillable.map { $0.id })
        let expectedDrillableIDs: Set<String> = [
            "Filter Chats",
            "chat.remindLater",
            "chat.label",
            "chat.disappearingMessages",
            "nav.goToSpace",
            "appearance.setTheme",
        ]
        XCTAssertEqual(
            drillableIDs,
            expectedDrillableIDs,
            "All 6 multi-step commands must be drillable"
        )

        let model = CommandBarModel(defaults: defaults, commandsProvider: { all })
        model.open()
        XCTAssertEqual(model.searchPlaceholder, "Type a command or search…")

        model.openInRecentChatsMode()
        XCTAssertEqual(model.searchPlaceholder, "Filter recent chats…")

        let expectedPlaceholders: [String: String] = [
            "Filter Chats": "Filter Chats…",
            "chat.remindLater": "Remind Later…",
            "chat.label": "Label…",
            "chat.disappearingMessages": "Disappearing Messages…",
            "nav.goToSpace": "Go to Space…",
            "appearance.setTheme": "Set Theme…",
        ]

        for cmd in drillable {
            model.open()
            let runnable = CourierCommand(
                id: cmd.id,
                title: cmd.title,
                category: cmd.category,
                icon: cmd.icon,
                shortcut: cmd.shortcut,
                children: cmd.children,
                isEnabled: { true },
                run: cmd.run
            )
            model.execute(runnable)
            XCTAssertEqual(model.breadcrumb.last?.id, Optional(cmd.id))
            let placeholder = model.searchPlaceholder
            XCTAssertEqual(
                placeholder,
                expectedPlaceholders[cmd.id],
                "Unexpected placeholder for drillable command '\(cmd.title)'"
            )
            XCTAssertFalse(placeholder.contains("Filter Filter"), "Doubled verb in '\(placeholder)'")
            XCTAssertFalse(placeholder.contains("Filter Remind"), "Doubled verb in '\(placeholder)'")
            XCTAssertFalse(placeholder.contains("Filter Set"), "Doubled verb in '\(placeholder)'")
            XCTAssertFalse(placeholder.contains("Filter Go"), "Doubled verb in '\(placeholder)'")
            XCTAssertFalse(placeholder.contains("Filter Label"), "Doubled verb in '\(placeholder)'")
            XCTAssertFalse(placeholder.contains("……"), "Doubled ellipsis in '\(placeholder)'")
        }
    }
}
