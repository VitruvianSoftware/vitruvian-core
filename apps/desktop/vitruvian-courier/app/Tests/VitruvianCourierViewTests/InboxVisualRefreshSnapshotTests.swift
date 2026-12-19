// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import SwiftUI
import VitruvianCourierCore
import XCTest

@testable import VitruvianCourier

/// The inbox's Beeper-style refresh, drawn light and dark to PNGs for a person to look at: composite group avatars,
/// network tiles, two-line previews with the thread glyph, the pinned tiles, the header buttons, the search chips.
@MainActor
final class InboxVisualRefreshSnapshotTests: XCTestCase {
    private var suites: [String] = []

    override func tearDown() async throws {
        for name in suites { ScratchDefaults.suite(named: name)?.removePersistentDomain(forName: name) }
        suites = []
    }

    private func defaults() -> UserDefaults {
        let name = "courier.refresh.\(UUID().uuidString)"
        suites.append(name)
        return ScratchDefaults.suite(named: name)!
    }

    private func offlineApp() -> AppModel {
        AppModel(supervisor: EngineSupervisor(
            enginePath: "/nonexistent/vitruvian-courier-engine",
            dataDir: FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-courier-snapshots"),
            environment: [:], launcher: FoundationProcessLauncher()))
    }

    private func threadRow(_ id: String, _ name: String, direct: Bool, mine: Bool, preview: String) -> InboxRow {
        InboxRow(roomID: id, network: "slack", name: name, avatarPath: "", isDirect: direct, lastTS: Fixture.millis(30),
                 preview: preview, previewKind: .text, previewMine: mine, unread: 0, muted: false,
                 previewInThread: true)
    }

