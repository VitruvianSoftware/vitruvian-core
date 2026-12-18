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

import FreefallCore
import VitruvianToolKit
import VitruvianToolProtocol

/// System Settings panes for the two permissions.
public enum PrivacyPane {
    public static let screenRecording = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    public static let accessibility = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
}

public extension PilotTool {
    /// The island page, assuming no `choice` or `composer` block features for
    /// callers that have not inspected `app.supports(...)`.
    func islandPage() -> UITree {
        islandPage(supportsChoice: false, supportsComposer: false)
    }

    /// The island page.
    func islandPage(supportsChoice: Bool, supportsComposer: Bool = false) -> UITree {
        let r = readiness
        let c = checks
        let modeTitle = Self.modeTitle(settings.mode)

        return UITree {
            heading("Vitruvian Pilot")
            text(.plain(Self.connectionSummary(connection: connection, settings: settings)), style: .secondary)

            if !r.screenRecording {
                row(nil, "Screen Recording", subtitle: .plain(Self.permissionWords(false)),
                    icon: "exclamationmark.triangle")
                link("Open Screen Recording settings", url: PrivacyPane.screenRecording)
            }
            if !r.accessibility {
                row(nil, "Accessibility", subtitle: .plain(Self.permissionWords(false)),
                    icon: "exclamationmark.triangle")
                link("Open Accessibility settings", url: PrivacyPane.accessibility)
            }

            if supportsComposer {
                field("ask", placeholder: "Ask Pilot to do something…", submitTitle: "Run", clearOnSubmit: true)
            } else {
                field("ask", placeholder: "Ask Pilot to do something…")
            }

            if supportsChoice {
                choice("mode", title: "Mode", value: settings.mode.rawValue, options: Self.modeOptions)
            } else {
                row(nil, "Action mode", subtitle: .plain(modeTitle), icon: "slider.horizontal.3")
            }

            if let snapshot = task {
                divider()
                row(nil, .plain(snapshot.title),
                    subtitle: .plain(Self.taskSubtitle(snapshot)),
                    icon: snapshot.isActive ? "bolt.circle" : "checkmark.circle",
                    trailing: .plain(snapshot.state))
                if snapshot.isActive {
                    button("stop", "Stop", style: .destructive)
                }
                if !snapshot.steps.isEmpty {
                    text(.plain(snapshot.steps.joined(separator: "\n")), style: .caption, lines: 6)
                }
            }

            if let reply = lastReply {
                row(nil, "Pilot", subtitle: .plain(reply), icon: "text.bubble")
            }
            if let error = lastError {
                row(nil, "Needs attention", subtitle: .plain(error), icon: "exclamationmark.octagon")
            }

            divider()
            row(nil, "Screen capture", subtitle: .plain(c.screen.summary), icon: c.screen.icon)
            row(nil, "Overlay", subtitle: .plain(c.overlay.summary), icon: c.overlay.icon)
            button("checkScreen", "Check screen capture", enabled: c.screen != .running)
            button("showOverlay", "Show the overlay", enabled: c.overlay != .running)
            button("reconnect", connection.isConnected ? "Reconnect brain" : "Connect brain",
                   enabled: !connection.isConnecting)
        }
    }

    /// The mark on the closed island and what it says to VoiceOver.
    func islandStatus() -> (state: StatusState, text: String) {
        if checks.screen == .running || checks.overlay == .running || connection.isConnecting || task?.isActive == true {
            return (.busy, task?.isActive == true ? "Pilot is running a task" : "Pilot is working")
        }
        if !readiness.ready {
            return (.attention, "Pilot needs \(readiness.missing.joined(separator: " and ")) for Vitruvian Atrium")
        }
        if case .failed = checks.screen { return (.failure, "Pilot could not capture the screen") }
        if case .failed = checks.overlay { return (.failure, "Pilot could not draw its overlay") }
        if case .failed(let reason) = connection { return (.failure, "Pilot could not connect: \(reason)") }
        if let error = lastError { return (.failure, error) }
        if case .connected(_, let provider) = connection {
            return (.ok, "Pilot is connected (\(provider))")
        }
        return (.ok, "Pilot is ready")
    }

    static func permissionWords(_ granted: Bool) -> String {
        granted ? "Allowed for Vitruvian Atrium" : "Not allowed: turn it on for Vitruvian Atrium"
    }

    static let modeOptions: [UIChoiceOption] = [
        UIChoiceOption(value: InputMode.dryRun.rawValue, title: "Dry-run (plan only)"),
        UIChoiceOption(value: InputMode.background.rawValue, title: "Background (no cursor move)"),
        UIChoiceOption(value: InputMode.drive.rawValue, title: "Drive (real mouse & keyboard)"),
        UIChoiceOption(value: InputMode.guide.rawValue, title: "Guide (show only)"),
    ]

    static func modeTitle(_ mode: InputMode) -> String {
        switch mode {
        case .dryRun: return "Dry-run (plan only)"
        case .background: return "Background (no cursor move)"
        case .drive: return "Drive (real mouse & keyboard)"
        case .guide: return "Guide (show only)"
        }
    }

    static func connectionSummary(connection: PilotConnectionState, settings: PilotSettings) -> String {
        let modeName = modeTitle(settings.mode)
        switch connection {
        case .disconnected:
            let model = settings.provider.isEmpty ? "Demo" : settings.provider
            return "Ready · \(model) · \(modeName)"
        case .startingBrain:
            return "Starting brain…"
        case .connecting:
            return "Connecting to brain…"
        case .connected(_, let provider):
            return "Connected · \(provider) · \(modeName)"
        case .failed(let reason):
            return "Connection failed: \(reason)"
        }
    }

    static func taskSubtitle(_ snapshot: PilotTaskSnapshot) -> String {
        if let detail = snapshot.detail, !detail.isEmpty {
            return "\(snapshot.label) · \(detail)"
        }
        return snapshot.label
    }
}
