// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// What a person chose for one motion setting (Settings ▸ Appearance ▸ Autoplay GIFs, Animate avatars and emoji).
/// Until they choose, it follows this Mac's Reduce motion setting: on when Reduce motion is off, off when it is on.
public enum MotionChoice: String, CaseIterable, Sendable {
    /// Not chosen: follow Reduce motion.
    case system
    case on
    case off

    /// Whether the motion plays, given whether this Mac asks to reduce motion.
    public func resolved(reduceMotion: Bool) -> Bool {
        switch self {
        case .system: !reduceMotion
        case .on: true
        case .off: false
        }
    }

    /// The choice that a switch turned to `isOn` stands for.
    public static func choice(isOn: Bool) -> MotionChoice { isOn ? .on : .off }
}

/// Where the motion choices are kept, so the views that move can read them without being handed the preferences
/// (a message row sits several layers below Settings): `@AppStorage` on these keys sees every change.
public enum MotionSettings {
    /// Settings ▸ Appearance ▸ Autoplay GIFs.
    public static let autoplayGIFsKey = "courier.appearance.autoplayGIFs"
    /// Settings ▸ Appearance ▸ Animate avatars and emoji.
    public static let animateAvatarsAndEmojiKey = "courier.appearance.animateAvatarsAndEmoji"

    /// The choice kept under `key`; not chosen when there is none, or one that is not a choice.
    public static func choice(forKey key: String, in defaults: UserDefaults) -> MotionChoice {
        defaults.string(forKey: key).flatMap(MotionChoice.init(rawValue:)) ?? .system
    }
}

/// When a GIF moves and what it shows while it does not.
public enum GIFPlayback {
    /// A GIF moves when autoplay is on, or when it is pointed at or was clicked.
    public static func plays(autoplay: Bool, hovering: Bool, clicked: Bool) -> Bool {
        autoplay || hovering || clicked
    }

    /// A GIF that is not moving shows its first frame and a play badge, so it reads as one that can be played.
    public static func showsPlayBadge(autoplay: Bool, playing: Bool) -> Bool {
        !autoplay && !playing
    }
}
