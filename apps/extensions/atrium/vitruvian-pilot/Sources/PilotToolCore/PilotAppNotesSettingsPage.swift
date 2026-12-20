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

import VitruvianToolKit
import VitruvianToolProtocol

/// Well-formed Atrium block IDs for Pilot's Per-App Notes Settings section.
public enum AppNotesBlocks {
    public static let enabled = "appnotes.enabled"
    public static let app = "appnotes.app"
    public static let note = "appnotes.note"
    public static let clearAll = "appnotes.clearAll"
    public static func remove(_ flatIndex: Int) -> String { "appnotes.remove.\(flatIndex)" }

    public static func removeIndex(_ block: String) -> Int? {
        guard block.hasPrefix("appnotes.remove.") else { return nil }
        return Int(block.dropFirst("appnotes.remove.".count))
    }

    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("appnotes.")
    }
}

public extension PilotAppNotesPanelState {
    @UITreeBuilder
    func settingsBlocks(composer: Bool) -> [UIBlock] {
        heading("Per-App Notes")
        toggle(
            AppNotesBlocks.enabled,
            "Include per-app notes in the planner prompt",
            isOn: settings.enabled
        )
        text(
            "Short habits scoped to one app (for example, Mail: sign emails with 'Best, James'). Stored in ~/.freefall/app-notes.json (up to 10 apps, 5 notes each, 200 chars).",
            style: .secondary
        )
        row(
            nil,
            "Per-app notes",
            subtitle: .plain(summary),
            icon: settings.enabled ? "note.text" : "note.text.badge.minus"
        )
        if settings.enabled {
            field(
                AppNotesBlocks.app,
                title: "App name",
                value: draftApp,
                placeholder: "Mail, Slack, Safari…",
                submitTitle: composer ? "Set" : nil
            )
            field(
                AppNotesBlocks.note,
                title: "Add a note for that app",
                placeholder: "Sign emails with 'Best, James'",
                submitTitle: composer ? "Add" : nil,
                clearOnSubmit: composer ? true : nil
            )
            let rows = flatRows
            if !rows.isEmpty {
                for (flatIdx, item) in rows.enumerated() {
                    row(nil, .plain(item.app), subtitle: .plain(item.text), icon: "text.bubble")
                    button(AppNotesBlocks.remove(flatIdx), .plain("Remove (\(item.app) #\(item.lineIndex))"))
                }
                button(AppNotesBlocks.clearAll, "Clear all per-app notes")
            }
        }
        if let msg = statusMessage, !msg.isEmpty {
            text(.plain(msg), style: .secondary)
        }
    }
}
