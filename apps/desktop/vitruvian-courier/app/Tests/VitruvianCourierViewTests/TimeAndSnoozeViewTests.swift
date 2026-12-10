// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import SwiftUI
import VitruvianCourierCore
import XCTest

@testable import VitruvianCourier

/// The time field in Remind Me, Send Later and Snooze; Snooze's sheet, menu and Snoozed icon; the "Away" chip on a
/// label in the space bar; and Dismiss All Reminders in the Reminders header.
@MainActor
final class TimeAndSnoozeViewTests: XCTestCase {
    private var suites: [String] = []
    private var previousEnhancedUI: NSNumber = false

    override func setUp() async throws {
        _ = NSApplication.shared
        // SwiftUI builds its accessibility tree only for an assistive client: the tests read the views through it.
        let attribute = "AXEnhancedUserInterface"
        let getter = NSSelectorFromString("accessibilityAttributeValue:")
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        previousEnhancedUI = NSApp.perform(getter, with: attribute)?.takeUnretainedValue() as? NSNumber ?? false
        NSApp.perform(setter, with: true, with: attribute)
    }

    override func tearDown() async throws {
        let attribute = "AXEnhancedUserInterface"
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        NSApp.perform(setter, with: previousEnhancedUI, with: attribute)
        AppLockGate.shared.resetForTesting()
        for suite in suites { ScratchDefaults.suite(named: suite)?.removePersistentDomain(forName: suite) }
        suites = []
    }

    private func defaults() -> UserDefaults {
        let name = "courier.time-snooze.\(UUID().uuidString)"
        suites.append(name)
        return ScratchDefaults.suite(named: name)!
    }

    private func offlineApp() -> AppModel {
        AppModel(supervisor: EngineSupervisor(
            enginePath: "/nonexistent/vitruvian-courier-engine",
            dataDir: FileManager.default.temporaryDirectory.appendingPathComponent("vitruvian-courier-time-snooze"),
            environment: [:], launcher: FoundationProcessLauncher()))
    }

    private func inboxModel() -> InboxModel {
        InboxModel(appModel: offlineApp(), preferences: InboxPreferences(defaults: defaults()))
    }

    private func host<V: View>(_ view: V, size: NSSize = NSSize(width: 360, height: 420)) -> (NSWindow, NSHostingView<V>) {
        let hosting = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        window.contentView = hosting
        hosting.frame = NSRect(origin: .zero, size: size)
        pump(hosting, in: window)
        return (window, hosting)
    }

    private func pump(_ hosting: NSView, in window: NSWindow) {
        for _ in 0 ..< 20 {
            RunLoop.main.run(mode: .default, before: Date(timeIntervalSinceNow: 0.004))
            hosting.layoutSubtreeIfNeeded()
        }
        window.displayIfNeeded()
    }

    private func nodes(in root: NSView) -> [AnyObject] {
        let attrSelector = NSSelectorFromString("accessibilityAttributeValue:")
        func children(of element: AnyObject) -> [AnyObject] {
            var list: [AnyObject] = (element.accessibilityChildren?() ?? []).map { $0 as AnyObject }
            if element.responds(to: attrSelector),
               let unmanaged = element.perform(attrSelector, with: NSAccessibility.Attribute.children.rawValue as NSString),
               let raw = unmanaged.takeUnretainedValue() as? [AnyObject] {
                for item in raw where !list.contains(where: { $0 === item }) { list.append(item) }
            }
            return list
        }
        func walk(_ element: AnyObject) -> [AnyObject] { [element] + children(of: element).flatMap(walk) }
        return walk(root) + root.descendants(where: { _ in true })
    }

    private func text(_ object: AnyObject?) -> String? {
        if let attributed = object as? NSAttributedString { return attributed.string.isEmpty ? nil : attributed.string }
        if let string = object as? String { return string.isEmpty ? nil : string }
        return nil
    }

    private func strings(in root: NSView) -> [String] {
        var found: [String] = []
        let attrSelector = NSSelectorFromString("accessibilityAttributeValue:")
        for node in nodes(in: root) {
            for name in ["accessibilityLabel", "accessibilityTitle", "accessibilityValue", "accessibilityHelp"] {
                let selector = NSSelectorFromString(name)
                if node.responds(to: selector), let value = text(node.perform(selector)?.takeUnretainedValue()) {
                    found.append(value)
                }
            }
            for attribute: NSAccessibility.Attribute in [.value, .title, .description, .help] where node.responds(to: attrSelector) {
                if let value = text(node.perform(attrSelector, with: attribute.rawValue as NSString)?.takeUnretainedValue()) {
                    found.append(value)
                }
            }
        }
        return found
    }

