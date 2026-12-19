// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import VitruvianCourierCore
import SwiftUI
import XCTest

@testable import VitruvianCourier

/// The Settings window's look: the Labs tag, the sidebar's icon tiles, and the Notifications pane with each setting on its
/// own row. Look at settings-labs-badge-*, settings-sidebar-tiles-* and settings-notifications-pane-*.
@MainActor
final class SettingsPolishSnapshotTests: XCTestCase {
    private var previousEnhancedUserInterface: Any?
    private static let enhancedUserInterface = "AXEnhancedUserInterface"

    /// SwiftUI builds its accessibility tree (the real controls and texts) only when asked to.
    override func setUp() async throws {
        _ = NSApplication.shared
        let getter = NSSelectorFromString("accessibilityAttributeValue:")
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        previousEnhancedUserInterface = NSApp.perform(getter, with: Self.enhancedUserInterface)?
            .takeUnretainedValue() as? NSNumber ?? false
        NSApp.perform(setter, with: true, with: Self.enhancedUserInterface)
    }

    override func tearDown() async throws {
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        NSApp.perform(setter, with: previousEnhancedUserInterface ?? false, with: Self.enhancedUserInterface)
    }

    /// `view` in a window of its own, laid out and settled. The caller lets go of the window (`contentView = nil`).
    private func hosted<V: View>(_ view: V, size: NSSize) -> (NSWindow, NSView) {
        let host = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(origin: NSPoint(x: -10_000, y: -10_000), size: size),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        host.frame = NSRect(origin: .zero, size: size)
        window.makeKeyAndOrderFront(nil)
        AppearanceSnapshot.settle(host)
        return (window, host)
    }

    private func nodes(in root: NSView) -> [AnyObject] {
        let attribute = NSSelectorFromString("accessibilityAttributeValue:")
        func children(of element: AnyObject) -> [AnyObject] {
            var list: [AnyObject] = (element.accessibilityChildren?() ?? []).map { $0 as AnyObject }
            if element.responds(to: attribute),
               let raw = element.perform(attribute, with: NSAccessibility.Attribute.children.rawValue as NSString)?
               .takeUnretainedValue() as? [AnyObject] {
                for item in raw where !list.contains(where: { $0 === item }) { list.append(item) }
            }
            return list
        }
        func walk(_ element: AnyObject) -> [AnyObject] { [element] + children(of: element).flatMap(walk) }
        return walk(root)
    }

    /// Every word the drawn view offers to accessibility: each element's label, title and value.
    private func texts(in root: NSView) -> [String] {
        nodes(in: root).flatMap { node -> [String] in
            let label: String? = node.accessibilityLabel?() ?? nil
            let title: String? = node.accessibilityTitle?() ?? nil
            var found = [label, title].compactMap { $0 }
            if let object = node as? NSObject, object.responds(to: NSSelectorFromString("accessibilityValue")) {
                switch object.value(forKey: "accessibilityValue") {
                case let text as String: found.append(text)
                case let text as NSAttributedString: found.append(text.string)
                default: break
                }
            }
            return found.filter { !$0.isEmpty }
        }
    }

    /// How far apart the strongest and weakest of red, green and blue are, over every opaque pixel of `name`-`suffix`.png:
    /// 0 for greys, large for a coloured pixel.
    private func greatestChroma(of name: String, suffix: String) throws -> Int {
        let url = Snapshot.directory.appendingPathComponent("\(name)-\(suffix).png")
        let bitmap = try XCTUnwrap(NSBitmapImageRep(data: Data(contentsOf: url)))
        var greatest = 0
        for y in 0 ..< bitmap.pixelsHigh {
            for x in 0 ..< bitmap.pixelsWide {
                guard let color = bitmap.colorAt(x: x, y: y)?.usingColorSpace(.deviceRGB), color.alphaComponent > 0.5
                else { continue }
                let channels = [color.redComponent, color.greenComponent, color.blueComponent]
                greatest = max(greatest, Int(((channels.max() ?? 0) - (channels.min() ?? 0)) * 255))
            }
        }
        return greatest
    }

