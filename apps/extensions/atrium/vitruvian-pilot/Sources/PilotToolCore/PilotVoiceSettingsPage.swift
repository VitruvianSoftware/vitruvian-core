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

/// Well-formed Atrium block IDs for Pilot's Voice Output settings section.
public enum VoiceBlocks {
    public static let output = "voice.output"
    public static let test = "voice.test"

    /// True when `block` belongs to the Voice Output settings section.
    public static func owns(_ block: String?) -> Bool {
        guard let block else { return false }
        return block.hasPrefix("voice.")
    }
}

public extension PilotVoicePanelState {
    /// Renders the Voice Output controls inside Atrium's Pilot Settings panel.
    @UITreeBuilder
    func settingsBlocks() -> [UIBlock] {
        let resolved = resolution
        heading("Voice Output")
        choice(
            VoiceBlocks.output,
            title: "Spoken replies engine",
            value: settings.output.rawValue,
            options: PilotVoiceOutput.allCases.map {
                UIChoiceOption(value: $0.rawValue, title: .plain($0.title))
            }
        )
        text(.plain(settings.output.summary), style: .secondary)
        row(
            nil,
            "Active voice",
            subtitle: .plain(resolved.summary),
            icon: resolved.usesVitruvianSpeaker ? "waveform.circle" : "speaker.wave.2"
        )
        if !speakRepliesEnabled {
            text(
                "Turn on \"Speak replies aloud\" in Vitruvian Pilot's preferences above to hear non-Live replies. Live mode always streams native audio from the Live model directly.",
                style: .secondary
            )
        }
        button(VoiceBlocks.test, "Test voice", enabled: !dryRun)
        if let msg = statusMessage, !msg.isEmpty {
            text(.plain(msg), style: .secondary)
        }
    }
}