    private func identifiers(in root: NSView) -> Set<String> {
        Set(nodes(in: root).compactMap { $0.accessibilityIdentifier?() }.filter { !$0.isEmpty })
    }

    // MARK: - The time field

    func testTheFieldHasBeepersPlaceholder() throws {
        let (window, hosted) = host(TimePhraseField(text: .constant(""), now: { Fixture.now }))
        defer { window.contentView = nil }
        let field = try XCTUnwrap(hosted.descendants { $0 is NSTextField }.compactMap { $0 as? NSTextField }
            .first { $0.isEditable })
        let placeholder = field.placeholderString ?? field.placeholderAttributedString?.string
        XCTAssertEqual(placeholder, "When? (try typing something like “tomorrow at 9”)")
        XCTAssertFalse(identifiers(in: hosted).contains("timePhrase.preview"), "nothing typed, no line")
        XCTAssertFalse(identifiers(in: hosted).contains("timePhrase.problem"))
    }

    func testTheLineUnderTheFieldShowsWhatWasUnderstood() {
        let (window, hosted) = host(TimePhraseField(text: .constant("tomorrow at 9"), now: { Fixture.now }))
        defer { window.contentView = nil }
        XCTAssertTrue(identifiers(in: hosted).contains("timePhrase.preview"))
        let shown = strings(in: hosted)
        XCTAssertTrue(shown.contains { $0.contains("9:00") }, "the resolved time: \(shown)")
        XCTAssertFalse(identifiers(in: hosted).contains("timePhrase.problem"))
    }

    func testTheLineSaysCouldntUnderstandThat() {
        let (window, hosted) = host(TimePhraseField(text: .constant("gibberish"), now: { Fixture.now }))
        defer { window.contentView = nil }
        XCTAssertTrue(identifiers(in: hosted).contains("timePhrase.problem"))
        XCTAssertTrue(strings(in: hosted).contains("Couldn’t understand that"))
        XCTAssertFalse(identifiers(in: hosted).contains("timePhrase.preview"))
    }

    func testRemindMeSendLaterAndSnoozeAllTakeATypedTime() {
        let inbox = inboxModel()
        let request = ReminderRequest(ids: ["!a"])

        let (reminderWindow, reminder) = host(CustomReminderSheet(request: request, inbox: inbox))
        defer { reminderWindow.contentView = nil }
        XCTAssertTrue(identifiers(in: reminder).contains("timePhrase.field"), "Remind Me ▸ Custom…")

        let composer = ComposerModel(sender: SnapshotMessageSender(), draftDelay: 0, sleep: { _ in }, now: { Fixture.now })
        composer.open(Fixture.room)
        composer.features = Fixture.features
        composer.text = "See you there"
        let (laterWindow, later) = host(SendLaterPicker(composer: composer, preferences: ComposerPreferences(defaults: defaults()),
                                                       done: {}, now: Fixture.now))
        defer { laterWindow.contentView = nil }
        XCTAssertTrue(identifiers(in: later).contains("timePhrase.field"), "Send Later")

        let (snoozeWindow, snooze) = host(SnoozeSheet(request: request, inbox: inbox, now: Fixture.now))
        defer { snoozeWindow.contentView = nil }
        XCTAssertTrue(identifiers(in: snooze).contains("timePhrase.field"), "Snooze")

        let (popoverWindow, popover) = host(RemindPopoverContent(inbox: inbox, ui: InboxUI(), done: {}))
        defer { popoverWindow.contentView = nil }
        XCTAssertTrue(identifiers(in: popover).contains("timePhrase.field"), "the ⌘L popover")
    }

    func testTheSnoozeSheetOffersThePresets() {
        let (window, hosted) = host(SnoozeSheet(request: ReminderRequest(ids: ["!a"]), inbox: inboxModel(),
                                                now: Fixture.now))
        defer { window.contentView = nil }
        let shown = strings(in: hosted)
        for title in ["In an Hour", "Tomorrow Morning", "Next Week"] {
            XCTAssertTrue(shown.contains { $0.hasPrefix(title) }, "\(title) in \(shown)")
        }
        XCTAssertTrue(shown.contains("Snooze"))
    }

