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

// The Vitruvian Remote extension executable (`dev.vitruvian.remote`, `bin/tool`).
// Links `VitruvianToolKit` (1.9.4+ drains the autorelease pool per `Tool.serve` turn).

import Foundation
import RemoteMenuCore
import RemoteToolCore
import VitruvianToolKit
import VitruvianToolProtocol

let tool = Tool(version: RemoteVersion.current)
let controller = RemoteToolController.fromEnvironment()

let islandPanel = tool.panel(
    RemoteToolController.islandPanelID,
    onOpen: { app, _ in
        let tree = controller.islandPage()
        controller.syncClosedIslandStatus(to: app)
        return tree
    },
    onEvent: { app, _, event in
        controller.handleIslandEvent(event, app: app)
    }
)

let settingsPanel = tool.panel(
    RemoteToolController.settingsPanelID,
    onOpen: { app, _ in
        let tree = controller.settingsPage()
        controller.syncClosedIslandStatus(to: app)
        return tree
    },
    onEvent: { app, _, event in
        controller.handleSettingsEvent(event, app: app)
    }
)

let smsPanel = tool.panel(
    RemoteToolController.smsPanelID,
    onOpen: { app, _ in
        let tree = controller.smsPage()
        controller.syncClosedIslandStatus(to: app)
        return tree
    },
    onEvent: { app, _, event in
        controller.handleSmsEvent(event, app: app)
    }
)

let phoneFilesPanel = tool.panel(
    RemoteToolController.phoneFilesPanelID,
    onOpen: { app, _ in
        let tree = controller.phoneFilesPage()
        controller.syncClosedIslandStatus(to: app)
        return tree
    },
    onEvent: { app, _, event in
        controller.handlePhoneFilesEvent(event, app: app)
    }
)

for commandID in RemoteToolController.Command.all {
    tool.command(commandID) { app in
        try controller.runCommand(commandID, app: app)
    }
}

/// Best effort and off the serve loop: installs the Finder workflow when this extension is
/// the only door. A failing (or stand-in) agent binary never affects startup.
func reconcileFinderService() {
    let profile = controller.profile
    let home = controller.home
    let supervisor = controller.supervisor
    DispatchQueue.global(qos: .utility).async {
        guard FinderService.shouldAutoInstallWorkflow(
            door: profile.door,
            standaloneAppInstalled: FinderService.isStandaloneAppBundleInstalled(home: home),
            optedOut: FinderService.isOptedOut(configDir: profile.configDirURL)
        ) else { return }
        let servicesDir = FinderService.defaultServicesDirectory(home: home)
        if !FinderService.isInstalled(servicesDir: servicesDir) {
            _ = supervisor.installFinderService(
                servicesDir: servicesDir,
                agentBin: profile.agentBinaryURL
            )
        }
    }
}

// A mirrored phone notification arrives on the Mac helper's event stream, off
// the loop; it is posted as a banner on the loop.
let waker = tool.waker
controller.phoneBannerSink = { item in
    waker.later { app in try controller.postPhoneBanner(item, app: app) }
}

tool.onStart = { app in
    // The app's hello has been read: whether it draws sections is known.
    controller.offersSections = app.supports(.sections)
    controller.offersMessages = app.supports(.messages)
    controller.offersComposer = app.supports(.composer)
    controller.start()
    controller.syncClosedIslandStatus(to: app)
    reconcileFinderService()
}

tool.every(seconds: 5) { app in
    let anyPanelOpen = islandPanel.isOpen || settingsPanel.isOpen || smsPanel.isOpen || phoneFilesPanel.isOpen
    guard let state = controller.backgroundPollIfDue(anyPanelOpen: anyPanelOpen) else { return }
    controller.syncClosedIslandStatus(to: app)
    if islandPanel.isOpen {
        _ = islandPanel.render(RemotePages.islandPage(state))
    }
    if settingsPanel.isOpen {
        _ = settingsPanel.render(RemotePages.settingsPage(state))
    }
    if smsPanel.isOpen {
        _ = smsPanel.render(RemotePages.smsPage(state))
    }
    if phoneFilesPanel.isOpen {
        _ = phoneFilesPanel.render(RemotePages.phoneFilesPage(state))
    }
}

let exitCode = tool.serve()
controller.stop()
exit(exitCode)
