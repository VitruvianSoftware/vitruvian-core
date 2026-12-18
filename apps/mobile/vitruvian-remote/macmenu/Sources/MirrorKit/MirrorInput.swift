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

/// Where the video sits in the window, and how a point in the window maps to
/// one on the phone.
public struct MirrorGeometry: Equatable {
    public var viewSize: CGSize
    public var videoWidth: Int
    public var videoHeight: Int

    public init(viewSize: CGSize, videoWidth: Int, videoHeight: Int) {
        self.viewSize = viewSize
        self.videoWidth = videoWidth
        self.videoHeight = videoHeight
    }

    /// The video's rectangle in the view (aspect fit, centred), in AppKit's
    /// coordinates (origin bottom left).
    public var contentRect: CGRect {
        guard videoWidth > 0, videoHeight > 0, viewSize.width > 0, viewSize.height > 0 else { return .zero }
        let scale: CGFloat = Swift.min(viewSize.width / CGFloat(videoWidth), viewSize.height / CGFloat(videoHeight))
        let w: CGFloat = CGFloat(videoWidth) * scale
        let h: CGFloat = CGFloat(videoHeight) * scale
        let x: CGFloat = (viewSize.width - w) / 2
        let y: CGFloat = (viewSize.height - h) / 2
        return CGRect(x: x, y: y, width: w, height: h)
    }

    /// Whether a view point is over the video.
    public func contains(_ viewPoint: CGPoint) -> Bool {
        contentRect.contains(viewPoint)
    }

    /// The phone pixel under a view point, clamped to the frame so a drag
    /// that leaves the window keeps sliding along its edge, as scrcpy does.
    public func videoPoint(_ viewPoint: CGPoint) -> VideoPoint {
        let rect = contentRect
        guard rect.width > 0, rect.height > 0 else {
            return VideoPoint(x: 0, y: 0, width: UInt16(clamping: videoWidth), height: UInt16(clamping: videoHeight))
        }
        let fx: CGFloat = (viewPoint.x - rect.minX) / rect.width
        // AppKit's y grows upwards, the phone's downwards.
        let fy: CGFloat = 1 - (viewPoint.y - rect.minY) / rect.height
        let px: CGFloat = (fx * CGFloat(videoWidth)).rounded(.down)
        let py: CGFloat = (fy * CGFloat(videoHeight)).rounded(.down)
        let x = Int32(px)
        let y = Int32(py)
        let maxX = Int32(videoWidth - 1)
        let maxY = Int32(videoHeight - 1)
        return VideoPoint(
            x: Swift.min(Swift.max(x, 0), maxX),
            y: Swift.min(Swift.max(y, 0), maxY),
            width: UInt16(clamping: videoWidth),
            height: UInt16(clamping: videoHeight)
        )
    }

    /// The point `inset` pixels inside the frame's edge nearest to `point`:
    /// where a drag handed to the Mac is dropped, onto the phone's edge strips.
    public func edgePoint(nearest point: VideoPoint, inset: Int32) -> VideoPoint {
        let w = Int32(videoWidth)
        let h = Int32(videoHeight)
        let toLeft: Int32 = point.x
        let toRight: Int32 = w - 1 - point.x
        let toTop: Int32 = point.y
        let toBottom: Int32 = h - 1 - point.y
        let nearest: Int32 = Swift.min(Swift.min(toLeft, toRight), Swift.min(toTop, toBottom))
        var p = point
        if nearest == toLeft {
            p.x = inset
        } else if nearest == toRight {
            p.x = w - 1 - inset
        } else if nearest == toTop {
            p.y = inset
        } else {
            p.y = h - 1 - inset
        }
        p.x = Swift.min(Swift.max(p.x, 0), w - 1)
        p.y = Swift.min(Swift.max(p.y, 0), h - 1)
        return p
    }

    /// The window size for a frame: `height` tall (the screen allows), the
    /// frame's shape.
    public static func windowSize(videoWidth: Int, videoHeight: Int, maxWidth: CGFloat, maxHeight: CGFloat) -> CGSize {
        guard videoWidth > 0, videoHeight > 0 else { return CGSize(width: 360, height: 780) }
        let scale: CGFloat = Swift.min(maxWidth / CGFloat(videoWidth), maxHeight / CGFloat(videoHeight))
        let width: CGFloat = (CGFloat(videoWidth) * scale).rounded()
        let height: CGFloat = (CGFloat(videoHeight) * scale).rounded()
        return CGSize(width: width, height: height)
    }
}

/// Two-finger scrolling to Android's scroll axes: a wheel notch is about one
/// unit; a trackpad gives points, and about 20 of them feel like a notch.
public enum ScrollMapping {
    public static func axes(deltaX: CGFloat, deltaY: CGFloat, precise: Bool) -> (horizontal: Float, vertical: Float) {
        let divisor: CGFloat = precise ? 20 : 1
        func clamp(_ v: CGFloat) -> Float {
            let scaled: CGFloat = v / divisor
            return Float(Swift.min(Swift.max(scaled, -16), 16))
        }
        // Android's horizontal axis grows to the right, the Mac's delta to the left.
        return (clamp(-deltaX), clamp(deltaY))
    }
}

/// What a key press on the Mac becomes on the phone.
public enum KeyRoute: Equatable {
    /// A key event (with key up on release).
    case keycode(Int32, metaState: Int32)
    /// Typed text.
    case text(String)
    /// The window handles it (a shortcut), or it has no meaning on the phone.
    case none
}

