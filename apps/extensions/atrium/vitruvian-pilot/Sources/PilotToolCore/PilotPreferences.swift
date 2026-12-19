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

import Foundation
import FreefallClient
import FreefallCore

/// How the mouse may be used while Pilot works (Settings > Pilot).
public enum PilotPointer: String, CaseIterable, Sendable {
    /// Freefall's three motion rules (`PointerTolerance`).
    case sensitive, standard, assistive
    /// OpenSky's: moving the mouse never stops a task (patch 004); a click,
    /// key, scroll or drag still does.
    case keepGoing = "keep-going"

    public var tolerance: PointerTolerance {
        switch self {
        case .sensitive: return .sensitive
        case .assistive: return .assistive
        case .standard, .keepGoing: return .standard
        }
    }
}

/// The options in Atrium's Settings for Pilot (the manifest's titled
/// preferences): each one Freefall's or OpenSky's, off unless it is on in
/// both by default.
public struct PilotPreferences: Equatable, Sendable {
    public static let confirmationsKey = "confirmations"
    public static let askEveryActionKey = "askEveryAction"
    public static let pointerKey = "pointer"
    public static let speakRepliesKey = "speakReplies"
    public static let drawingsVisibleKey = "drawingsVisible"
    public static let flyToTargetsKey = "flyToTargets"
    public static let keys = [confirmationsKey, askEveryActionKey, pointerKey, speakRepliesKey,
                              drawingsVisibleKey, flyToTargetsKey]

    /// Ask before sending, deleting, paying or entering a password (Freefall's
    /// Settings > Safety; quitting an app and closing a window always ask).
    public var confirmations = true
    /// Ask before every click and keystroke (OpenSky's Ask before).
    public var askEveryAction = false
    public var pointer: PilotPointer = .standard
    /// Speak replies aloud with the Mac's own voice (Freefall's Speak replies).
    public var speakReplies = false
    /// The model sees its own drawings in the frames (Freefall's default).
    public var drawingsVisible = true
    /// The companion flies to each step (Freefall's default).
    public var flyToTargets = true

    public init() {}

    /// Reads them back: a value missing or of the wrong kind keeps its default.
    public static func load(bool: (String) -> Bool?, string: (String) -> String?) -> PilotPreferences {
        var p = PilotPreferences()
        if let v = bool(confirmationsKey) { p.confirmations = v }
        if let v = bool(askEveryActionKey) { p.askEveryAction = v }
        if let v = string(pointerKey).flatMap(PilotPointer.init(rawValue:)) { p.pointer = v }
        if let v = bool(speakRepliesKey) { p.speakReplies = v }
        if let v = bool(drawingsVisibleKey) { p.drawingsVisible = v }
        if let v = bool(flyToTargetsKey) { p.flyToTargets = v }
        return p
    }

    /// Freefall's client session with these options.
    public func apply(to config: inout SessionConfig) {
        config.confirmations = confirmations
        config.pointerTolerance = pointer.tolerance
        config.speech = SpeechSettings(enabled: speakReplies)
        config.drawingsVisible = drawingsVisible
        config.flyToTargets = flyToTargets
    }

    /// What the brain is started with for these options.
    public var brainEnv: [String: String] {
        askEveryAction ? ["FREEFALL_ASK_EVERY_ACTION": "1"] : [:]
    }

    /// Patch 004's switch, read when a session's input watch starts.
    public func applyProcessEnv() {
        if pointer == .keepGoing {
            setenv("FREEFALL_MOTION_NEVER_STOPS", "1", 1)
        } else {
            unsetenv("FREEFALL_MOTION_NEVER_STOPS")
        }
    }
}