    /// "Labs" says "experimental", not "problem": secondary text on a faint fill, whatever the accent colour is.
    func testLabsTagIsNeutralInLightAndDark() throws {
        let sizes = try Snapshot.render("settings-labs-badge", width: 120, height: 32) {
            HStack { SettingBadgeView(badge: .labs) }.padding(6).tint(.red)
        }
        XCTAssertEqual(sizes.count, 2)
        for suffix in ["light", "dark"] {
            XCTAssertLessThan(try greatestChroma(of: "settings-labs-badge", suffix: suffix), 24,
                              "the Labs tag takes a colour in \(suffix) mode")
        }
    }

    /// Each sidebar row's tile shows a real symbol: a misspelt SF Symbol name draws an empty coloured square, which
    /// nothing else would notice. (That every row has its own colour is SettingsSidebarTests' check.)
    func testEverySidebarTileShowsARealSymbol() throws {
        for item in SettingsSidebar.items {
            XCTAssertNotNil(NSImage(systemSymbolName: item.symbolName, accessibilityDescription: nil),
                            "\(item.pane)'s tile symbol \(item.symbolName) is not an SF Symbol: the tile would be empty")
        }
        try Snapshot.render("settings-sidebar-tiles", width: 240) {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(SettingsSidebar.items) { item in
                    HStack(spacing: 9) {
                        SettingsIconTile(symbolName: item.symbolName, color: item.tile.color)
                        Text(item.title)
                        Spacer()
                    }
                }
            }
            .padding(12)
        }
    }

    /// Notifications: the sound pickers are rows of their own under their toggle, and the delay has its footnote.
    func testNotificationsPaneSnapshotWithAlertOffAndFootnote() throws {
        let suite = "courier.snapshots.settings-polish.\(UUID().uuidString)"
        let defaults = try XCTUnwrap(ScratchDefaults.suite(named: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let preferences = NotificationPreferences(defaults: defaults)
        preferences.messageNotificationsEnabled = false
        let lifecycle = SystemLifecycleModel(
            loginItemService: SnapshotLoginItemService(),
            biometricService: SnapshotBiometricService(),
            defaults: try XCTUnwrap(ScratchDefaults.suite(named: "\(suite).lifecycle"))
        )
        try Snapshot.render("settings-notifications-pane", width: 720, height: 900) {
            NotificationsSettingsPane(preferences: preferences, accounts: [], lifecycle: lifecycle)
        }
        let (window, host) = hosted(NotificationsSettingsPane(preferences: preferences, accounts: [], lifecycle: lifecycle),
                                    size: NSSize(width: 720, height: 900))
        defer { window.contentView = nil }
        // The first two pop-up menus, top down, are the two sounds of Alert Types (the pane's first section): direct
        // messages, whose alert is off, so its sound is greyed out; then groups, whose alert is on. Found as
        // accessibility pop-up buttons, as VoiceOver finds them: SwiftUI's pickers are not always NSPopUpButtons.
        let popUps = nodes(in: host)
            .filter { ($0.accessibilityRole?() ?? nil) == .popUpButton }
            .reduce(into: [AnyObject]()) { list, node in if !list.contains(where: { $0 === node }) { list.append(node) } }
            .map { (node: $0, frame: $0.accessibilityFrame?() ?? .zero) }
            .filter { !$0.frame.isEmpty }
            .sorted { $0.frame.maxY > $1.frame.maxY }
        XCTAssertGreaterThanOrEqual(popUps.count, 2, "the two sound pickers are drawn")
        if popUps.count >= 2 {
            XCTAssertFalse(popUps[0].node.isAccessibilityEnabled?() ?? true,
                           "direct messages' alert is off: its sound picker is greyed out")
            XCTAssertTrue(popUps[1].node.isAccessibilityEnabled?() ?? false,
                          "group chats' alert is on: its sound picker can be used")
        }
        let shown = texts(in: host)
        XCTAssertTrue(shown.contains { $0.contains(NotificationPreferences.delayFootnote) },
                      "the delay has its footnote; drawn: \(shown)")
    }

    /// The switch keeps its colour in a window that is not in front (these windows are never shown, so none is key):
    /// the system's own switch is grey and white there, which is what made "on" and "off" look alike. Look at
    /// settings-switch-on-* and settings-switch-off-*.
    func testSwitchKeepsItsColourWhenOnEvenInAWindowNotInFront() throws {
        for (name, isOn) in [("settings-switch-on", true), ("settings-switch-off", false)] {
            let sizes = try Snapshot.render(name, width: 160, height: 40) {
                SettingsSwitchRow("Switch", isOn: .constant(isOn))
                    .tint(.blue)
                    .padding(8)
            }
            XCTAssertEqual(sizes.count, 2)
            for suffix in ["light", "dark"] {
                let chroma = try greatestChroma(of: name, suffix: suffix)
                if isOn {
                    XCTAssertGreaterThan(chroma, 120, "an 'on' switch is grey in \(suffix) mode")
                } else {
                    XCTAssertLessThan(chroma, 24, "an 'off' switch takes a colour in \(suffix) mode")
                }
            }
        }
    }

    /// The card at the top of the sidebar, with the longest text it shows, fits the sidebar's width without cutting
    /// the count short. Look at settings-account-card-*.
    func testAccountCardShowsItsFullTextAtSidebarWidth() throws {
        let accounts = (0 ..< 10).map { Account(network: "net\($0)", displayName: "N", flows: [], state: .connected) }
        let card = SettingsAccountCard.make(accounts: accounts)
        XCTAssertEqual(card.title, "10 accounts")
        var pressed = 0
        let sizes = try Snapshot.render("settings-account-card", width: 244) {
            SettingsAccountCardView(card: card) { pressed += 1 }.padding(12)
        }
        XCTAssertEqual(sizes.count, 2)
        let font = NSFont.systemFont(ofSize: NSFont.preferredFont(forTextStyle: .subheadline).pointSize, weight: .semibold)
        let titleWidth = (card.title as NSString).size(withAttributes: [.font: font]).width
        // The card is 244 wide, less 12 either side, 10 either side inside, the 34 picture, 10 and 6 of gaps, the chevron.
        // The sidebar list adds its own insets, so the real room is narrower than the card's frame suggests: "10 accounts
        // connected" measured under the old bound here and was still cut short on screen. Keep a wide margin.
        XCTAssertLessThan(titleWidth, 100, "the card's title no longer fits")
        XCTAssertEqual(pressed, 0, "drawing the card doesn't press it")
    }

    /// Pressing the card runs its action (the sidebar opens Accounts with it), once per press. Pressed as VoiceOver or
    /// a click would, through the drawn button, not by calling the closure it was given.
    func testAccountCardRunsItsActionWhenPressed() throws {
        var pressed = 0
        let (window, host) = hosted(SettingsAccountCardView(card: SettingsAccountCard.make(accounts: [])) { pressed += 1 },
                                    size: NSSize(width: 244, height: 80))
        defer { window.contentView = nil }
        XCTAssertEqual(pressed, 0, "drawing the card doesn't press it")
        let button = try XCTUnwrap(nodes(in: host).first { node in
            let role: NSAccessibility.Role? = node.accessibilityRole?() ?? nil
            return role == .button && node.accessibilityPerformPress != nil
        }, "the card is a button")
        XCTAssertTrue(button.accessibilityPerformPress?() ?? false)
        XCTAssertTrue(button.accessibilityPerformPress?() ?? false)
        XCTAssertEqual(pressed, 2)
    }
}