    func testRowsWithGroupAvatarsAndTwoLinePreviews() throws {
        let app = offlineApp()
        let prefs = InboxPreferences(defaults: defaults())
        let inbox = InboxModel(appModel: app, preferences: prefs)
        let style = RowStyle(prefs)
        let threeMember = Fixture.row(
            "!1",
            "Eddie Stecker, Kent Hua, GitHub",
            network: "slack",
            direct: false,
            ts: 5,
            preview: "Merged the pull request for the new pipeline and the deploy is now running",
            unread: 3,
            memberPreview: [
                RowMember(userID: "@eddie", name: "Eddie Stecker"),
                RowMember(userID: "@kent", name: "Kent Hua"),
                RowMember(userID: "@gh", name: "GitHub"),
            ]
        )
        let fiveMember = Fixture.row(
            "!1b",
            "Eddie Stecker, Kent Hua, GitHub, Alice Smith, Bob Jones",
            network: "slack",
            direct: false,
            ts: 12,
            preview: "All green on main",
            unread: 1
        )
        let customGroup = Fixture.row("!5", "Weekend Hikers", network: "signal", direct: false, ts: 60 * 24 * 3,
                                      preview: "Who has the map?")
        inbox.setKnownMembers([
            GroupTitleMember(userID: "@eddie", name: "Eddie Stecker"),
            GroupTitleMember(userID: "@kent", name: "Kent Hua"),
            GroupTitleMember(userID: "@gh", name: "GitHub", isBot: true),
            GroupTitleMember(userID: "@alice", name: "Alice Smith"),
            GroupTitleMember(userID: "@bob", name: "Bob Jones"),
        ], for: "!1b")
        let rows = [
            threeMember,
            fiveMember,
            Fixture.row("!2", "#data-science", network: "slack", direct: false, ts: 60 * 30,
                        preview: "Model eval finished. Accuracy is up two points on the holdout set."),
            Fixture.row("!3", "#general", network: "slack", direct: false, ts: 60 * 40, preview: "Lunch at noon?"),
            Fixture.row("!4", "Ann & Bo", network: "whatsapp", direct: false, ts: 60 * 26,
                        preview: "See you there", mine: true, status: .seen),
            customGroup,
            Fixture.row("!6", "Ann Example", network: "telegram", ts: 60 * 24 * 20, preview: "Thanks!"),
            Fixture.row("!7", "Dee Example", network: "imessage", ts: 60 * 24 * 500, preview: "Happy new year"),
            threadRow("!8", "Ann Example", direct: true, mine: false, preview: "Can you look at this thread?"),
            threadRow("!9", "Dev Chat, Ops Chat", direct: false, mine: true, preview: "Replying inside the thread"),
        ]
        let probes = Probes()
        check(try Snapshot.render("inbox-refresh-rows", width: 340) {
            VStack(spacing: 0) {
                ForEach(rows, id: \.roomID) { row in
                    InboxRowView(row: row, displayTitleOverride: inbox.displayTitle(for: row),
                                 networkName: row.network, now: Fixture.now, style: style,
                                 isSelecting: false, isSelected: false, isHovered: false, hoverAct: {}, accept: {},
                                 decline: {}) { EmptyView() }
                        .probed("row/\(row.roomID)", in: probes)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 3)
                    Divider()
                }
            }
        })
        var compact = style
        compact.compact = true
        check(try Snapshot.render("inbox-refresh-rows-compact", width: 340) {
            VStack(spacing: 0) {
                ForEach(rows.prefix(3), id: \.roomID) { row in
                    InboxRowView(row: row, displayTitleOverride: inbox.displayTitle(for: row),
                                 networkName: row.network, now: Fixture.now, style: compact,
                                 isSelecting: false, isSelected: false, isHovered: false, hoverAct: {}, accept: {},
                                 decline: {}) { EmptyView() }
                        .probed("compact/\(row.roomID)", in: probes)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 3)
                }
            }
        })
        assertDrawn(rows.map { "row/\($0.roomID)" } + rows.prefix(3).map { "compact/\($0.roomID)" },
                    in: probes, width: 340)
        for id in rows.prefix(3).map(\.roomID) {
            let full = try XCTUnwrap(probes.frames["row/\(id)"])
            let small = try XCTUnwrap(probes.frames["compact/\(id)"])
            XCTAssertLessThanOrEqual(small.height, full.height, "the compact row \(id) is never taller than the full one")
        }
    }

    func testChannelsAreToldApartByColour() {
        let names = ["#data-science", "#general", "#random", "#eng", "#design"]
        let colours = Set(names.map { GroupCompositeAvatar.channelColor($0).description })
        XCTAssertEqual(colours.count, names.count, "channels get their own colour")
    }

    /// The inbox's small pieces, drawn for a person to look at, and each one checked to be there, at a real size and
    /// inside the space it was given: group avatars, network tiles, pinned tiles, the header buttons and the search
    /// chips.
    func testInboxPiecesAreDrawnAtTheirSizeInsideTheirSpace() throws {
        let probes = Probes()

        let names = ["Eddie Stecker, Kent Hua, GitHub", "Ann & Bo", "#data-science", "#general", "Weekend Hikers"]
        check(try Snapshot.render("group-avatars", width: 360) {
            HStack(spacing: 16) {
                ForEach(Array(names.enumerated()), id: \.offset) { index, name in
                    VStack(spacing: 6) {
                        ChatAvatar(row: Fixture.row("!g", name, direct: false, ts: 1, preview: ""), size: 48)
                            .frame(width: 48, height: 48)
                            .probed("avatar48/\(index)", in: probes)
                        ChatAvatar(row: Fixture.row("!g", name, direct: false, ts: 1, preview: ""), size: 28)
                            .frame(width: 28, height: 28)
                            .probed("avatar28/\(index)", in: probes)
                    }
                }
            }
            .padding(12)
        })
        assertDrawn(names.indices.flatMap { ["avatar48/\($0)", "avatar28/\($0)"] }, in: probes, width: 360)

        // Wide enough for every network's tile in one line, so none is pushed out of the picture.
        let networks = NetworkTile.knownNetworks
        let tilesWidth = CGFloat(networks.count) * 26 + CGFloat(networks.count - 1) * 8 + 24 + 20
        check(try Snapshot.render("network-tiles", width: tilesWidth) {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 8) {
                    ForEach(networks, id: \.self) {
                        NetworkBadge(network: $0, name: $0, size: 26).probed("tinted/\($0)", in: probes)
                    }
                }
                HStack(spacing: 8) {
                    ForEach(networks, id: \.self) {
                        NetworkBadge(network: $0, name: $0, size: 26, tinted: false).probed("plain/\($0)", in: probes)
                    }
                }
                HStack(spacing: 14) {
                    ForEach(["slack", "whatsapp", "facebook"], id: \.self) { net in
                        Circle().fill(Color.gray.opacity(0.4)).frame(width: 40, height: 40)
                            .overlay(alignment: .bottomTrailing) {
                                NetworkBadge(network: net, name: net, size: 16, ringed: true)
                                    .probed("ringed/\(net)", in: probes)
                                    .offset(x: 4, y: 4)
                            }
                    }
                }
            }
            .padding(12)
        })
        assertDrawn(networks.flatMap { ["tinted/\($0)", "plain/\($0)"] }, in: probes, width: tilesWidth)
        for network in networks {
            for key in ["tinted/\(network)", "plain/\(network)"] {
                let frame = try XCTUnwrap(probes.frames[key])
                XCTAssertEqual(frame.width, 26, accuracy: 0.5, "\(key) is the size it was asked for")
                XCTAssertEqual(frame.height, 26, accuracy: 0.5, "\(key) is the size it was asked for")
            }
        }
        for network in ["slack", "whatsapp", "facebook"] {
            let ringed = try XCTUnwrap(probes.frames["ringed/\(network)"], "\(network)'s ringed badge was never laid out")
            XCTAssertGreaterThan(ringed.width, 16, "the ring round \(network)'s badge takes room of its own")
        }

        let pinned = [
            Fixture.row("!1", "Eddie Stecker, Kent Hua, GitHub", network: "slack", direct: false, ts: 5, preview: "x", unread: 1),
            Fixture.row("!2", "#data-science", network: "slack", direct: false, ts: 5, preview: "x"),
            Fixture.row("!3", "Ann Example", network: "whatsapp", ts: 5, preview: "x"),
            Fixture.row("!4", "Eddie Stecker", network: "telegram", ts: 5, preview: "x"),
        ]
        check(try Snapshot.render("pinned-tiles", width: 330) {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 84, maximum: 112), spacing: 6)], spacing: 6) {
                ForEach(pinned, id: \.roomID) { row in
                    PinnedChat(row: row, networkName: row.network, isOpen: row.roomID == "!3", isSelected: false,
                               showsBadge: true, tinted: true)
                        .probed("pinned/\(row.roomID)", in: probes)
                }
            }
            .padding(10)
        })
        let pinnedKeys = pinned.map { "pinned/\($0.roomID)" }
        assertDrawn(pinnedKeys, in: probes, width: 330)
        let tiles = pinnedKeys.compactMap { probes.frames[$0] }
        for (index, tile) in tiles.enumerated() {
            for other in tiles[(index + 1)...] {
                XCTAssertFalse(tile.insetBy(dx: 0.5, dy: 0.5).intersects(other), "pinned tiles overlap: \(tile) \(other)")
            }
        }

        let model = InboxModel(appModel: offlineApp(), preferences: InboxPreferences(defaults: defaults()))
        check(try Snapshot.render("header-buttons", width: 340) {
            HStack(spacing: 8) {
                Text("Inbox").font(.headline)
                Spacer()
                InboxHeaderButtons(inbox: model).probed("headerButtons", in: probes)
            }
            .padding(10)
        })
        assertDrawn(["headerButtons"], in: probes, width: 340 - 10)

        let search = SearchModel(appModel: offlineApp(), recents: RecentSearches(defaults: defaults()), open: { _ in })
        search.filters.chatType = "dm"
        let recent = [
            Fixture.row("!1", "Eddie Stecker, Kent Hua, GitHub", network: "slack", direct: false, ts: 5, preview: "x"),
            Fixture.row("!2", "Ann Example", network: "whatsapp", ts: 6, preview: "x"),
        ]
        check(try Snapshot.render("search-chips-and-empty", width: 560) {
            VStack(alignment: .leading, spacing: 8) {
                SearchFilterBar(search: search, accounts: []).probed("searchChips", in: probes)
                SearchNoticeView(notice: .welcomeInChat, clearFilters: {}, retry: {}, scopeName: "Ann Example")
                    .probed("searchNotice", in: probes)
                RecentChatsList(rows: recent) { _ in }.probed("recentChats", in: probes)
            }
            .padding(14)
        })
        assertDrawn(["searchChips", "searchNotice", "recentChats"], in: probes, width: 560 - 14)
    }

    func testConversationHeaderBarHairlineAndTopMessageClearance() throws {
        let store = defaults()
        let app = offlineApp()
        let inboxPreferences = InboxPreferences(defaults: store)
        let composerPreferences = ComposerPreferences(defaults: store)
        let inbox = InboxModel(appModel: app, preferences: inboxPreferences)
        let conversation = ConversationModel(appModel: app, preferences: composerPreferences)
        final class NoPasteboard: TextPasteboard {
            func setString(_: String) {}
        }
        let messageActions = MessageActionsModel(
            conversation: conversation,
            appModel: app,
            preferences: composerPreferences,
            pasteboard: NoPasteboard()
        )
        let scheduled = ScheduledModel(appModel: app)
        let focus = MessageFocus()
        let groupRow = Fixture.row(
            "!grp-header",
            "Eddie Stecker, Kent Hua, GitHub",
            network: "slack",
            direct: false,
            ts: 5,
            preview: "Merged PR #42",
            memberPreview: [
                RowMember(userID: "@eddie", name: "Eddie Stecker"),
                RowMember(userID: "@kent", name: "Kent Hua"),
                RowMember(userID: "@gh", name: "GitHub"),
            ]
        )
        let events = [
            Fixture.text(
                "$k1",
                "First message below the header",
                mine: false,
                ts: 20,
                sender: "@kent:courier.local",
                name: "Kent Hua"
            ),
            Fixture.text("$k2", "Got it, thanks!", mine: true, ts: 10),
        ]
        let items = Fixture.items(events, isDirect: false)
        conversation.setSnapshotStateForTesting(roomID: "!grp-header", items: items, row: groupRow)

        var probedFrames: [String: CGRect] = [:]
        check(try Snapshot.render("conversation-header-clearance", width: 560, height: 280) {
            ConversationView(
                conversation: conversation,
                composer: conversation.composer,
                inbox: inbox,
                messageActions: messageActions,
                scheduled: scheduled,
                preferences: composerPreferences,
                thread: conversation.thread,
                focus: focus,
                appModel: app
            )
            .environment(\.liquidGlass, false)
            .environment(\.conversationLayoutProbe) { name, frame in
                probedFrames[name] = frame
            }
        })

        let headerFrame = try XCTUnwrap(probedFrames["headerOverlay"], "production chatTopHeaderOverlay frame should be reported")
        let firstMessageFrame = try XCTUnwrap(probedFrames["item/$k1"], "first message frame should be reported")
        XCTAssertGreaterThanOrEqual(headerFrame.height, PaneHeaderMetrics.stripHeight)
        XCTAssertGreaterThanOrEqual(
            firstMessageFrame.minY,
            headerFrame.maxY,
            "first message (\(firstMessageFrame)) must start at or below header bottom (\(headerFrame.maxY))"
        )
    }

    func testConversationScrollTargetsLandBelowHeader() throws {
        // Verify normalized anchor math for both top-aligned and centered modes (including tall items).
        let topAnchor = ConversationView.headerClearedScrollAnchor(
            headerInset: 48.5,
            viewportHeight: 220,
            itemHeight: 36,
            preferCenter: false
        )
        XCTAssertEqual(topAnchor.y * (220 - 36), 48.5 + ConversationView.timelineVerticalPadding, accuracy: 0.5)

        let tallAnchor = ConversationView.headerClearedScrollAnchor(
            headerInset: 76,
            viewportHeight: 220,
            itemHeight: 200,
            preferCenter: true
        )
        XCTAssertEqual(tallAnchor.y, 0, "tall items fall back to top alignment rather than extending under the header")

        try verifyConversationScrollTargets(engine: .table)
        try verifyConversationScrollTargets(engine: .swiftui)
    }

    private func verifyConversationScrollTargets(engine: TimelineEngine) throws {
        let store = defaults()
        let app = offlineApp()
        let inboxPreferences = InboxPreferences(defaults: store)
        let composerPreferences = ComposerPreferences(defaults: store)
        composerPreferences.timelineEngine = engine
        let inbox = InboxModel(appModel: app, preferences: inboxPreferences)
        let conversation = ConversationModel(appModel: app, preferences: composerPreferences)
        final class NoPasteboard: TextPasteboard {
            func setString(_: String) {}
        }
        let messageActions = MessageActionsModel(
            conversation: conversation,
            appModel: app,
            preferences: composerPreferences,
            pasteboard: NoPasteboard()
        )
        let scheduled = ScheduledModel(appModel: app)
        let focus = MessageFocus()

        let groupRow = Fixture.row(
            "!grp-scroll",
            "Eddie Stecker, Kent Hua, GitHub",
            network: "slack",
            direct: false,
            ts: 5,
            preview: "Message 20",
            memberPreview: [
                RowMember(userID: "@eddie", name: "Eddie Stecker"),
                RowMember(userID: "@kent", name: "Kent Hua"),
                RowMember(userID: "@gh", name: "GitHub"),
            ]
        )
        let baseEvents: [Event] = (1 ... 20).map { idx in
            let minutesAgo = 40 - idx
            let body = idx == 4
                ? "Unread thread root message #4 with extra context so we can verify clearance"
                : "Conversation message #\(idx)"
            return Fixture.text(
                "$m\(idx)",
                body,
                mine: idx % 2 == 0,
                ts: minutesAgo,
                sender: idx % 2 == 0 ? nil : "@kent:courier.local",
                name: "Kent Hua"
            )
        }
        conversation.setSnapshotStateForTesting(
            roomID: "!grp-scroll",
            items: Fixture.items(baseEvents, isDirect: false),
            row: groupRow,
            hasOlder: true
        )

        var frames: [String: CGRect] = [:]
        let rootView = ConversationView(
            conversation: conversation,
            composer: conversation.composer,
            inbox: inbox,
            messageActions: messageActions,
            scheduled: scheduled,
            preferences: composerPreferences,
            thread: conversation.thread,
            focus: focus,
            appModel: app
        )
        .environment(\.liquidGlass, false)
        .environment(\.conversationLayoutProbe) { name, frame in
            frames[name] = frame
        }

        // The pinning after opening is cut short (and put back afterwards), and each step below waits until the view's
        // delayed scroll corrections have all run rather than for a fixed time. Corrections left over from an earlier
        // view must be done first, so the waits below only see this view's.
        let pinDuration = ConversationView.pinToBottomDuration
        ConversationView.pinToBottomDuration = 0.2
        defer { ConversationView.pinToBottomDuration = pinDuration }
        drainUntil(timeout: 5) { ConversationView.pendingScrollCorrectionsForTesting == 0 }

        let size = NSSize(width: 900, height: 280)
        let host = NSHostingView(rootView: rootView)
        let window = NSWindow(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.contentView = host
        host.frame = NSRect(origin: .zero, size: size)
        window.setFrameOrigin(NSPoint(x: -10_000, y: -10_000))
        window.orderFrontRegardless()
        defer {
            window.orderOut(nil)
            window.contentView = nil
        }

        func pump(for interval: TimeInterval = 0.08, until condition: (() -> Bool)? = nil) {
            let deadline = Date().addingTimeInterval(interval)
            while Date() < deadline {
                RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
                host.layoutSubtreeIfNeeded()
                if condition?() == true { break }
            }
        }

        /// Waits until the view has scheduled its delayed scroll corrections and every one of them has run, then lets
        /// the probes take the final layout.
        func pumpUntilScrollCorrectionsRan() {
            var sawPending = false
            pump(for: 5) {
                if ConversationView.pendingScrollCorrectionsForTesting > 0 { sawPending = true }
                return sawPending && ConversationView.pendingScrollCorrectionsForTesting == 0
            }
            pump(for: 0.05)
        }

        // Wait until the initial pinning to the bottom has finished cleanly.
        pumpUntilScrollCorrectionsRan()
        let scrollView = try XCTUnwrap(host.first(NSScrollView.self), "ConversationView must host an NSScrollView")

        // 1. restoreAnchor: scroll to top so ProgressView appears and captures restoreAnchor = "$m1", then prepend older messages.
        for _ in 0 ..< 4 {
            if let docView = scrollView.documentView {
                let docBounds = docView.bounds
                let topPoint = docView.isFlipped
                    ? NSPoint(x: 0, y: docBounds.minY - scrollView.contentInsets.top)
                    : NSPoint(x: 0, y: max(docBounds.minY, docBounds.maxY + scrollView.contentInsets.bottom - scrollView.contentView.bounds.height))
                scrollView.contentView.scroll(to: topPoint)
                scrollView.reflectScrolledClipView(scrollView.contentView)
            }
            pump(for: 0.12)
            if frames["item/$m1"] != nil { break }
        }
        conversation.setSnapshotItemsForTesting(Fixture.items(baseEvents, isDirect: false), hasOlder: true)
        pump(for: 0.15)
        let prePrependM1 = try XCTUnwrap(frames["item/$m1"], "pre-prepend $m1 must be laid out")
        let olderEvents: [Event] = (1 ... 5).map { idx in
            Fixture.text(
                "$old\(idx)",
                "Older history message #\(idx)",
                mine: false,
                ts: 100 - idx,
                sender: "@eddie:courier.local",
                name: "Eddie Stecker"
            )
        }
        conversation.setSnapshotItemsForTesting(Fixture.items(olderEvents + baseEvents, isDirect: false), hasOlder: false)
        pump(for: 0.25)

        let baseHeader = try XCTUnwrap(frames["headerOverlay"], "headerOverlay frame must be measured")
        let restoredAnchorFrame = try XCTUnwrap(frames["item/$m1"], "restored anchor message $m1 must be laid out")
        XCTAssertGreaterThanOrEqual(
            restoredAnchorFrame.minY,
            baseHeader.maxY - 0.5,
            "restoreAnchor target ($m1) must land below the header (\(baseHeader.maxY)), got \(restoredAnchorFrame)"
        )
        if composerPreferences.timelineEngine == .table {
            XCTAssertEqual(
                restoredAnchorFrame.minY,
                prePrependM1.minY,
                accuracy: 1.0,
                "prepend on table engine must keep $m1 at the same vertical offset (\(prePrependM1.minY)), got \(restoredAnchorFrame)"
            )
        } else {
            XCTAssertLessThanOrEqual(
                restoredAnchorFrame.minY,
                baseHeader.maxY + ConversationView.timelineVerticalPadding + 16,
                "restoreAnchor target ($m1) must land near the top below the header, got \(restoredAnchorFrame)"
            )
        }

        // 1b. Older messages that join without a scroll of the person's asking (a page the network answered later, read
        // by `readEarlier`): the model names the message that was first, and the view keeps the person on it. Here
        // there is no older page to ask for (hasOlder is false), so no ProgressView set restoreAnchor.
        for _ in 0 ..< 4 {
            if let docView = scrollView.documentView {
                let docBounds = docView.bounds
                let topPoint = docView.isFlipped
                    ? NSPoint(x: 0, y: docBounds.minY - scrollView.contentInsets.top)
                    : NSPoint(x: 0, y: max(docBounds.minY, docBounds.maxY + scrollView.contentInsets.bottom - scrollView.contentView.bounds.height))
                scrollView.contentView.scroll(to: topPoint)
                scrollView.reflectScrolledClipView(scrollView.contentView)
            }
            pump(for: 0.12)
            if frames["item/$old1"] != nil { break }
        }
        let prePrependOld1 = try XCTUnwrap(frames["item/$old1"], "pre-prepend $old1 must be laid out")
        let evenOlderEvents: [Event] = (1 ... 5).map { idx in
            Fixture.text(
                "$older\(idx)",
                "Earlier history message #\(idx)",
                mine: false,
                ts: 200 - idx,
                sender: "@eddie:courier.local",
                name: "Eddie Stecker"
            )
        }
        conversation.setEarlierAnchorForTesting("$old1")
        conversation.setSnapshotItemsForTesting(Fixture.items(evenOlderEvents + olderEvents + baseEvents, isDirect: false), hasOlder: false)
        pump(for: 0.25)
        // (ts is minutes ago: 200 is older than everything, so these rows sort above $old1.) The view took the anchor
        // (an unanchored view leaves it for the next taker) and put its message back below the header.
        XCTAssertNil(conversation.takeEarlierAnchor(), "the view must have used the earlier-history anchor")
        let arrivedAnchorFrame = try XCTUnwrap(frames["item/$old1"], "the anchor $old1 must be laid out")
        XCTAssertGreaterThanOrEqual(
            arrivedAnchorFrame.minY, baseHeader.maxY - 0.5,
            "the earlier-history anchor ($old1) must land below the header (\(baseHeader.maxY)), got \(arrivedAnchorFrame)"
        )
        if composerPreferences.timelineEngine == .table {
            XCTAssertEqual(
                arrivedAnchorFrame.minY,
                prePrependOld1.minY,
                accuracy: 1.0,
                "earlier-history prepend on table engine must keep $old1 at the same vertical offset (\(prePrependOld1.minY)), got \(arrivedAnchorFrame)"
            )
        } else {
            XCTAssertLessThanOrEqual(
                arrivedAnchorFrame.minY, baseHeader.maxY + ConversationView.timelineVerticalPadding + 16,
                "the earlier-history anchor ($old1) must stay near the top below the header, got \(arrivedAnchorFrame)"
            )
        }

        // 2. Jump-to-message (scrollToMessageRequest).
        conversation.scrollToMessageForTesting("$m2")
        pumpUntilScrollCorrectionsRan()
        let jumpedMessageFrame = try XCTUnwrap(frames["item/$m2"], "jumped message $m2 must be laid out")
        XCTAssertGreaterThanOrEqual(
            jumpedMessageFrame.minY,
            baseHeader.maxY - 0.5,
            "jump-to-message target ($m2) must land below the header (\(baseHeader.maxY)), got \(jumpedMessageFrame)"
        )

        // 3. Jump-to-unread (showNextUnreadThread with ThreadRepliesBanner visible in chatTopHeaderOverlay).
        conversation.setUnreadThreadsForTesting([
            UnreadThread(rootID: "$m4", unread: 2, unreadMentionsMe: false, firstUnreadID: "$r1"),
        ])
        pump(for: 0.15)
        let bannerHeader = try XCTUnwrap(frames["headerOverlay"], "headerOverlay with unread banner must be measured")
        XCTAssertGreaterThan(
            bannerHeader.height,
            PaneHeaderMetrics.stripHeight + 10,
            "ThreadRepliesBanner must enlarge chatTopHeaderOverlay"
        )
        conversation.showNextUnreadThread()
        pumpUntilScrollCorrectionsRan()
        let unreadRootFrame = try XCTUnwrap(frames["item/$m4"], "unread thread root $m4 must be laid out")
        XCTAssertGreaterThanOrEqual(
            unreadRootFrame.minY,
            bannerHeader.maxY - 0.5,
            "jump-to-unread target ($m4) must land below the header+banner (\(bannerHeader.maxY)), got \(unreadRootFrame)"
        )
    }

    /// Runs the main run loop until `condition` holds, or `timeout` seconds have passed.
    private func drainUntil(timeout: TimeInterval, _ condition: () -> Bool) {
        let deadline = Date().addingTimeInterval(timeout)
        while !condition(), Date() < deadline {
            RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
        }
    }

    private func check(_ sizes: [NSSize], file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertEqual(sizes.count, 2, file: file, line: line)
        for size in sizes { XCTAssertGreaterThan(size.height, 10, file: file, line: line) }
    }

    /// Every probe in `names` was laid out, with a real size, and inside the `width` it had: nothing missing, empty or
    /// cut off at a side.
    private func assertDrawn(_ names: [String], in probes: Probes, width: CGFloat,
                             file: StaticString = #filePath, line: UInt = #line) {
        for name in names {
            guard let frame = probes.frames[name] else {
                XCTFail("\(name) was never laid out", file: file, line: line)
                continue
            }
            XCTAssertGreaterThan(frame.width, 0, "\(name) has no width", file: file, line: line)
            XCTAssertGreaterThan(frame.height, 0, "\(name) has no height", file: file, line: line)
            XCTAssertGreaterThanOrEqual(frame.minX, -0.5, "\(name) is cut off on the left: \(frame)", file: file, line: line)
            XCTAssertGreaterThanOrEqual(frame.minY, -0.5, "\(name) is cut off at the top: \(frame)", file: file, line: line)
            XCTAssertLessThanOrEqual(frame.maxX, width + 0.5, "\(name) is cut off on the right: \(frame)",
                                     file: file, line: line)
        }
    }
}

/// Where each probed piece was laid out in the last render, in the rendered view's points.
@MainActor
private final class Probes {
    var frames: [String: CGRect] = [:]
}

private extension View {
    /// Records this view's frame in `probes` under `name` whenever it is laid out (as ConversationView reports its
    /// own frames to `conversationLayoutProbe`).
    @MainActor
    func probed(_ name: String, in probes: Probes) -> some View {
        onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame in
            probes.frames[name] = frame
        }
    }
}
