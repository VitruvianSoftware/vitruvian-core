// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import MacTestSupport
import XCTest

@testable import VitruvianCourierCore

/// Settings ▸ Appearance ▸ Autoplay GIFs and Animate avatars and emoji: off, on, or (until chosen) whatever Reduce
/// motion says.
@MainActor
final class MotionPreferencesTests: XCTestCase {
    override func tearDown() async throws {
        AppLockGate.shared.resetForTesting()
    }

    private func suite() -> (defaults: UserDefaults, remove: () -> Void) {
        let name = "test.courier.motion.\(UUID().uuidString)"
        let defaults = ScratchDefaults.suite(named: name)!
        return (defaults, { defaults.removePersistentDomain(forName: name) })
    }

    func testUntilChosenItFollowsReduceMotion() {
        XCTAssertTrue(MotionChoice.system.resolved(reduceMotion: false), "Reduce motion off: GIFs play")
        XCTAssertFalse(MotionChoice.system.resolved(reduceMotion: true), "Reduce motion on: they hold still")
    }

    func testAChoiceBeatsReduceMotionEitherWay() {
        for reduce in [false, true] {
            XCTAssertTrue(MotionChoice.on.resolved(reduceMotion: reduce))
            XCTAssertFalse(MotionChoice.off.resolved(reduceMotion: reduce))
        }
        XCTAssertEqual(MotionChoice.choice(isOn: true), .on)
        XCTAssertEqual(MotionChoice.choice(isOn: false), .off)
    }

    func testNothingIsChosenOutOfTheBox() {
        let (defaults, remove) = suite()
        defer { remove() }
        let prefs = AppearancePreferences(defaults: defaults)
        XCTAssertEqual(prefs.autoplayGIFs, .system)
        XCTAssertEqual(prefs.animateAvatarsAndEmoji, .system)
        XCTAssertNil(defaults.object(forKey: MotionSettings.autoplayGIFsKey), "nothing is written until the person chooses")
        XCTAssertNil(defaults.object(forKey: MotionSettings.animateAvatarsAndEmojiKey))
    }

    func testAChoiceIsKeptForTheNextLaunch() {
        let (defaults, remove) = suite()
        defer { remove() }
        let prefs = AppearancePreferences(defaults: defaults)
        prefs.autoplayGIFs = .off
        prefs.animateAvatarsAndEmoji = .on
        XCTAssertEqual(defaults.string(forKey: MotionSettings.autoplayGIFsKey), "off")
        XCTAssertEqual(defaults.string(forKey: MotionSettings.animateAvatarsAndEmojiKey), "on")

        let reloaded = AppearancePreferences(defaults: defaults)
        XCTAssertEqual(reloaded.autoplayGIFs, .off)
        XCTAssertEqual(reloaded.animateAvatarsAndEmoji, .on)
        XCTAssertEqual(MotionSettings.choice(forKey: MotionSettings.autoplayGIFsKey, in: defaults), .off)
    }

    func testTheTwoSwitchesAreIndependent() {
        let (defaults, remove) = suite()
        defer { remove() }
        let prefs = AppearancePreferences(defaults: defaults)
        prefs.autoplayGIFs = .off
        XCTAssertEqual(prefs.animateAvatarsAndEmoji, .system)
        XCTAssertNotEqual(MotionSettings.autoplayGIFsKey, MotionSettings.animateAvatarsAndEmojiKey)
    }

    func testAnUnknownSavedValueIsNotAChoice() {
        let (defaults, remove) = suite()
        defer { remove() }
        defaults.set("sometimes", forKey: MotionSettings.autoplayGIFsKey)
        defaults.set(true, forKey: MotionSettings.animateAvatarsAndEmojiKey)
        XCTAssertEqual(AppearancePreferences(defaults: defaults).autoplayGIFs, .system)
        XCTAssertEqual(AppearancePreferences(defaults: defaults).animateAvatarsAndEmoji, .system)
    }

    // MARK: GIFs that hold still

    func testAGIFPlaysWhenAutoplayIsOnOrItIsPointedAtOrClicked() {
        XCTAssertTrue(GIFPlayback.plays(autoplay: true, hovering: false, clicked: false))
        XCTAssertFalse(GIFPlayback.plays(autoplay: false, hovering: false, clicked: false))
        XCTAssertTrue(GIFPlayback.plays(autoplay: false, hovering: true, clicked: false))
        XCTAssertTrue(GIFPlayback.plays(autoplay: false, hovering: false, clicked: true))
    }

    func testAGIFHoldingStillShowsAPlayBadge() {
        XCTAssertTrue(GIFPlayback.showsPlayBadge(autoplay: false, playing: false))
        XCTAssertFalse(GIFPlayback.showsPlayBadge(autoplay: false, playing: true), "no badge while it plays")
        XCTAssertFalse(GIFPlayback.showsPlayBadge(autoplay: true, playing: true))
        XCTAssertFalse(GIFPlayback.showsPlayBadge(autoplay: true, playing: false), "autoplay says it is about to move")
    }
}
