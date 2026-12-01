// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import SwiftUI
import VitruvianCourierCore

/// What a view that moves reads to know whether it may: Settings ▸ Appearance ▸ Autoplay GIFs and Animate avatars and
/// emoji, each the person's choice or, until they choose, this Mac's Reduce motion setting. It reads the saved choice
/// itself (`@AppStorage`), so a message row far below Settings redraws when Settings changes it.
struct CourierMotion: DynamicProperty {
    @AppStorage(MotionSettings.autoplayGIFsKey) private var gifsRaw = MotionChoice.system.rawValue
    @AppStorage(MotionSettings.animateAvatarsAndEmojiKey) private var avatarsRaw = MotionChoice.system.rawValue
    @Environment(\.accessibilityReduceMotion) private var environmentReduceMotion

    /// Whether this Mac asks to reduce motion.
    var reduceMotion: Bool {
        environmentReduceMotion || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    }

    /// The Autoplay GIFs setting as it stands now, for code that is not a view (an initializer deciding where a
    /// player starts).
    static var currentAutoplaysGIFs: Bool {
        MotionSettings.choice(forKey: MotionSettings.autoplayGIFsKey, in: .standard)
            .resolved(reduceMotion: NSWorkspace.shared.accessibilityDisplayShouldReduceMotion)
    }

    /// Whether an avatar draws as a moving picture: it is an animation, the setting allows it, and it is on screen
    /// (a row scrolled out of the inbox list holds still and costs nothing).
    static func avatarMoves(allowed: Bool, isOnScreen: Bool, isAnimatedPicture: Bool) -> Bool {
        allowed && isOnScreen && isAnimatedPicture
    }

    /// GIFs play without being pointed at.
    var autoplaysGIFs: Bool {
        (MotionChoice(rawValue: gifsRaw) ?? .system).resolved(reduceMotion: reduceMotion)
    }

    /// Animated avatars, stickers and emoji move.
    var animatesAvatarsAndEmoji: Bool {
        (MotionChoice(rawValue: avatarsRaw) ?? .system).resolved(reduceMotion: reduceMotion)
    }
}

/// The badge on a GIF that is holding still: it can be played.
struct GIFPlayBadge: View {
    var body: some View {
        Image(systemName: "play.fill")
            .font(.system(size: 14, weight: .bold))
            .foregroundStyle(.white)
            .frame(width: 36, height: 36)
            .background(Circle().fill(Color.black.opacity(0.62)))
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

extension NSImage {
    /// How many frames this picture has: more than one is an animation (a GIF, an animated PNG or WebP).
    var animationFrameCount: Int {
        representations.compactMap { ($0 as? NSBitmapImageRep)?.value(forProperty: .frameCount) as? Int }.max() ?? 1
    }

    /// Whether the picture moves when drawn by an image view that animates.
    var isAnimated: Bool { animationFrameCount > 1 }

    /// Puts an animation back on its first frame, so a still shown from it is the picture's own first frame and not
    /// wherever it stopped.
    func showFirstFrame() {
        for case let bitmap as NSBitmapImageRep in representations
        where (bitmap.value(forProperty: .frameCount) as? Int ?? 1) > 1 {
            bitmap.setProperty(.currentFrame, withValue: 0)
        }
    }
}
