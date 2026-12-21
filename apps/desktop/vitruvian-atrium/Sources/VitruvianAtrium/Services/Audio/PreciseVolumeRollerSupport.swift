// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import VitruvianAtriumCore
import VitruvianAtriumDesign

package enum PreciseVolumeRollerDirection: Equatable {
    case up, down
}

/// The disposition of one physical press on an output that uses native keys.
package enum NativeVolumeKeyPress: Equatable {
    case unchanged, fine, suppressed
}

package struct PreciseVolumeRollerGate {
    package var minimumSpacing: TimeInterval = 0.03
    package var reversalWindow: TimeInterval = 0.30
    package var reversalConfirmations = 2

    private var lastAcceptedAt: TimeInterval?
    private var lastDirection: PreciseVolumeRollerDirection?
    private var reversalDirection: PreciseVolumeRollerDirection?
    private var reversalCount = 0

    package mutating func reset() {
        lastAcceptedAt = nil
        lastDirection = nil
        reversalDirection = nil
        reversalCount = 0
    }

    package mutating func accepts(_ direction: PreciseVolumeRollerDirection,
                          at time: TimeInterval) -> Bool {
        if let lastAcceptedAt, time - lastAcceptedAt <= minimumSpacing {
            return false
        }

        if let lastDirection, direction != lastDirection,
           let lastAcceptedAt, time - lastAcceptedAt < reversalWindow {
            if reversalDirection == direction {
                reversalCount += 1
            } else {
                reversalDirection = direction
                reversalCount = 1
            }
            guard reversalCount > reversalConfirmations else { return false }
        } else {
            reversalDirection = nil
            reversalCount = 0
        }

        lastDirection = direction
        lastAcceptedAt = time
        reversalDirection = nil
        reversalCount = 0
        return true
    }

    // Spelled out because a default initializer never leaves its module.
    package init() {}
}

package struct PreciseVolumeKeyOwnership {
    private var leftToSystem = [Int32: Bool]()

    package mutating func leavesToSystem(keyCode: Int32, isDown: Bool, isRepeat: Bool,
                                 option: Bool, commandOrControl: Bool) -> Bool {
        guard isDown else { return leftToSystem.removeValue(forKey: keyCode) ?? true }
        if !isRepeat {
            leftToSystem[keyCode] = option || commandOrControl
        }
        return leftToSystem[keyCode] ?? true
    }

    // Spelled out because a default initializer never leaves its module.
    package init() {}
}

package enum PreciseVolumeKeyEvents {
    package static let postedMarker: Int64 = 0x564F4C4E

    package static func isPosted(_ event: CGEvent) -> Bool {
        event.getIntegerValueField(.eventSourceUserData) == postedMarker
    }

    package static func fineStep(_ keyCode: Int32, preserving flags: CGEventFlags = []) -> [CGEvent] {
        let modifiers = UInt(flags.union([.maskAlternate, .maskShift]).rawValue)
            & NSEvent.ModifierFlags.deviceIndependentFlagsMask.rawValue
        func event(state: Int) -> CGEvent? {
            let event = NSEvent.otherEvent(with: .systemDefined,
                                           location: .zero,
                                           modifierFlags: NSEvent.ModifierFlags(rawValue: UInt(state << 8) | modifiers),
                                           timestamp: 0,
                                           windowNumber: 0,
                                           context: nil,
                                           subtype: 8,
                                           data1: Int((keyCode << 16) | Int32(state << 8)),
                                           data2: -1)?.cgEvent
            event?.setIntegerValueField(.eventSourceUserData, value: postedMarker)
            return event
        }
        guard let down = event(state: 0x0a), let up = event(state: 0x0b) else { return [] }
        return [down, up]
    }
}

package enum PreciseVolumeMediaKey: Int32 {
    case volumeUp = 0
    case volumeDown = 1
    case mute = 7
    case play = 16

    package var rollerDirection: PreciseVolumeRollerDirection? {
        switch self {
        case .volumeUp: return .up
        case .volumeDown: return .down
        case .mute, .play: return nil
        }
    }
}