    // MARK: - Snoozing from the menus

    func testTheChatMenuOpensTheSnoozeSheet() {
        let app = offlineApp()
        let inbox = InboxModel(appModel: app, preferences: InboxPreferences(defaults: defaults()))
        let lifecycle = SystemLifecycleModel(loginItemService: SnapshotLoginItemService(),
                                             biometricService: SnapshotBiometricService(), defaults: defaults())
        let spaces = SpacesModel(appModel: app, inbox: inbox, lifecycle: lifecycle)
        let actions = ChatMenuActions(inbox: inbox, spaces: spaces, ui: InboxUI(), ids: ["!a"], showsKeys: false)
        XCTAssertNil(inbox.snoozeRequest)
        actions.run(.snooze)
        XCTAssertEqual(inbox.snoozeRequest?.ids, ["!a"])
    }

    // MARK: - The space bar

    private struct SpaceBarHost: View {
        @ObservedObject var spaces: SpacesModel
        @ObservedObject var inbox: InboxModel
        let labels: LabelsModel

        var body: some View { SpaceBar(spaces: spaces, inbox: inbox, labels: labels) }
    }

    private func spaceBar(_ inbox: InboxModel, app: AppModel) -> (NSWindow, NSHostingView<SpaceBarHost>, SpacesModel) {
        let lifecycle = SystemLifecycleModel(loginItemService: SnapshotLoginItemService(),
                                             biometricService: SnapshotBiometricService(), defaults: defaults())
        let spaces = SpacesModel(appModel: app, inbox: inbox, lifecycle: lifecycle)
        let labels = LabelsModel(appModel: app, lifecycle: lifecycle)
        spaces.setSpacesForTesting([
            Space(spaceID: "inbox", kind: .builtin, title: "Inbox", chats: 4),
            Space(spaceID: "label:1", kind: .label, title: "Work", labelID: 1, color: 2, icon: "briefcase", chats: 2),
            Space(spaceID: "label:2", kind: .label, title: "Family", labelID: 2, color: 3, icon: "heart", chats: 2),
        ])
        let (window, hosted) = host(SpaceBarHost(spaces: spaces, inbox: inbox, labels: labels),
                                    size: NSSize(width: 60, height: 320))
        return (window, hosted, spaces)
    }

    func testALabelThatIsAwayWearsTheAwayChip() {
        let app = offlineApp()
        let inbox = InboxModel(appModel: app, preferences: InboxPreferences(defaults: defaults()))
        var away = LabelSchedule()
        away.away = true
        inbox.preferences.labelSchedules.set(away, for: 1)
        let (window, hosted, _) = spaceBar(inbox, app: app)
        defer { window.contentView = nil }
        let shown = strings(in: hosted)
        XCTAssertTrue(shown.contains { $0.hasPrefix("Work") && $0.contains("Away") }, "Work is away: \(shown)")
        XCTAssertFalse(shown.contains { $0.hasPrefix("Family") && $0.contains("Away") }, "Family has no schedule: \(shown)")
        XCTAssertFalse(shown.contains { $0.hasPrefix("Inbox") && $0.contains("Away") })
    }

