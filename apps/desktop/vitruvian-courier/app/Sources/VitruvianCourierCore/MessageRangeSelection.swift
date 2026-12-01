// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// The rules for selecting several messages in a row from the keyboard or with Shift-click, apart from where the
/// selection is kept: the chat keeps it on `ConversationModel`, the thread pane on `MessageFocus`. Both ask these
/// functions, so a message selection behaves the same in either.
///
/// A selection is its moving end (`focus`, the message the keys act on) and, once it spans more than one message,
/// the `anchor` it began at. `ids` are always the pane's or chat's messages, oldest first.
public enum MessageRangeSelection {
    /// Where a selection moved to: its end and its anchor (nil with one message).
    public struct State: Equatable, Sendable {
        public var focus: String
        public var anchor: String?
    }

    /// Every message selected, oldest first: none, one, or from the anchor to the moving end.
    public static func selected(focus: String?, anchor: String?, in ids: [String]) -> [String] {
        guard let focus else { return [] }
        guard let anchor, anchor != focus,
              let from = ids.firstIndex(of: anchor), let to = ids.firstIndex(of: focus) else { return [focus] }
        return Array(ids[min(from, to) ... max(from, to)])
    }

    /// Shift+↑ (`step` -1) or Shift+↓ (+1): the end moves one message and the selection keeps its anchor. With
    /// nothing selected, ↑ selects the newest and ↓ does nothing. At the oldest or newest message the selection
    /// stays as it was. Nil when the key is not used (no messages, or ↓ with nothing selected).
    public static func step(focus: String?, anchor: String?, by step: Int, in ids: [String]) -> State? {
        guard let newest = ids.last else { return nil }
        guard let focus, let index = ids.firstIndex(of: focus) else {
            return step < 0 ? State(focus: newest, anchor: nil) : nil
        }
        let next = index + step
        guard ids.indices.contains(next) else { return State(focus: focus, anchor: anchor) }
        return move(to: ids[next], from: focus, anchor: anchor)
    }

    /// A Shift-click on `id`: the selection runs from the anchor (or, with one message selected, from it) to `id`.
    /// With nothing selected it selects `id` alone. Nil when `id` is not one of the messages.
    public static func extend(focus: String?, anchor: String?, to id: String, in ids: [String]) -> State? {
        guard ids.contains(id) else { return nil }
        guard let focus, ids.contains(focus) else { return State(focus: id, anchor: nil) }
        return move(to: id, from: focus, anchor: anchor)
    }

    /// The anchor to keep when it is no longer one of the messages (deleted, redacted, removed): the moving end
    /// itself, which is a selection of one. Nil when the anchor is fine or there is none.
    public static func anchorAfterPruning(focus: String?, anchor: String?, in ids: [String]) -> String? {
        guard let anchor, !ids.contains(anchor) else { return nil }
        return focus
    }

    private static func move(to id: String, from focus: String, anchor: String?) -> State {
        let kept = anchor ?? focus
        return State(focus: id, anchor: kept == id ? nil : kept)
    }
}
