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

/// Well-formed Atrium block IDs for Pilot's Precision Pointer Lane (Dexter) Settings section.
public enum PointerBlocks {
    public static let enabled = "pointer.enabled"
    public static let dexterURL = "pointer.dexterURL"
    public static let dexterKey = "pointer.dexterKey"
    public static let allowCleartext = "pointer.allowCleartext"

    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("pointer.")
    }
}

public extension PilotPointerPanelState {
    @UITreeBuilder
    func settingsBlocks(composer: Bool) -> [UIBlock] {
        heading("Precision Pointer Lane (Dexter)")
        toggle(
            PointerBlocks.enabled,
            "Delegate tricky clicks to a Dexter pointing server",
            isOn: settings.enabled
        )
        text(
            "When an app is selected, Pilot can hand `point \"...\"` targets to a fast Dexter pointing model for sub-pixel clicks, while keeping every click under Pilot's safety gate.",
            style: .secondary
        )
        row(
            nil,
            "Pointer lane",
            subtitle: .plain(settings.activeSummary),
            icon: settings.enabled && settings.validationError == nil ? "scope" : "cursorarrow"
        )
        if settings.enabled {
            field(
                PointerBlocks.dexterURL,
                title: "Dexter WebSocket URL",
                value: settings.dexterURL,
                placeholder: "ws://127.0.0.1:8765/ws or wss://...",
                submitTitle: composer ? "Save" : nil
            )
            field(
                PointerBlocks.dexterKey,
                title: .plain(hasKey ? "Dexter API key (Optional, saved)" : "Dexter API key (Optional)"),
                kind: .secret,
                submitTitle: composer ? "Save" : nil,
                clearOnSubmit: composer ? true : nil
            )
            toggle(
                PointerBlocks.allowCleartext,
                "Allow unencrypted ws:// on non-loopback hosts",
                isOn: settings.allowCleartext
            )
        }
        if let msg = statusMessage, !msg.isEmpty {
            text(.plain(msg), style: .secondary)
        }
    }
}
