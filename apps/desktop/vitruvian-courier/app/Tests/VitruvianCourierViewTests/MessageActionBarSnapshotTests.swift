// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import MacTestSupport
import VitruvianCourierCore
import SwiftUI
import XCTest

@testable import VitruvianCourier

/// The selected message: its action bar on the bubble's corner, the add-reaction chip, and who reacted. A click (or the
/// arrow keys) selects a message, and only the selected one shows its bar, so these draw a row with `isSelected`; the
/// harness can't rest a pointer on a reaction chip, so `reactionCardOverride` opens a card. Look at message-bar-*:
/// beside a short bubble the bar sits on its outer side, level with it, and the message above stays readable; over a
/// wide one it sits on the top outer corner, inside the row; the card names who reacted.
@MainActor
final class MessageActionBarSnapshotTests: XCTestCase {
    private static let width: CGFloat = 700

    private func reaction(_ id: String, to target: String, key: String, ts minutesAgo: Int, sender: String,
                          name: String, mine: Bool = false) -> Event {
        Fixture.event(id, type: "m.reaction", mine: mine, ts: minutesAgo, content: [
            "m.relates_to": .object([
                "rel_type": .string("m.annotation"), "event_id": .string(target), "key": .string(key),
            ]),
        ], sender: mine ? nil : sender, name: name)
    }

    /// Where things were laid out, in the window (top-left origin): each message's row by its id, and each probed
    /// button of a row (`clickTargetProbe`): "bar/<title>", "add/<message>", "chip/<message>/<key>".
    private final class Frames {
        var byName: [String: CGRect] = [:]

        /// The selected message's action bar: all its buttons together. Nil when no bar is drawn.
        var bar: CGRect? {
            byName.filter { $0.key.hasPrefix("bar/") }.values
                .reduce(nil as CGRect?) { partial, next in partial.map { $0.union(next) } ?? next }
        }
    }