/// The Mac's modifier keys, as AppKit reports them, without AppKit.
public struct MacModifiers: OptionSet, Equatable {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }

    public static let shift = MacModifiers(rawValue: 1 << 0)
    public static let control = MacModifiers(rawValue: 1 << 1)
    public static let option = MacModifiers(rawValue: 1 << 2)
    public static let command = MacModifiers(rawValue: 1 << 3)
    public static let capsLock = MacModifiers(rawValue: 1 << 4)
}

public enum KeyMapping {
    /// Android keycodes the window sends itself.
    public static let home: Int32 = 3
    public static let back: Int32 = 4
    public static let appSwitch: Int32 = 187
    public static let copy: Int32 = 278
    public static let paste: Int32 = 279
    public static let cut: Int32 = 277

    /// Mac virtual key code (Carbon's kVK_*) to Android keycode.
    public static let androidKeycode: [UInt16: Int32] = {
        var m: [UInt16: Int32] = [:]
        // Letters: kVK_ANSI_A… in the Mac's keyboard order; KEYCODE_A = 29.
        let letters: [(UInt16, Character)] = [
            (0x00, "a"), (0x0B, "b"), (0x08, "c"), (0x02, "d"), (0x0E, "e"), (0x03, "f"), (0x05, "g"),
            (0x04, "h"), (0x22, "i"), (0x26, "j"), (0x28, "k"), (0x25, "l"), (0x2E, "m"), (0x2D, "n"),
            (0x1F, "o"), (0x23, "p"), (0x0C, "q"), (0x0F, "r"), (0x01, "s"), (0x11, "t"), (0x20, "u"),
            (0x09, "v"), (0x0D, "w"), (0x07, "x"), (0x10, "y"), (0x06, "z"),
        ]
        let a = Int32(Character("a").asciiValue!)
        for (code, ch) in letters {
            let offset: Int32 = Int32(ch.asciiValue!) - a
            m[code] = 29 + offset
        }
        // Digits: KEYCODE_0 = 7.
        let digits: [(UInt16, Int32)] = [
            (0x1D, 0), (0x12, 1), (0x13, 2), (0x14, 3), (0x15, 4), (0x17, 5), (0x16, 6), (0x1A, 7), (0x1C, 8), (0x19, 9),
        ]
        for (code, d) in digits { m[code] = 7 + d }
        let rest: [(UInt16, Int32)] = [
            (0x24, 66), (0x4C, 66), // return, keypad enter → ENTER
            (0x33, 67), // delete → DEL (backspace)
            (0x75, 112), // forward delete → FORWARD_DEL
            (0x30, 61), // tab
            (0x35, 111), // escape
            (0x31, 62), // space
            (0x7B, 21), (0x7C, 22), (0x7D, 20), (0x7E, 19), // left, right, down, up
            (0x73, 122), (0x77, 123), (0x74, 92), (0x79, 93), // home, end, page up, page down
            (0x2B, 55), (0x2F, 56), (0x1B, 69), (0x18, 70), // , . - =
            (0x21, 71), (0x1E, 72), (0x2A, 73), (0x29, 74), (0x27, 75), (0x2C, 76), (0x32, 68), // [ ] \ ; ' / `
            (0x7A, 131), (0x78, 132), (0x63, 133), (0x76, 134), (0x60, 135), (0x61, 136), // F1–F6
            (0x62, 137), (0x64, 138), (0x65, 139), (0x6D, 140), (0x67, 141), (0x6F, 142), // F7–F12
            (0x48, 24), (0x49, 25), // volume up, down
        ]
        for (code, a) in rest { m[code] = a }
        return m
    }()

    /// Keys that mean the same thing whatever they type (editing and moving
    /// around); everything else is typed as text unless a modifier is held.
    static let nonTextKeys: Set<UInt16> = [
        0x24, 0x4C, 0x33, 0x75, 0x30, 0x35, 0x7B, 0x7C, 0x7D, 0x7E, 0x73, 0x77, 0x74, 0x79,
        0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6D, 0x67, 0x6F, 0x48, 0x49,
    ]

    /// Control characters and AppKit's function-key characters (U+F700…).
    static func isControl(_ scalar: Unicode.Scalar) -> Bool {
        let v = scalar.value
        return v < 0x20 || (v >= 0xF700 && v <= 0xF8FF)
    }

    public static func metaState(_ modifiers: MacModifiers) -> Int32 {
        var meta: Int32 = 0
        if modifiers.contains(.shift) { meta |= Android.metaShift }
        if modifiers.contains(.option) { meta |= Android.metaAlt }
        // ⌘ is the Mac's Ctrl: ⌘A selects all, ⌘Z undoes, as an Android
        // keyboard's Ctrl does.
        if modifiers.contains(.control) || modifiers.contains(.command) { meta |= Android.metaCtrl }
        if modifiers.contains(.capsLock) { meta |= Android.metaCapsLock }
        return meta
    }

    /// How a key press reaches the phone. The window's own ⌘ shortcuts
    /// (Home, Back, paste, …) are menu items and never get here.
    public static func route(keyCode: UInt16, modifiers: MacModifiers, characters: String?) -> KeyRoute {
        let chorded = modifiers.contains(.command) || modifiers.contains(.control)
        if nonTextKeys.contains(keyCode) || chorded {
            guard let android = androidKeycode[keyCode] else { return .none }
            return .keycode(android, metaState: metaState(modifiers))
        }
        // Typed characters (any layout, dead keys already composed) go as
        // text, which reaches every app whatever its keyboard.
        if let characters, !characters.isEmpty,
           !characters.unicodeScalars.contains(where: isControl) {
            return .text(characters)
        }
        // A dead key (⌥E before a vowel) types nothing yet: send nothing, so
        // the phone gets the composed letter on the next press.
        guard let characters, !characters.isEmpty, let android = androidKeycode[keyCode] else { return .none }
        return .keycode(android, metaState: metaState(modifiers))
    }
}
