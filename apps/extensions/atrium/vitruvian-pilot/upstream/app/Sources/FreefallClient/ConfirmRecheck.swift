import AppKit
import CoreGraphics
import Foundation
import FreefallCore

// Patch 010 (`FREEFALL_RECHECK_AFTER_CONFIRM=1`): the user can take a while to
// allow a line, and the screen moves on meanwhile. Typed text and keys name no
// point to compare, so what counts is where they would land.

/// Where typed keys land: the app, its front window and the field in focus.
public struct KeyTarget: Equatable, Sendable {
    /// The field in focus as the safety gate names it. Never its value.
    public struct Field: Equatable, Sendable {
        public var role: String
        public var title: String
        public var dialog: String
        public init(role: String, title: String, dialog: String = "") {
            self.role = role
            self.title = title
            self.dialog = dialog
        }
    }

    public var pid: pid_t?
    public var window: UInt32?
    /// nil: the app names no field (or did not answer).
    public var field: Field?

    public init(pid: pid_t?, window: UInt32? = nil, field: Field? = nil) {
        self.pid = pid
        self.window = window
        self.field = field
    }

    /// Whether keys go to whatever app is in front: Drive, unless it is kept
    /// to one app, whose own process then gets them.
    public static func followsFront(drive: Bool, keptToTarget: Bool) -> Bool { drive && !keptToTarget }

    /// Why keys would land somewhere else in `now`, or nil. An app that named
    /// no field when the user was asked is compared by its window alone.
    public func changed(to now: KeyTarget) -> String? {
        if pid != now.pid { return "another app has the keyboard now" }
        if window != now.window { return "another window is in front now" }
        guard let field else { return nil }
        return field == now.field ? nil : "another field has the keyboard now"
    }

    /// Reads it for the app `pid`. Off the main thread: a hung app answers late.
    public static func read(pid: pid_t?) -> KeyTarget {
        guard let pid else { return KeyTarget(pid: nil) }
        let info = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]]
        let front = info?.first { $0[kCGWindowOwnerPID as String] as? pid_t == pid && $0[kCGWindowLayer as String] as? Int == 0 }
        let focus = AXPermission.trusted ? AXSearch.focus(of: NSRunningApplication(processIdentifier: pid)) : nil
        return KeyTarget(pid: pid, window: front?[kCGWindowNumber as String] as? UInt32,
                         field: focus.map { Field(role: $0.role, title: $0.title, dialog: $0.context) })
    }
}

extension Command {
    /// Typed text and key presses: they go wherever the keyboard focus is.
    /// Releasing a key is left out: a key must never stay down.
    var sendsKeys: Bool {
        switch self {
        case .type, .press, .hold: return true
        default: return false
        }
    }
}