    private func timeline(_ events: [Event], selected: String, card: String? = nil, bottom: CGFloat = 14,
                          frames: Frames = Frames()) -> some View {
        let ui = MessageUI()
        let actions = VitruvianCourier.MessageActions(now: { Fixture.now })
        return VStack(spacing: 0) {
            ForEach(Fixture.items(events)) { item in
                TimelineItemView(item: item, isSelected: item.id == selected, showsSent: false, actions: actions,
                                 ui: ui)
                    .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frames.byName[item.id] = $0 }
            }
        }
        .padding(.horizontal, 14)
        .padding(.top, 40)
        .padding(.bottom, bottom)
        .environment(\.reactionCardOverride, card.map { ReactionCardOverride(messageID: selected, reactionKey: $0) })
        .environment(\.clickTargetProbe) { name, frame in frames.byName[name] = frame }
    }

    /// Draws the view to the PNGs (for a person to look at), then once more in a window of its own, and returns where
    /// its rows and buttons were laid out there, once `ready` holds (or after a few seconds).
    private func render<V: View>(_ name: String, ready: (Frames) -> Bool = { _ in true },
                                 _ view: (Frames) -> V) throws -> Frames {
        try Snapshot.render(name, width: Self.width) { view(Frames()) }
        let frames = Frames()
        let host = NSHostingView(rootView: view(frames).frame(width: Self.width).fixedSize(horizontal: false, vertical: true))
        let size = NSSize(width: Self.width, height: max(host.fittingSize.height, 1))
        let window = NSWindow(contentRect: NSRect(origin: NSPoint(x: -10_000, y: -10_000), size: size),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.contentView = host
        host.frame = NSRect(origin: .zero, size: size)
        window.orderFront(nil)
        defer { window.orderOut(nil); window.contentView = nil }
        let deadline = Date().addingTimeInterval(5)
        repeat {
            AppearanceSnapshot.settle(host)
        } while !ready(frames) && Date() < deadline
        return frames
    }

    /// The bar is drawn, every button of it has a size, and it lies inside the window.
    private func assertBarDrawn(_ frames: Frames, file: StaticString = #filePath, line: UInt = #line) throws -> CGRect {
        let bar = try XCTUnwrap(frames.bar, "the selected message shows its action bar", file: file, line: line)
        for (name, frame) in frames.byName where name.hasPrefix("bar/") {
            XCTAssertGreaterThan(frame.width, 0, "\(name) has a size", file: file, line: line)
            XCTAssertGreaterThan(frame.height, 0, "\(name) has a size", file: file, line: line)
        }
        XCTAssertGreaterThanOrEqual(bar.minX, 0, "the bar is inside the window", file: file, line: line)
        XCTAssertLessThanOrEqual(bar.maxX, Self.width, "the bar is inside the window", file: file, line: line)
        return bar
    }

    private func row(_ id: String, in frames: Frames, file: StaticString = #filePath, line: UInt = #line) throws -> CGRect {
        try XCTUnwrap(frames.byName[id], "row \(id) was laid out", file: file, line: line)
    }

    /// The key case: a short message from someone else. The bar is beside the bubble, not at the window's edge, and
    /// not over the message above.
    func testTheirShortMessageSelected() throws {
        let events = [
            Fixture.text("$h1", "Are we still on for the hike on Saturday?", mine: false, ts: 9),
            Fixture.text("$h2", "Hi!", mine: false, ts: 8),
            Fixture.text("$h3", "Yes, see you at eight.", mine: true, ts: 2),
        ]
        let frames = try render("message-bar-theirs-short", ready: { $0.bar != nil }) {
            timeline(events, selected: "$h2", frames: $0)
        }
        let bar = try assertBarDrawn(frames)
        let selected = try row("$h2", in: frames)
        XCTAssertGreaterThanOrEqual(bar.minY, selected.minY - 0.5, "the bar doesn't reach up over the message above")
        XCTAssertLessThan(bar.minX, Self.width / 2, "the bar is beside the short bubble, not at the window's far edge")
    }

    /// "Hi!" right under a longer message from the same sender: the bar goes beside "Hi!", and the message above
    /// stays readable.
    func testTheirShortMessageUnderTheirLongerOneSelected() throws {
        let events = [
            Fixture.text("$s1", "Are we still on for the hike on Saturday? I can drive if you need a lift.",
                         mine: false, ts: 9),
            Fixture.text("$s2", "Hi!", mine: false, ts: 8),
        ]
        let frames = try render("message-bar-theirs-short-after-same-sender", ready: { $0.bar != nil }) {
            timeline(events, selected: "$s2", frames: $0)
        }
        let bar = try assertBarDrawn(frames)
        let above = try row("$s1", in: frames)
        XCTAssertGreaterThanOrEqual(bar.minY, above.maxY - 0.5, "the longer message above stays readable")
        XCTAssertLessThan(bar.minX, Self.width / 2, "the bar is beside \"Hi!\", not at the window's far edge")
    }

    func testMyMessageSelected() throws {
        let events = [
            Fixture.text("$m1", "Are we still on for the hike on Saturday?", mine: false, ts: 9),
            Fixture.text("$m2", "Yes, see you at eight.", mine: true, ts: 3),
            Fixture.text("$m3", "On my way", mine: true, ts: 2),
        ]
        let frames = try render("message-bar-mine", ready: { $0.bar != nil }) {
            timeline(events, selected: "$m3", frames: $0)
        }
        let bar = try assertBarDrawn(frames)
        let selected = try row("$m3", in: frames)
        XCTAssertGreaterThanOrEqual(bar.minY, selected.minY - 0.5, "the bar doesn't reach up over the message above")
        // My bubble is at the trailing edge: the bar sits on its outer (leading) side, clear of it, not at the far edge.
        XCTAssertGreaterThan(bar.maxX, Self.width / 2, "the bar is beside my bubble, not at the window's far edge")
        XCTAssertLessThan(bar.maxX, Self.width - 60, "the bar is beside my bubble, not over it")
    }

    /// The events for the reaction card: three chips on "$c1", one of them mine, the first from twelve people.
    private func reactedEvents() -> [Event] {
        let names = ["Bo", "Cy", "Di", "Ed", "Flo", "Gus", "Hal", "Ivy", "Jo", "Kit", "Lou", "Max"]
        var events = [
            Fixture.text("$c0", "Who's coming to the picnic?", mine: true, ts: 30),
            Fixture.text("$c1", "Dinner at mine on Friday? I'll cook.", mine: false, ts: 20),
        ]
        for (index, name) in names.enumerated() {
            events.append(reaction("$cr\(index)", to: "$c1", key: "👍", ts: 19 - index % 5,
                                   sender: "@\(name.lowercased()):courier.local", name: "\(name) Example"))
        }
        events.append(reaction("$cm", to: "$c1", key: "❤️", ts: 12, sender: "", name: "", mine: true))
        events.append(reaction("$cb", to: "$c1", key: "❤️", ts: 11, sender: "@bo:courier.local", name: "Bo Example"))
        events.append(reaction("$cc", to: "$c1", key: "😂", ts: 10, sender: "@cy:courier.local", name: "Cy Example"))
        return events
    }

    /// The card open on the chip twelve people gave: "… and 2 others". The message is selected too, so its bar and
    /// the add-reaction chip after the chips show.
    func testReactionCardOnAChipTwelvePeopleGave() throws {
        let events = reactedEvents()
        let chips = try XCTUnwrap(Fixture.messages(events).first { $0.id == "$c1" }).reactions
        XCTAssertEqual(chips.map(\.count), [12, 2, 1])
        XCTAssertTrue(chips[0].summary(maxNames: 10).hasSuffix("2 others reacted with 👍"))
        let frames = try render("message-bar-reaction-card", ready: { $0.bar != nil }) {
            timeline(events, selected: "$c1", card: "👍", frames: $0)
        }
        _ = try assertBarDrawn(frames)
        for key in ["👍", "❤️", "😂"] {
            XCTAssertNotNil(frames.byName["chip/$c1/\(key)"], "the \(key) chip is drawn")
        }
        XCTAssertNotNil(frames.byName["add/$c1"], "the add-reaction chip comes after the chips")
    }

    /// A very short message, its bar right beside it: the card above the chip would cover the bar's first reactions,
    /// so it goes below the chip (ReactionCardPlacement). ("Ok": a longer one pushes the bar out past the card.)
    func testReactionCardGoesBelowTheChipToKeepOffTheBar() throws {
        var events = [
            Fixture.text("$w0", "Do you still have the spare poles?", mine: true, ts: 30),
            Fixture.text("$w1", "Ok", mine: false, ts: 20),
        ]
        for (index, name) in ["Bo", "Cy", "Di"].enumerated() {
            events.append(reaction("$wr\(index)", to: "$w1", key: "👍", ts: 19 - index,
                                   sender: "@\(name.lowercased()):courier.local", name: "\(name) Example"))
        }
        // The rule itself is ReactionCardPlacement's (MessageActionBarPlacementTests); here, that the row gives it
        // the bar to keep off, and where the card is then drawn. The card settles once it knows its own size.
        let cardName = "card/$w1/👍"
        let frames = try render("message-bar-reaction-card-below", ready: { frames in
            guard frames.bar != nil, let card = frames.byName[cardName], let chip = frames.byName["chip/$w1/👍"] else {
                return false
            }
            return card.height > 0 && card.minY >= chip.maxY
        }) {
            timeline(events, selected: "$w1", card: "👍", bottom: 110, frames: $0)
        }
        let bar = try assertBarDrawn(frames)
        let chip = try XCTUnwrap(frames.byName["chip/$w1/👍"], "the chip is drawn")
        XCTAssertFalse(bar.intersects(chip), "the bar keeps off the chip")
        let card = try XCTUnwrap(frames.byName[cardName], "the card is drawn")
        XCTAssertGreaterThan(card.width, 0, "the card has a size")
        XCTAssertGreaterThan(card.height, 0, "the card has a size")
        let above = CGRect(x: card.minX, y: chip.minY - ReactionCardPlacement.gap - card.height,
                           width: card.width, height: card.height)
        XCTAssertTrue(above.intersects(bar), "the case this test is for: the card above its chip would cover the bar")
        XCTAssertEqual(card.minY, chip.maxY + ReactionCardPlacement.gap, accuracy: 1, "the card hangs just below its chip")
        XCTAssertFalse(card.intersects(bar), "the card keeps off the bar")
        XCTAssertTrue(card.minX <= chip.midX && chip.midX <= card.maxX, "the card is over its chip, not elsewhere")
        XCTAssertGreaterThanOrEqual(card.minX, 0, "the card is inside the window")
        XCTAssertLessThanOrEqual(card.maxX, Self.width, "the card is inside the window")
    }

    /// The rows as the thread pane and the SwiftUI timeline stack them: a LazyVStack in a ScrollView, on white, each
    /// row's TimelineItemView with its `.id`, and its frame read as the SwiftUI timeline reads it
    /// (`onRowGeometryChange`). Not `.onGeometryChange` on the row: that hides the row's zIndex from the stack.
    private func lazyThread(_ events: [Event], selected: String, card: String?, frames: Frames) -> some View {
        let ui = MessageUI()
        let actions = VitruvianCourier.MessageActions(now: { Fixture.now })
        return ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(Fixture.items(events)) { item in
                    TimelineItemView(item: item, isSelected: item.id == selected, showsSent: false, actions: actions,
                                     ui: ui)
                        .id(item.id)
                        .onRowGeometryChange { $0.frame(in: .global) } action: { frames.byName[item.id] = $0 }
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 40)
        }
        .scrollIndicators(.never)
        .background(Color.white)
        .environment(\.reactionCardOverride, card.map { ReactionCardOverride(messageID: selected, reactionKey: $0) })
        .environment(\.clickTargetProbe) { name, frame in frames.byName[name] = frame }
    }

    /// Draws `view` light, `height` points tall, in a window of its own once `ready` holds (or after a few seconds),
    /// and returns the drawing. Layering comes out as on screen: for this test's drawings, `cacheDisplay` and the
    /// window server's own picture of the window (CGWindowListCreateImage) counted the same card pixels.
    private func drawing<V: View>(_ view: V, height: CGFloat, ready: () -> Bool) throws -> NSBitmapImageRep {
        _ = NSApplication.shared
        let size = NSSize(width: Self.width, height: height)
        let host = NSHostingView(rootView: view.frame(width: size.width, height: size.height))
        host.appearance = NSAppearance(named: .aqua)
        let window = NSWindow(contentRect: NSRect(origin: NSPoint(x: -10_000, y: -10_000), size: size),
                              styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = NSAppearance(named: .aqua)
        window.contentView = host
        host.frame = NSRect(origin: .zero, size: size)
        window.orderFront(nil)
        defer { window.orderOut(nil); window.contentView = nil }
        let deadline = Date().addingTimeInterval(5)
        repeat {
            AppearanceSnapshot.settle(host)
        } while !ready() && Date() < deadline
        AppearanceSnapshot.settle(host)
        window.displayIfNeeded()
        let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: bitmap)
        return bitmap
    }

    /// A pixel's colour as 8-bit sRGB components packed into one number (for counting colours).
    private func packedColour(_ bitmap: NSBitmapImageRep, _ x: Int, _ y: Int) -> Int {
        guard let colour = bitmap.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { return -1 }
        let r = Int((colour.redComponent * 255).rounded())
        let g = Int((colour.greenComponent * 255).rounded())
        let b = Int((colour.blueComponent * 255).rounded())
        return r << 16 | g << 8 | b
    }

    private func channelDistance(_ lhs: Int, _ rhs: Int) -> Int {
        [16, 8, 0].map { abs(((lhs >> $0) & 0xFF) - ((rhs >> $0) & 0xFF)) }.max() ?? 0
    }

    /// A selected message whose who-reacted card hangs below its chip, over the next message, stacked as the thread
    /// pane and the SwiftUI timeline stack rows (a LazyVStack): the card is drawn over the next message, not hidden
    /// under it. A stack draws later rows over earlier ones, so this holds only because the raised row lifts itself
    /// (MessageBubble's `.zIndex(isRaised ? 1 : 0)`).
    func testAReactionCardReachingOverTheNextMessageIsDrawnAboveIt() throws {
        // As in testReactionCardGoesBelowTheChipToKeepOffTheBar: a message above, so the selected one's bar sits
        // beside it and the card goes below its chip; then a long message below, for the card to reach over.
        var events = [
            Fixture.text("$z0", "Do you still have the spare poles?", mine: true, ts: 30),
            Fixture.text("$z1", "Ok", mine: false, ts: 20),
            Fixture.text("$z2", String(repeating: "The trail closes at sunset, so leave the car park by half past two. ",
                                       count: 4), mine: false, ts: 10),
        ]
        for (index, name) in ["Bo", "Cy", "Di"].enumerated() {
            events.append(reaction("$zr\(index)", to: "$z1", key: "👍", ts: 19 - index,
                                   sender: "@\(name.lowercased()):courier.local", name: "\(name) Example"))
        }
        let height: CGFloat = 360
        let cardName = "card/$z1/👍"
        let withCard = Frames()
        let shown = try drawing(lazyThread(events, selected: "$z1", card: "👍", frames: withCard), height: height) {
            guard withCard.bar != nil, withCard.byName["$z2"] != nil, let card = withCard.byName[cardName],
                  let chip = withCard.byName["chip/$z1/👍"] else { return false }
            return card.height > 0 && card.minY >= chip.maxY
        }
        let plainFrames = Frames()
        let plain = try drawing(lazyThread(events, selected: "$z1", card: nil, frames: plainFrames), height: height) {
            plainFrames.bar != nil && plainFrames.byName["$z2"] != nil
        }

        let card = try XCTUnwrap(withCard.byName[cardName], "the card is drawn")
        let chip = try XCTUnwrap(withCard.byName["chip/$z1/👍"], "the chip is drawn")
        let next = try row("$z2", in: withCard)
        XCTAssertEqual(try row("$z2", in: plainFrames).minY, next.minY, accuracy: 0.5,
                       "the card changes nothing about where the rows go")
        XCTAssertGreaterThanOrEqual(card.minY, chip.maxY, "the card hangs below its chip (above, it would cover the bar): card \(card) chip \(chip) bar \(String(describing: withCard.bar))")
        let overlap = card.intersection(next)
        XCTAssertGreaterThan(overlap.height, 20, "the card reaches down over the next message (\(card), \(next))")

        // Under the card, the next message's bubble is the commonest colour in the plain drawing other than the
        // background (sampled at the row's far right, which a bubble from someone else never reaches). The bubble is
        // opaque, so on those pixels the drawing with the card shows whichever of the two is on top.
        let scale = CGFloat(plain.pixelsWide) / Self.width
        XCTAssertEqual(shown.pixelsWide, plain.pixelsWide)
        let background = packedColour(plain, plain.pixelsWide - 3, Int(next.midY * scale))
        let xs = Int((overlap.minX * scale).rounded(.up)) ..< Int((overlap.maxX * scale).rounded(.down))
        let ys = Int((overlap.minY * scale).rounded(.up)) ..< Int((overlap.maxY * scale).rounded(.down))
        var plainColours: [(x: Int, y: Int, colour: Int)] = []
        var counts: [Int: Int] = [:]
        for y in ys {
            for x in xs {
                let colour = packedColour(plain, x, y)
                plainColours.append((x, y, colour))
                if channelDistance(colour, background) > 2 { counts[colour, default: 0] += 1 }
            }
        }
        let bubble = try XCTUnwrap(counts.max { $0.value < $1.value }?.key, "the next message draws under the card")
        var bubblePixels = 0
        var covered = 0
        for pixel in plainColours where pixel.colour == bubble {
            bubblePixels += 1
            if channelDistance(packedColour(shown, pixel.x, pixel.y), bubble) > 25 { covered += 1 }
        }
        XCTAssertGreaterThan(bubblePixels, 200, "the next message's bubble lies under the card")
        XCTAssertGreaterThan(
            covered, 20,
            "the card (its words) is drawn over the next message's bubble, not under it: \(covered) of \(bubblePixels) pixels"
        )
    }

    /// A message nearly as wide as the timeline: no room beside it, so the bar sits over its top corner, straddling
    /// the row's top edge (the table timeline makes room for a bar that overhangs its row), inside it side to side.
    func testTheirLongMessageSelected() throws {
        let long = "The trail closes at sunset, so we should leave the car park by half past two at the latest. "
            + "Bring water, a warm layer, and something to eat at the top; the café there shuts early on Saturdays."
        let events = [
            Fixture.text("$l1", "Plan for Saturday:", mine: false, ts: 9),
            Fixture.text("$l2", long, mine: false, ts: 8),
        ]
        let frames = try render("message-bar-theirs-long", ready: { $0.bar != nil }) {
            timeline(events, selected: "$l2", frames: $0)
        }
        let bar = try assertBarDrawn(frames)
        let selected = try row("$l2", in: frames)
        XCTAssertLessThan(bar.minY, selected.minY, "no room beside the bubble: the bar rises over the row's top edge")
        XCTAssertGreaterThan(bar.maxY, selected.minY, "the bar sits on the row's top corner, not wholly above it")
        XCTAssertLessThanOrEqual(bar.maxY, selected.maxY + 0.5, "the bar is inside the row")
        XCTAssertGreaterThanOrEqual(bar.minX, selected.minX - 0.5, "the bar is inside the row")
        XCTAssertLessThanOrEqual(bar.maxX, selected.maxX + 0.5, "the bar is inside the row")
    }

    /// Nothing selected: no bar, no add-reaction chip and no tint on any row (pointing at a message shows nothing).
    func testNothingSelectedShowsNoBar() throws {
        let events = [
            Fixture.text("$n1", "Are we still on for the hike on Saturday?", mine: false, ts: 9),
            Fixture.text("$n2", "Yes, see you at eight.", mine: true, ts: 3),
        ]
        let frames = try render("message-bar-none") { timeline(events, selected: "", frames: $0) }
        XCTAssertNotNil(frames.byName["$n1"], "the rows were laid out")
        XCTAssertNotNil(frames.byName["$n2"], "the rows were laid out")
        XCTAssertNil(frames.bar, "nothing is selected: no action bar")
    }
}
