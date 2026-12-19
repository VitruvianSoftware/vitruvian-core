// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import ImageIO
import SwiftUI
import UniformTypeIdentifiers
import VitruvianCourierCore
import XCTest

@testable import VitruvianCourier

/// Animate avatars and emoji, for an avatar that is itself an animated picture: it moves when the switch is on and
/// holds still when it is off.
@MainActor
final class AvatarMotionViewTests: XCTestCase {
    override func setUp() async throws {
        UserDefaults.standard.removeObject(forKey: MotionSettings.animateAvatarsAndEmojiKey)
    }

    override func tearDown() async throws {
        UserDefaults.standard.removeObject(forKey: MotionSettings.animateAvatarsAndEmojiKey)
    }

    /// A two-frame GIF, red then blue.
    private func makeAnimatedGIF() throws -> String {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("courier-avatar-\(UUID().uuidString).gif")
        let destination = try XCTUnwrap(CGImageDestinationCreateWithURL(url as CFURL, UTType.gif.identifier as CFString, 2, nil))
        CGImageDestinationSetProperties(destination, [
            kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFLoopCount: 0],
        ] as CFDictionary)
        for color in [NSColor.red, NSColor.blue] {
            let image = NSImage(size: NSSize(width: 40, height: 40), flipped: false) { rect in
                color.setFill()
                rect.fill()
                return true
            }
            let cg = try XCTUnwrap(image.cgImage(forProposedRect: nil, context: nil, hints: nil))
            CGImageDestinationAddImage(destination, cg, [
                kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: 0.2],
            ] as CFDictionary)
        }
        XCTAssertTrue(CGImageDestinationFinalize(destination))
        return url.path
    }

    private func animatingImageView(in view: NSView) -> NSImageView? {
        if let imageView = view as? NSImageView, imageView.animates { return imageView }
        for subview in view.subviews {
            if let found = animatingImageView(in: subview) { return found }
        }
        return nil
    }

    private func drawsAMovingPicture(_ switchValue: String) async throws -> Bool {
        UserDefaults.standard.set(switchValue, forKey: MotionSettings.animateAvatarsAndEmojiKey)
        let path = try makeAnimatedGIF()
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 200, height: 200), styleMask: [.borderless],
                              backing: .buffered, defer: false)
        let host = NSHostingView(rootView: AvatarView(path: path, initials: "A", identity: "@a:courier.local", size: 40))
        host.frame = NSRect(x: 0, y: 0, width: 100, height: 100)
        window.contentView = host
        defer { window.contentView = nil }
        // The avatar's own image task reads the file into the cache, then the view draws it: wait for that, so a
        // picture that never loads fails instead of passing as "holds still".
        let deadline = Date().addingTimeInterval(10)
        while AvatarCache.shared.cachedImage(atPath: path) == nil, Date() < deadline {
            try await Task.sleep(nanoseconds: 10_000_000)
            host.layoutSubtreeIfNeeded()
        }
        XCTAssertNotNil(AvatarCache.shared.cachedImage(atPath: path), "the avatar's picture never loaded")
        // Then a few turns for the view to take the loaded picture: a moving one shows within them.
        for _ in 0 ..< 20 {
            try await Task.sleep(nanoseconds: 10_000_000)
            host.layoutSubtreeIfNeeded()
            if animatingImageView(in: host) != nil { return true }
        }
        return false
    }

    func testAnAnimatedAvatarMovesWhenTheSwitchIsOn() async throws {
        let moving = try await drawsAMovingPicture("on")
        XCTAssertTrue(moving)
    }

    func testAnAnimatedAvatarHoldsStillWhenTheSwitchIsOff() async throws {
        let moving = try await drawsAMovingPicture("off")
        XCTAssertFalse(moving)
    }
}
