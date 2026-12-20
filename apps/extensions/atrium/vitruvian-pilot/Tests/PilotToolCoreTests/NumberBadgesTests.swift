// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import CoreGraphics
import Foundation
import FreefallClient
import FreefallCore
import PilotToolCore
import XCTest

/// Patch 008: "show numbers" draws every badge at once, on its own layer.
final class NumberBadgesTests: XCTestCase {
    /// `n` controls in rows of ten, 40 x 20 points each.
    func controls(_ n: Int) -> [(n: Int, frame: CGRect)] {
        (1...n).map { i in (i, CGRect(x: 100 + Double(i % 10) * 60, y: 100 + Double(i / 10) * 40, width: 40, height: 20)) }
    }

    func testEveryControlGetsABadgeThatOutlivesTheBoardsDrawings() {
        let items = NumberBadges.items(controls(60), fields: [], start: 10, life: 60)
        XCTAssertEqual(items.map(\.spec.step), (1...60).map { $0 }, "all 60, not the board's 12 a turn")
        XCTAssertEqual(Set(items.map(\.id)).count, 60)
        for it in items {
            XCTAssertEqual(it.spec.shape, .step)
            XCTAssertFalse(it.keep, "a badge fades: it holds none of the 8 kept slots")
            XCTAssertEqual(it.until, 10 + it.drawTime + 60, accuracy: 0.001, "60 s, not the board's 6")
        }
        // As `step K #K` places it: on the control's left edge.
        let first = items[0], frame = controls(1)[0].frame
        XCTAssertEqual(first.place.anchor.x, frame.minX - 4, accuracy: 0.001)
        XCTAssertEqual(first.place.anchor.y, frame.midY, accuracy: 0.001)
    }

    func testBadgesOnAPackedToolbarDoNotHideEachOther() {
        // Chrome's toolbar: small buttons side by side (20 points apart, less
        // than a 26-point badge), and the address field with a button inside
        // it on the same left edge. On each left edge, every badge after the
        // first covered the one before.
        var bar = (1...10).map { i in (n: i, frame: CGRect(x: 100 + Double(i) * 20, y: 40, width: 20, height: 28)) }
        bar.append((11, CGRect(x: 400, y: 40, width: 600, height: 28)))
        bar.append((12, CGRect(x: 400, y: 44, width: 20, height: 20)))
        let items = NumberBadges.items(bar, fields: [], start: 0, life: 60)
        XCTAssertEqual(items.count, 12)
        for (i, a) in items.enumerated() {
            for b in items[(i + 1)...] {
                XCTAssertFalse(a.place.rect.insetBy(dx: 1, dy: 1).intersects(b.place.rect),
                               "badge \(a.spec.step!) and \(b.spec.step!) overlap")
            }
        }
        // Room to spare: the left edge, as `step K #K` places it.
        let roomy = NumberBadges.items([(1, CGRect(x: 100, y: 100, width: 80, height: 20)),
                                        (2, CGRect(x: 300, y: 100, width: 80, height: 20))], fields: [], start: 0, life: 60)
        XCTAssertEqual(roomy.map(\.place.anchor.x), [96, 296])
        // No free spot at all (the same control twice): it still shows.
        let same = CGRect(x: 100, y: 100, width: 10, height: 10)
        XCTAssertEqual(NumberBadges.items([(1, same), (2, same)], fields: [], start: 0, life: 60).count, 2)
    }

    func testNoBadgeCoversAPasswordFieldAndNoneGoesPast99() throws {
        let all = controls(12)
        let field = all[4].frame  // control 5 is a password field
        let items = NumberBadges.items(all, fields: [field], start: 0, life: 60)
        XCTAssertEqual(items.count, 12)
        for it in items {
            XCTAssertFalse(SecureFields.covers(it.place, shape: .step, fields: [field]),
                           "nothing is drawn over a password field: badge \(it.spec.step!)")
        }
        // The field's own badge sits beside it, so "click 5" can still focus it.
        let five = try XCTUnwrap(items.first { $0.spec.step == 5 })
        XCTAssertFalse(five.place.rect.intersects(field))
        // A field with no free spot around it gets no badge.
        let boxed = [CGRect(x: 0, y: 0, width: 400, height: 400)]
        XCTAssertTrue(NumberBadges.items([(1, CGRect(x: 100, y: 100, width: 40, height: 20))], fields: boxed,
                                         start: 0, life: 60).isEmpty)
        XCTAssertEqual(NumberBadges.items(controls(140), fields: [], start: 0, life: 60).count, 99)
        XCTAssertTrue(NumberBadges.items([(0, .zero), (100, .zero)], fields: [], start: 0, life: 60).isEmpty)
    }

    func testTheBadgeLayerIsApartFromTheBoard() throws {
        let store = DrawingStore()
        let badges = NumberBadges.items(controls(30), fields: [], start: BuddyModel.now, life: 60)
        store.showBadges(badges, table: "t1")
        XCTAssertEqual(store.badges.count, 30)
        XCTAssertEqual(store.badgeTable, "t1")
        XCTAssertTrue(store.items.isEmpty, "the board's 24 on screen and 12 a turn never see them")
        // The board still takes its own drawings, and Esc takes both down.
        try store.add(DrawItem(spec: DrawSpec(shape: .box), place: DrawPlacement(rect: CGRect(x: 0, y: 0, width: 10, height: 10)),
                               start: BuddyModel.now))
        XCTAssertEqual(store.items.count, 1)
        XCTAssertEqual(store.badges.count, 30)
        store.clear(byUser: true)
        XCTAssertTrue(store.badges.isEmpty && store.items.isEmpty)
        XCTAssertNil(store.badgeTable)
        // A newer "show numbers" replaces the badges; "hide numbers" clears them.
        store.showBadges(badges, table: "t1")
        store.showBadges(Array(badges.prefix(3)), table: "t2")
        XCTAssertEqual(store.badges.count, 3)
        XCTAssertEqual(store.badgeTable, "t2")
        store.clearBadges()
        XCTAssertTrue(store.badges.isEmpty)
    }

    func testPilotsNumbersSettingSwitchesTheBadgeLayer() {
        var on = PilotPreferences()
        XCTAssertTrue(on.numbers, "on by default")
        on.applyProcessEnv()
        XCTAssertEqual(ProcessInfo.processInfo.environment["FREEFALL_NUMBER_BADGES"], "1")
        XCTAssertTrue(ClientSession(config: SessionConfig(), overlay: nil).drawsNumberBadges)
        on.numbers = false
        on.applyProcessEnv()
        XCTAssertNil(ProcessInfo.processInfo.environment["FREEFALL_NUMBER_BADGES"])
        XCTAssertFalse(ClientSession(config: SessionConfig(), overlay: nil).drawsNumberBadges, "unset: as upstream")
        PilotPreferences().applyProcessEnv()
    }
}
