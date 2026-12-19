// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import VitruvianCourierCore
import SwiftUI
import XCTest

@testable import VitruvianCourier

/// The seed scenarios the test copy opens with `--seed …` (group-threads, multi-network, direct), drawn light and dark
/// as seed-group-threads-*, seed-inbox-* and seed-direct-*.png: the same made-up chats a person sees in the running
/// copy, for them to look at. One smoke test: each scenario loads and draws as a view that is not empty. (What the
/// rows and bubbles show is checked by the timeline and inbox tests; the counts here would only restate the seed files.)
@MainActor
final class SeedScenarioSnapshotTests: XCTestCase {
    func testSeedScenariosDraw() throws {
        try drawGroupThreadsGroupChat()
        try drawMultiNetworkInbox()
        try drawDirectChat()
    }

    private func drawGroupThreadsGroupChat() throws {
        let scenario = try SeedScenario.load("group-threads")
        let events = try scenario.events(chat: "grp-launch")

        let ui = MessageUI()
        var actions = VitruvianCourier.MessageActions(now: { Fixture.now })
        actions.openThread = { _ in }
        let sizes = try Snapshot.render("seed-group-threads", width: 620) {
            VStack(spacing: 0) {
                ForEach(Fixture.items(events)) { item in
                    TimelineItemView(item: item, isSelected: false, showsSent: false, actions: actions, ui: ui)
                }
            }
            .padding(14)
        }
        for size in sizes {
            XCTAssertGreaterThan(size.width, 100)
            XCTAssertGreaterThan(size.height, 300, "the group's messages, not an empty timeline")
        }
    }

    private func drawMultiNetworkInbox() throws {
        let scenario = try SeedScenario.load("multi-network")
        let rows = scenario.inboxRows()

        let suiteName = "courier.seed-inbox.\(UUID().uuidString)"
        defer { UserDefaults.standard.removePersistentDomain(forName: suiteName) }
        let store = ScratchDefaults.suite(named: suiteName)!
        let app = AppModel(supervisor: EngineSupervisor(
            enginePath: "/nonexistent/vitruvian-courier-engine",
            dataDir: FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-courier-seed-inbox"),
            environment: [:], launcher: FoundationProcessLauncher()))
        let inboxPrefs = InboxPreferences(defaults: store)
        let inbox = InboxModel(appModel: app, preferences: inboxPrefs)
        inbox.setSnapshotRowsForTesting(rows)
        let lifecycle = SystemLifecycleModel(loginItemService: SnapshotLoginItemService(),
                                             biometricService: SnapshotBiometricService(), defaults: store)
        let spaces = SpacesModel(appModel: app, inbox: inbox, lifecycle: lifecycle)
        spaces.setSpacesForTesting([
            Space(spaceID: "inbox", kind: .builtin, title: "Inbox", chats: 9, unreadChats: 5),
            Space(spaceID: "seed-wa", kind: .account, title: "WhatsApp", network: "whatsapp", chats: 3, unreadChats: 2),
            Space(spaceID: "seed-slack", kind: .account, title: "Slack", network: "slack", chats: 3, unreadChats: 2),
            Space(spaceID: "seed-tg", kind: .account, title: "Telegram", network: "telegram", chats: 3, unreadChats: 1),
        ])
        let labels = LabelsModel(appModel: app, lifecycle: lifecycle)
        let style = RowStyle(inboxPrefs)

        let sizes = try Snapshot.render("seed-inbox", width: 400) {
            HStack(alignment: .top, spacing: 0) {
                SpaceBar(spaces: spaces, inbox: inbox, labels: labels)
                Divider()
                VStack(spacing: 0) {
                    ForEach(rows, id: \.roomID) { row in
                        InboxRowView(
                            row: row,
                            networkName: NetworkNames.displayName(of: row.network) ?? row.network,
                            now: Fixture.now,
                            style: style,
                            isSelecting: false,
                            isSelected: row.roomID == "ch-general",
                            isHovered: false,
                            hoverAct: {},
                            accept: {},
                            decline: {}
                        ) { EmptyView() }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 3)
                        Divider()
                    }
                }
            }
        }
        for size in sizes {
            XCTAssertGreaterThan(size.width, 300)
            XCTAssertGreaterThan(size.height, 300)
        }
    }

    private func drawDirectChat() throws {
        let scenario = try SeedScenario.load("direct")
        let events = try scenario.events(chat: "dm-ann")
        let items = Fixture.items(events, isDirect: true)

        let suiteName = "courier.seed-direct.\(UUID().uuidString)"
        defer { UserDefaults.standard.removePersistentDomain(forName: suiteName) }
        let store = ScratchDefaults.suite(named: suiteName)!
        let preferences = ComposerPreferences(defaults: store)
        let app = AppModel(supervisor: EngineSupervisor(
            enginePath: "/nonexistent/vitruvian-courier-engine",
            dataDir: FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-courier-seed-direct"),
            environment: [:], launcher: FoundationProcessLauncher()))
        let conversation = ConversationModel(appModel: app, preferences: preferences)
        let directRow = try XCTUnwrap(scenario.inboxRows().first { $0.roomID == "dm-ann" })
        let composer = ComposerModel(sender: SnapshotMessageSender(), draftDelay: 0, sleep: { _ in },
                                     now: { Fixture.now })
        composer.open("dm-ann")
        composer.features = Fixture.features
        composer.network = "whatsapp"
        composer.text = "On my way!"

        let ui = MessageUI()
        let actions = VitruvianCourier.MessageActions(now: { Fixture.now })
        let recentItems = Array(items.suffix(8))
        let sizes = try Snapshot.render("seed-direct", width: 620) {
            VStack(spacing: 0) {
                ConversationHeader(row: directRow, networkName: "WhatsApp", conversation: conversation)
                Divider()
                VStack(spacing: 0) {
                    ForEach(recentItems) { item in
                        TimelineItemView(item: item, isSelected: false, showsSent: false, actions: actions, ui: ui)
                    }
                }
                .padding(14)
                Divider()
                ComposerView(
                    composer: composer,
                    preferences: preferences,
                    textHeight: .constant(ComposerTextView.minimumHeight),
                    menus: ComposerMenus(sendLater: {}, createPoll: {}, pollsUnavailable: nil)
                )
            }
        }
        for size in sizes {
            XCTAssertGreaterThan(size.width, 400)
            XCTAssertGreaterThan(size.height, 300)
        }
    }
}
