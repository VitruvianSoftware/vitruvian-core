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

// Vitruvian Pilot executable (`bin/tool`): the Atrium Protocol 2 extension.
//
// The toolkit reads and answers Atrium on a thread of its own, so the main
// thread is free to run AppKit: upstream's overlay is an NSPanel and needs
// the main run loop. With VITRUVIAN_PILOT_DRY_RUN=1 nothing touches the
// screen and the toolkit runs on the main thread, without AppKit.

import AppKit
import Foundation
import FreefallCore
import PilotToolCore
import VitruvianToolKit
import VitruvianToolProtocol

let dryRun = isDryRun()
let tool = Tool(version: ToolVersion.current)
let pilot = PilotTool(
    runner: dryRun ? DryRunChecks() : LiveChecks(),
    transport: dryRun ? DryRunPilotSessionTransport() : LivePilotSessionTransport()
)

var island: Panel!

/// Shows what Pilot knows now: the island page and the closed island's mark.
func show(_ app: App, _ panel: Panel) {
    _ = panel.render(pilot.islandPage(
        supportsChoice: app.supports(.choice),
        supportsComposer: app.supports(.composer)
    ))
    let status = pilot.islandStatus()
    let activity: UIText? = pilot.task?.isActive == true ? .plain(pilot.task?.label ?? "Working") : nil
    do {
        try app.status(status.state, text: .plain(status.text), activity: activity)
    } catch {
        app.log("no status: \(error)")
    }
}

/// Bridges transport events from any thread back onto the toolkit's thread.
@Sendable
func forwardTransportEvent(_ event: PilotSessionEvent) {
    let waker = tool.waker
    waker.later { app in
        pilot.handle(event)
        show(app, island)
    }
}

func loadSettings(from app: App) -> PilotSettings {
    var prefs: [String: VitruvianToolProtocol.JSONValue] = [:]
    for key in ["provider", "coordinates", "mode", "brainURL"] {
        if let value = try? app.value(key) {
            prefs[key] = value
        }
    }
    return PilotSettings.from(preferences: prefs)
}

island = tool.panel(PilotTool.islandPanel, onOpen: { app, _ in
    pilot.refresh()
    return pilot.islandPage(
        supportsChoice: app.supports(.choice),
        supportsComposer: app.supports(.composer)
    )
}, onEvent: { app, panel, event in
    switch event.block {
    case "ask"?:
        if event.kind == .submit, let text = event.text {
            _ = pilot.submitPrompt(text, onEvent: forwardTransportEvent)
        }
    case "mode"?:
        if event.kind == .change, let raw = event.text, let mode = InputMode(rawValue: raw) {
            try? app.setValue(.string(raw), for: "mode")
            var updated = pilot.settings
            updated.mode = mode
            pilot.updateSettings(updated, onEvent: forwardTransportEvent)
        }
    case "stop"?:
        pilot.stopTask()
    case "reconnect"?:
        pilot.reconnect(onEvent: forwardTransportEvent)
    case "checkScreen"?:
        startScreen(app, panel)
        return .page(pilot.islandPage(
            supportsChoice: app.supports(.choice),
            supportsComposer: app.supports(.composer)
        ))
    case "showOverlay"?:
        startOverlay(app, panel)
        return .page(pilot.islandPage(
            supportsChoice: app.supports(.choice),
            supportsComposer: app.supports(.composer)
        ))
    default:
        return .keep
    }
    let status = pilot.islandStatus()
    _ = try? app.status(status.state, text: .plain(status.text))
    return .page(pilot.islandPage(
        supportsChoice: app.supports(.choice),
        supportsComposer: app.supports(.composer)
    ))
})

/// Results come back on other threads; the toolkit's waker brings them to
/// its own thread before they touch `pilot` or the app.
func startScreen(_ app: App, _ panel: Panel) {
    let waker = tool.waker
    pilot.startScreen { result in
        waker.later { app in
            pilot.finishScreen(result)
            show(app, panel)
            try? app.showMessage("Screen capture: \(result.summary)", icon: result.icon)
        }
    }
    show(app, panel)
}

func startOverlay(_ app: App, _ panel: Panel) {
    let waker = tool.waker
    pilot.startOverlay { result in
        waker.later { app in
            pilot.finishOverlay(result)
            show(app, panel)
            try? app.showMessage("Overlay: \(result.summary)", icon: result.icon)
        }
    }
    show(app, panel)
}

tool.command("checkScreen") { app in startScreen(app, island) }
tool.command("showOverlay") { app in startOverlay(app, island) }
tool.command("stop") { app in
    pilot.stopTask()
    show(app, island)
}
tool.command("reconnect") { app in
    pilot.reconnect(onEvent: forwardTransportEvent)
    show(app, island)
}

// The status goes when the program ends, so it is set each time it starts.
tool.onStart = { app in
    pilot.updateSettings(loadSettings(from: app), onEvent: forwardTransportEvent)
    show(app, island)
}

tool.onPreferencesChanged = { app, _ in
    pilot.updateSettings(loadSettings(from: app), onEvent: forwardTransportEvent)
    show(app, island)
}

// Permissions can change while Pilot runs; read them again now and then.
tool.every(seconds: 30) { app in
    let before = pilot.readiness
    pilot.refresh()
    if pilot.readiness != before { show(app, island) }
}

if dryRun {
    let code = tool.serve()
    pilot.disconnect()
    exit(code)
} else {
    let link = Thread {
        let code = tool.serve()
        pilot.disconnect()
        exit(code)
    }
    link.name = "vitruvian-pilot.link"
    link.stackSize = 8 << 20
    link.start()
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    app.run()
}
