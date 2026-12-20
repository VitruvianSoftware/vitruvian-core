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

/// System Settings panes for the two permissions.
public enum PrivacyPane {
    public static let screenRecording = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    public static let accessibility = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
}

public extension PilotTool {
    /// The Settings panel declared in `vitruvian-tool.json` (`placement: "settings"`).
    static let settingsPanel = "settings"

    /// The island page: what to ask Pilot, Companion Studio, model settings, then permissions and checks.
    func islandPage(agent: AgentState = AgentState(),
                    companion: CompanionStudioState = CompanionStudioState(),
                    workflows: PilotWorkflowPanelState = PilotWorkflowPanelState(),
                    telemetry: PilotTelemetrySummary = PilotTelemetrySummary(),
                    composer: Bool = false) -> UITree {
        let r = readiness
        let c = checks
        return UITree {
            heading("Vitruvian Pilot")
            text("Preview. Pilot plans with a model and acts on your Mac through Vitruvian Atrium. Start in Dry run: it shows what it would do and sends nothing.",
                 style: .secondary)
            agent.blocks(ready: r.ready, composer: composer, companion: companion, workflows: workflows, telemetry: telemetry)
            divider()
            row(nil, "Screen Recording", subtitle: .plain(Self.permissionWords(r.screenRecording)),
                icon: r.screenRecording ? "checkmark.circle" : "exclamationmark.triangle")
            row(nil, "Accessibility", subtitle: .plain(Self.permissionWords(r.accessibility)),
                icon: r.accessibility ? "checkmark.circle" : "exclamationmark.triangle")
            if !r.screenRecording { link("Open Screen Recording settings", url: PrivacyPane.screenRecording) }
            if !r.accessibility { link("Open Accessibility settings", url: PrivacyPane.accessibility) }
            divider()
            row(nil, "Screen capture", subtitle: .plain(c.screen.summary), icon: c.screen.icon)
            row(nil, "Overlay", subtitle: .plain(c.overlay.summary), icon: c.overlay.icon)
            button("checkScreen", "Check screen capture", enabled: c.screen != .running)
            button("showOverlay", "Show the overlay", enabled: c.overlay != .running)
        }
    }

    /// The Settings panel page in Atrium Settings -> Extensions -> Vitruvian Pilot.
    func settingsPage(companion: CompanionStudioState = CompanionStudioState(),
                      decider: PilotDeciderPanelState = PilotDeciderPanelState(),
                      voice: PilotVoicePanelState = PilotVoicePanelState(),
                      fastlane: PilotFastLanePanelState = PilotFastLanePanelState(),
                      appNotes: PilotAppNotesPanelState = PilotAppNotesPanelState(),
                      pointer: PilotPointerPanelState = PilotPointerPanelState(),
                      workflows: PilotWorkflowPanelState = PilotWorkflowPanelState(),
                      telemetry: PilotTelemetryPanelState = PilotTelemetryPanelState(),
                      composer: Bool = false) -> UITree {
        UITree {
            decider.settingsBlocks(composer: composer)
            divider()
            voice.settingsBlocks()
            divider()
            fastlane.settingsBlocks(composer: composer)
            divider()
            appNotes.settingsBlocks(composer: composer)
            divider()
            pointer.settingsBlocks(composer: composer)
            divider()
            workflows.settingsBlocks(composer: composer)
            divider()
            telemetry.settingsBlocks(composer: composer)
            divider()
            companion.studioBlocks(composer: composer, standalone: true)
        }
    }

    /// The mark on the closed island and what it says to VoiceOver.
    func islandStatus() -> (state: StatusState, text: String) {
        if checks.screen == .running || checks.overlay == .running {
            return (.busy, "Pilot is running a check")
        }
        if !readiness.ready {
            return (.attention, "Pilot needs \(readiness.missing.joined(separator: " and ")) for Vitruvian Atrium")
        }
        if case .failed = checks.screen { return (.failure, "Pilot could not capture the screen") }
        if case .failed = checks.overlay { return (.failure, "Pilot could not draw its overlay") }
        return (.ok, "Pilot is ready")
    }

    static func permissionWords(_ granted: Bool) -> String {
        granted ? "Allowed for Vitruvian Atrium" : "Not allowed: turn it on for Vitruvian Atrium"
    }
}