    func testTheAwayChipFollowsTheScheduleAndOnlyLabelsWearIt() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "America/Los_Angeles")!
        let label = Space(spaceID: "label:1", kind: .label, title: "Work", labelID: 1)
        let schedules = LabelSchedules()
        let tuesdayNoon = calendar.date(from: DateComponents(year: 2026, month: 12, day: 1, hour: 12))!
        let tuesdayNight = calendar.date(from: DateComponents(year: 2026, month: 12, day: 1, hour: 21))!
        XCTAssertFalse(SpaceBar.isAway(label, schedules: schedules, now: tuesdayNoon, calendar: calendar))
        var work = LabelSchedule()
        work.activeHoursEnabled = true
        schedules.set(work, for: 1)
        XCTAssertFalse(SpaceBar.isAway(label, schedules: schedules, now: tuesdayNoon, calendar: calendar), "inside 9 to 5")
        XCTAssertTrue(SpaceBar.isAway(label, schedules: schedules, now: tuesdayNight, calendar: calendar), "after 5")
        let account = Space(spaceID: "account:wa", kind: .account, title: "WhatsApp", network: "whatsapp", labelID: 1)
        XCTAssertFalse(SpaceBar.isAway(account, schedules: schedules, now: tuesdayNight, calendar: calendar))
    }

    func testTheSnoozedIconIsOnTheBarWhileAChatIsSnoozed() {
        let app = offlineApp()
        let inbox = InboxModel(appModel: app, preferences: InboxPreferences(defaults: defaults()))
        let (window, hosted, _) = spaceBar(inbox, app: app)
        defer { window.contentView = nil }
        XCTAssertFalse(strings(in: hosted).contains { $0.hasPrefix("Snoozed") }, "nothing is snoozed")

        let chat = InboxRow(roomID: "!a", network: "whatsapp", name: "Ann", avatarPath: "", isDirect: true, lastTS: 1,
                            preview: "hi", previewKind: .text, previewMine: false, unread: 0, muted: false)
        inbox.preferences.snooze.snooze([chat], until: Date().addingTimeInterval(3600))
        pump(hosted, in: window)
        let shown = strings(in: hosted)
        XCTAssertTrue(shown.contains { $0.hasPrefix("Snoozed") && $0.contains("1 chat") }, "\(shown)")
        XCTAssertEqual(SpaceBar.snoozedSpace(count: 3).spaceID, SnoozeStore.spaceID)
    }

    func testASpacesBadgeLeavesOutItsSnoozedChats() {
        let app = offlineApp()
        let inbox = InboxModel(appModel: app, preferences: InboxPreferences(defaults: defaults()))
        let lifecycle = SystemLifecycleModel(loginItemService: SnapshotLoginItemService(),
                                             biometricService: SnapshotBiometricService(), defaults: defaults())
        let spaces = SpacesModel(appModel: app, inbox: inbox, lifecycle: lifecycle)
        let labels = LabelsModel(appModel: app, lifecycle: lifecycle)
        spaces.setSpacesForTesting([Space(spaceID: "inbox", kind: .builtin, title: "Inbox", chats: 4, unreadChats: 3,
                                          attentionChats: 3)])
        let (window, hosted) = host(SpaceBarHost(spaces: spaces, inbox: inbox, labels: labels),
                                    size: NSSize(width: 60, height: 200))
        defer { window.contentView = nil }
        XCTAssertTrue(strings(in: hosted).contains { $0.hasPrefix("Inbox") && $0.contains("3 unread") }, "\(strings(in: hosted))")

        let chat = InboxRow(roomID: "!a", network: "whatsapp", name: "Ann", avatarPath: "", isDirect: true, lastTS: 1,
                            preview: "hi", previewKind: .text, previewMine: false, unread: 2, muted: false)
        inbox.preferences.snooze.snooze([chat], until: Date().addingTimeInterval(3600))
        pump(hosted, in: window)
        let shown = strings(in: hosted)
        XCTAssertTrue(shown.contains { $0.hasPrefix("Inbox") && $0.contains("2 unread") }, "the snoozed chat is taken off: \(shown)")
        XCTAssertFalse(shown.contains { $0.hasPrefix("Inbox") && $0.contains("3 unread") })
    }

    // MARK: - Still findable

    func testASearchResultForASnoozedChatSaysSnoozed() {
        let chat = InboxRow(roomID: "!a", network: "whatsapp", name: "Ann", avatarPath: "", isDirect: true, lastTS: Fixture.millis(5),
                            preview: "hi", previewKind: .text, previewMine: false, unread: 0, muted: false)
        func text(snoozed: Bool) -> [String] {
            let (window, hosted) = host(SearchRowView(item: .chat(chat), isSelected: false, networkName: { _ in "WhatsApp" },
                                                       isSnoozed: { snoozed && $0 == "!a" }),
                                        size: NSSize(width: 380, height: 60))
            defer { window.contentView = nil }
            return strings(in: hosted)
        }
        XCTAssertTrue(text(snoozed: true).contains { $0.contains("Snoozed") })
        XCTAssertFalse(text(snoozed: false).contains { $0.contains("Snoozed") })
    }

    // MARK: - A typed time is read when it is confirmed

    private final class Clock: @unchecked Sendable {
        var now = Date(timeIntervalSince1970: 1_800_000_000)
    }

    func testInTwoHoursIsTwoHoursFromWhenItIsConfirmedNotWhenTheSheetOpened() {
        let clock = Clock()
        let opened = clock.now
        XCTAssertEqual(SnoozeSheet.typedTime("in 2 hours", at: opened), opened.addingTimeInterval(7200))
        // Half an hour passes with the sheet open: the same words, read when the button is pressed.
        clock.now = clock.now.addingTimeInterval(1800)
        XCTAssertEqual(SnoozeSheet.typedTime("in 2 hours", at: clock.now), opened.addingTimeInterval(1800 + 7200))
        XCTAssertNil(SnoozeSheet.typedTime("yesterday", at: clock.now), "a time that has gone is not confirmed")
        XCTAssertNil(SnoozeSheet.typedTime("", at: clock.now))
        // The sheet reads its clock for the field's preview too, so the line and the result agree.
        let (window, hosted) = host(SnoozeSheet(request: ReminderRequest(ids: ["!a"]), inbox: inboxModel(), now: opened,
                                                clock: { clock.now }, initialTyped: "in 2 hours"))
        defer { window.contentView = nil }
        XCTAssertTrue(identifiers(in: hosted).contains("timePhrase.preview"))
    }

    // MARK: - The inbox

    func testARowShowsItsSnoozeHintInPlaceOfThePreview() {
        let chat = InboxRow(roomID: "!a", network: "whatsapp", name: "Ann", avatarPath: "", isDirect: true,
                            lastTS: Fixture.millis(10), preview: "See you at the station", previewKind: .text,
                            previewMine: false, unread: 1, muted: false)
        let style = RowStyle(InboxPreferences(defaults: defaults()))
        func rowText(hint: String?) -> String {
            let (window, hosted) = host(InboxRowView(
                row: chat, snoozeHint: hint, networkName: "WhatsApp", now: Fixture.now, style: style,
                isSelecting: false, isSelected: false, isHovered: false, hoverAct: {}, accept: {}, decline: {}
            ) { EmptyView() }, size: NSSize(width: 340, height: 70))
            defer { window.contentView = nil }
            return strings(in: hosted).joined(separator: " | ")
        }
        let back = rowText(hint: "Back from snooze")
        XCTAssertTrue(back.contains("Back from snooze"), back)
        XCTAssertFalse(back.contains("See you at the station"), "the hint takes the preview's place: \(back)")
        XCTAssertTrue(rowText(hint: nil).contains("See you at the station"))
    }

    func testTheRemindersHeaderOffersDismissAll() {
        let inbox = inboxModel()
        let (inboxWindow, plain) = host(InboxHeaderButtons(inbox: inbox), size: NSSize(width: 200, height: 40))
        defer { inboxWindow.contentView = nil }
        XCTAssertFalse(strings(in: plain).contains("Dismiss All Reminders"), "not in the inbox")

        inbox.query = InboxQuery(space: "reminders")
        let (window, hosted) = host(InboxHeaderButtons(inbox: inbox), size: NSSize(width: 200, height: 40))
        defer { window.contentView = nil }
        XCTAssertTrue(strings(in: hosted).contains("Dismiss All Reminders"), "\(strings(in: hosted))")
    }

    // MARK: - The label's schedule

    func testTheLabelWindowShowsTheScheduleControls() {
        let schedules = LabelSchedules()
        let (window, hosted) = host(LabelScheduleSection(labelID: 4, schedules: schedules), size: NSSize(width: 400, height: 320))
        defer { window.contentView = nil }
        let found = identifiers(in: hosted)
        for id in ["labelSchedule.activeHours", "labelSchedule.away", "labelSchedule.mentions"] {
            XCTAssertTrue(found.contains(id), "\(id) in \(found)")
        }
        let shown = strings(in: hosted)
        XCTAssertTrue(shown.contains("Active hours"))
        XCTAssertTrue(shown.contains("Away"))
        XCTAssertTrue(shown.contains("Mentions notify while away"))
        XCTAssertFalse(shown.contains("Monday"), "the days show only with Active hours on")
        XCTAssertTrue(shown.contains { $0.contains("several labels") && $0.contains("any one of them") },
                      "the two-label rule is explained: \(shown)")

        var work = LabelSchedule()
        work.activeHoursEnabled = true
        schedules.set(work, for: 5)
        let (daysWindow, days) = host(LabelScheduleSection(labelID: 5, schedules: schedules), size: NSSize(width: 400, height: 320))
        defer { daysWindow.contentView = nil }
        XCTAssertTrue(strings(in: days).contains("Monday"), "the days: \(strings(in: days))")
    }
}
