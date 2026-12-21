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

import AppKit
import MacPermissions
import RemoteMenuCore
import ServiceManagement
import SwiftUI

@main
struct VitruvianRemoteApp: App {
    @NSApplicationDelegateAdaptor(RemoteAppDelegate.self) private var appDelegate
    @StateObject private var model = RemoteModel()

    var body: some Scene {
        MenuBarExtra {
            MenuContent(model: model)
        } label: {
            Image(nsImage: model.icon)
                .accessibilityLabel("Vitruvian Remote: \(model.snapshot.agentLine)")
        }
        .menuBarExtraStyle(.menu)
    }
}

/// Answers the Finder right-click "Send File via Vitruvian Remote" service
/// (`NSServices` in Info.plist). `NSApplication.servicesProvider` does not retain
/// its provider, so the app delegate owns it.
final class FinderServiceProvider: NSObject {
    private let resolveSupervisor: () -> AgentSupervisor

    init(resolveSupervisor: @escaping () -> AgentSupervisor = {
        let appProfile = RemoteProfile.app()
        let active = FinderService.resolveActiveProfile(appProfile: appProfile)
        return AgentSupervisor(profile: active)
    }) {
        self.resolveSupervisor = resolveSupervisor
    }

    @objc func sendViaVitruvianRemote(
        _ pboard: NSPasteboard,
        userData: String?,
        error: AutoreleasingUnsafeMutablePointer<NSString?>
    ) {
        let paths = FinderService.extractFilePaths(from: pboard)
        guard !paths.isEmpty else {
            error.pointee = "No files found to send." as NSString
            return
        }
        let supervisor = self.resolveSupervisor()
        // Never block Finder on the transfer.
        DispatchQueue.global(qos: .userInitiated).async {
            _ = supervisor.sendFiles(paths, notify: true)
        }
    }
}

final class RemoteAppDelegate: NSObject, NSApplicationDelegate {
    private var servicesProvider: FinderServiceProvider?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let appProfile = RemoteProfile.app()
        let provider = FinderServiceProvider()
        servicesProvider = provider
        NSApplication.shared.servicesProvider = provider
        NSUpdateDynamicServices()

        // The extension's Automator workflow would show a second identical Finder item.
        DispatchQueue.global(qos: .utility).async {
            if FinderService.isInstalled() {
                let supervisor = AgentSupervisor(profile: appProfile)
                _ = supervisor.installFinderService(remove: true)
            }
        }
    }
}

struct MenuContent: View {
    @ObservedObject var model: RemoteModel

    var body: some View {
        switch model.role {
        case .quietChosen, .quietAsking:
            Text("Vitruvian Extension in Use")
            Text("The Vitruvian Remote extension is managing port 7411.")
            Divider()
            Button("Use the Standalone App Instead…") { model.switchToStandaloneApp() }
            Button("Open Vitruvian") { model.openVitruvianApp() }
        case .activeAsking, .activeChosen, .activeAlone:
            if model.role == .activeAsking {
                Text("Both Standalone App & Extension Installed")
                Button("Use the Vitruvian Extension Instead…") { model.switchToExtension() }
                Button("Keep Using the Standalone App") { model.keepUsingStandaloneApp() }
                Divider()
            } else if model.role == .activeChosen {
                Button("Use the Vitruvian Extension Instead…") { model.switchToExtension() }
                Divider()
            }

            Text(model.snapshot.agentLine)
            if let phone = model.snapshot.phoneLine() {
                Text(phone)
            }
            if let update = model.snapshot.phoneUpdateLine {
                Text(update)
            }
            if let tailnet = model.snapshot.tailnetLine {
                Text(tailnet)
            }
            if let notify = model.snapshot.notificationsLine {
                Text(notify)
            }

            Divider()

            switch model.snapshot.state {
            case .notInstalled:
                Button("Copy Install Command") { model.copyInstallCommand() }
            default:
                Button("Mirror Phone") { model.mirrorPhone() }
                if model.mirroring {
                    Button("Show Phone Apps") { model.showPhoneApps() }
                    Button("Stop Mirroring") { model.stopMirroring() }
                }
                Button("Pair Phone for Mirroring…") { model.pairForMirroring() }
                Divider()
                Button("Pair with QR Code…") { model.pairWithQR() }
                Button("Pair with a Code…") { model.pairPhone() }
                Button("Restart Mac Helper") { model.restartAgent() }
                Button("Open Mac Helper Log") { model.openLog() }
                Button("Permissions…") { model.showPermissions() }
                Divider()
                Button("Unpair All Phones…") { model.unpairAll() }
            }
        }

        Divider()

        Toggle("Open at Login", isOn: Binding(
            get: { model.opensAtLogin },
            set: { model.setOpensAtLogin($0) }
        ))
        Button("Quit Vitruvian Remote") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }
}

@MainActor
final class RemoteModel: ObservableObject {
    @Published private(set) var snapshot = StatusSnapshot(state: .down)
    @Published private(set) var role: RemoteRole = .activeAlone
    @Published private(set) var opensAtLogin = SMAppService.mainApp.status == .enabled
    /// Whether a phone-mirroring window is open (docs/phone-mirror.md).
    @Published private(set) var mirroring = false

    private let profile = RemoteProfile.app()
    private let client: AgentClient
    private let paths = AgentPaths()
    private lazy var mirror = PhoneMirror(
        logURL: paths.log.deletingLastPathComponent().appendingPathComponent("vitruvian-remote-mirror.log"),
        localNetworkApp: "Vitruvian Remote"
    )
    /// The Mac helper's permissions, read from the agent; the window and its
    /// first-run showing share it.
    private let permissions: RemotePermissionsModel
    private let baseIcon: NSImage = {
        let img = NSImage(named: "MenuIcon") ?? NSImage(systemSymbolName: "antenna.radiowaves.left.and.right",
                                                         accessibilityDescription: nil)!
        img.isTemplate = true
        return img
    }()

    init() {
        let client = AgentClient(binaryURL: profile.agentBinaryURL)
        self.client = client
        self.permissions = RemotePermissionsModel(source: RemotePermissions.helperSource(client: client))
        Task { await pollForever() }
    }

    /// Full-strength glyph while the agent is healthy; faded when it is down,
    /// stale, or quiet because the extension was chosen.
    var icon: NSImage {
        if role.isActive, snapshot.state.isHealthy, snapshot.tailnetReachable != false { return baseIcon }
        let faded = NSImage(size: baseIcon.size, flipped: false) { rect in
            self.baseIcon.draw(in: rect, from: .zero, operation: .sourceOver, fraction: 0.35)
            return true
        }
        faded.isTemplate = true
        return faded
    }

    private func pollForever() async {
        while !Task.isCancelled {
            await refresh()
            try? await Task.sleep(nanoseconds: 5_000_000_000)
        }
    }

    func refresh() async {
        let choice = RemoteChoiceFile.read(at: profile.choiceFileURL)
        let extInstalled = RemoteCoexistence.isExtensionInstalled(choice: choice)
        let currentRole = RemoteRole.resolve(
            for: .app,
            choice: choice,
            appInstalled: true,
            extensionInstalled: extInstalled
        )
        role = currentRole
        if currentRole.isActive {
            snapshot = await client.snapshot()
        } else {
            snapshot = StatusSnapshot(state: .down)
        }
        opensAtLogin = SMAppService.mainApp.status == .enabled
        mirroring = mirror.isRunning
        await refreshPermissions()
    }

    /// While this app runs the Mac helper and it answers, read its permission
    /// report: it points the rows at the app macOS holds responsible, and the
    /// first report opens the first-run window (once per launch, and only
    /// when the list has a row the person hasn't been shown). An agent too old
    /// to report opens nothing, so the window is still to come after it updates.
    private func refreshPermissions() async {
        guard role.isActive else { return }
        switch snapshot.state {
        case .running, .stale:
            if permissions.update(with: await client.fetchPermissions()) {
                PermissionsWindowController.presentIfNeeded(appName: "Vitruvian Remote", center: permissions.center)
            }
        case .notInstalled, .down:
            break
        }
    }

    func showPermissions() {
        PermissionsWindowController.present(appName: "Vitruvian Remote", center: permissions.center)
    }

    // MARK: Coexistence Actions

    func keepUsingStandaloneApp() {
        _ = try? RemoteChoiceFile.choose(.app, at: profile.choiceFileURL)
        Task { await refresh() }
    }

    func switchToStandaloneApp() {
        NSApp.activate(ignoringOtherApps: true)
        let choice = RemoteChoiceFile.read(at: profile.choiceFileURL)
        let alert = NSAlert()
        alert.messageText = "Use the Standalone Vitruvian Remote App?"
        alert.informativeText = "This will switch port 7411 back to the standalone LaunchAgent and put the Vitruvian extension into quiet mode."
        let copyCheckbox = NSButton(checkboxWithTitle: "Copy pairing, tokens, and settings from the Vitruvian extension", target: nil, action: nil)
        copyCheckbox.state = .on
        alert.accessoryView = copyCheckbox
        alert.addButton(withTitle: "Use Standalone App")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }

        if copyCheckbox.state == .on,
           let extProfile = RemoteCoexistence.extensionProfile(from: choice)
        {
            _ = try? RemoteDataCopy.copy(from: extProfile, to: profile)
        }
        _ = try? RemoteChoiceFile.choose(.app, at: profile.choiceFileURL)
        let sup = AgentSupervisor(profile: profile)
        let settings = RemoteSettingsStore(profile: profile).load()
        _ = sup.restartAgent(settings: settings)
        Task { await refresh() }
    }

    func switchToExtension() {
        NSApp.activate(ignoringOtherApps: true)
        let choice = RemoteChoiceFile.read(at: profile.choiceFileURL)
        let alert = NSAlert()
        alert.messageText = "Switch to the Vitruvian Remote Extension?"
        alert.informativeText = "The Vitruvian extension will manage the Mac helper on port 7411, and this standalone app will quit."
        let copyCheckbox = NSButton(checkboxWithTitle: "Copy pairing, tokens, and settings into the extension", target: nil, action: nil)
        copyCheckbox.state = .on
        alert.accessoryView = copyCheckbox
        alert.addButton(withTitle: "Switch & Quit Standalone App")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }

        if copyCheckbox.state == .on,
           let extProfile = RemoteCoexistence.extensionProfile(from: choice)
        {
            _ = try? RemoteDataCopy.copy(from: profile, to: extProfile)
        }
        _ = try? RemoteChoiceFile.choose(.extension, at: profile.choiceFileURL)
        try? SMAppService.mainApp.unregister()
        let sup = AgentSupervisor(profile: profile)
        sup.stopStandaloneAgent(disableLaunchAgentAtLogin: true)
        NSApp.terminate(nil)
    }

    func openVitruvianApp() {
        let candidates = [
            URL(fileURLWithPath: "/Applications/Vitruvian Atrium.app"),
            FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Applications/Vitruvian Atrium.app"),
        ]
        if let appURL = candidates.first(where: { FileManager.default.fileExists(atPath: $0.path) }) {
            NSWorkspace.shared.openApplication(at: appURL, configuration: NSWorkspace.OpenConfiguration())
        }
    }

    // MARK: Actions

    func pairPhone() {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.messageText = "Pair a Phone"
        alert.informativeText = "Open Vitruvian Remote on the phone and type the six-digit code it shows. The code works once, for five minutes."
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 200, height: 24))
        field.placeholderString = "123456"
        alert.accessoryView = field
        alert.addButton(withTitle: "Pair")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        guard let code = PairCode.normalize(field.stringValue) else {
            showError("That isn't a six-digit code", "Type exactly the six digits the phone shows.")
            return
        }
        Task {
            let r = await Runner.run(profile.agentBinaryURL, ["pair", code])
            if r.succeeded {
                showInfo("Pairing is open", "The phone showing \(code) will connect within a few seconds.")
            } else {
                showError("Pairing failed", r.firstErrorLine ?? "The Mac helper exited with code \(r.exitCode).")
            }
            await refresh()
        }
    }

    // MARK: Phone mirroring

    func mirrorPhone() {
        let mirror = mirror
        let model = snapshot.phone?.device?.model
        Task {
            let outcome = await Task.detached { mirror.start(pairedModel: model) }.value
            if case .failed(let why) = outcome { showError("Couldn't mirror the phone", why) }
            mirroring = mirror.isRunning
        }
    }

    func showPhoneApps() {
        let mirror = mirror
        Task {
            let outcome = await Task.detached { mirror.showApps() }.value
            if case .failed(let why) = outcome { showError("Couldn't show the phone's apps", why) }
        }
    }

    func stopMirroring() {
        mirror.stop()
        mirroring = false
    }

    /// Pairs this Mac's ADB with the phone once, from the phone's Wireless
    /// debugging → Pair device with pairing code screen.
    func pairForMirroring() {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.messageText = "Pair Phone for Mirroring"
        alert.informativeText = "On the phone: Settings → System → Developer options → Wireless debugging → Pair device with pairing code. Type the IP address & port and the six-digit code it shows."
        let stack = NSStackView(frame: NSRect(x: 0, y: 0, width: 260, height: 56))
        stack.orientation = .vertical
        stack.alignment = .leading
        let address = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        address.placeholderString = "192.168.1.20:37123"
        let code = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        code.placeholderString = "123456"
        stack.addArrangedSubview(address)
        stack.addArrangedSubview(code)
        alert.accessoryView = stack
        alert.addButton(withTitle: "Pair")
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = address
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        guard let pairing = PhoneMirrorPlan.parsePairing("\(address.stringValue) \(code.stringValue)") else {
            showError("That doesn't look right", "Type the address with its port (like 192.168.1.20:37123) and the six-digit code.")
            return
        }
        let mirror = mirror
        Task {
            let outcome = await Task.detached { mirror.pair(hostPort: pairing.hostPort, code: pairing.code) }.value
            switch outcome {
            case .failed(let why): showError("Pairing failed", why)
            default: showInfo("Paired for mirroring", outcome.message)
            }
        }
    }

    /// Opens a pairing window for a code this Mac chooses, then shows it as a
    /// QR code pointing at the agent's /pair page over Tailscale.
    func pairWithQR() {
        guard let address = QRPairing.tailscaleAddress() else {
            showError("No Tailscale address",
                      "The phone reaches this Mac over Tailscale, and Tailscale isn't up here. Start it, or use Pair with a Code.")
            return
        }
        let code = QRPairing.newCode()
        guard let url = QRPairing.pageURL(address: address, code: code, name: QRPairing.thisMacName()) else { return }
        Task {
            // A QR the phone can't open is worse than none: check first.
            guard await client.answers(on: address) else {
                showError("The phone can't reach the Mac helper",
                          "The Mac helper isn't answering on this Mac's Tailscale address (\(address)). Choose Restart Mac Helper, then try again.")
                return
            }
            let r = await Runner.run(profile.agentBinaryURL, ["pair", code])
            guard r.succeeded else {
                showError("Couldn't open pairing", r.firstErrorLine ?? "The Mac helper exited with code \(r.exitCode).")
                return
            }
            // The agent's window is five minutes from now; show the same.
            QRWindowController.shared.show(url: url, address: address, expires: Date().addingTimeInterval(5 * 60))
        }
    }

    func restartAgent() {
        Task {
            let r = await Runner.run(URL(fileURLWithPath: "/bin/launchctl"), AgentPaths.restartArguments(uid: getuid()))
            if !r.succeeded {
                showError("Couldn't restart the Mac helper", r.firstErrorLine ?? "launchctl exited with code \(r.exitCode).")
            }
            try? await Task.sleep(nanoseconds: 1_500_000_000)
            await refresh()
        }
    }

    func openLog() {
        guard FileManager.default.fileExists(atPath: paths.log.path) else {
            showError("No log yet", "The Mac helper hasn't written \(paths.log.path).")
            return
        }
        let console = URL(fileURLWithPath: "/System/Applications/Utilities/Console.app")
        NSWorkspace.shared.open([paths.log], withApplicationAt: console, configuration: NSWorkspace.OpenConfiguration())
    }

    func unpairAll() {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Unpair every phone?"
        alert.informativeText = "Every paired phone loses access immediately and has to pair again. Use this if a phone is lost."
        alert.addButton(withTitle: "Unpair All")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        Task {
            // stdout carries the new token: it is dropped here, never shown.
            let r = await Runner.run(profile.agentBinaryURL, ["token", "--rotate"])
            if r.succeeded {
                showInfo("All phones unpaired", "Pair a phone again whenever you're ready.")
            } else {
                showError("Couldn't unpair", r.firstErrorLine ?? "The Mac helper exited with code \(r.exitCode).")
            }
            await refresh()
        }
    }

    func copyInstallCommand() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(AgentPaths.installCommand, forType: .string)
    }

    func setOpensAtLogin(_ on: Bool) {
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        } catch {
            showError("Couldn't change Open at Login", error.localizedDescription)
        }
        opensAtLogin = SMAppService.mainApp.status == .enabled
    }

    // MARK: Dialogs

    private func showInfo(_ title: String, _ text: String) {
        present(title, text, style: .informational)
    }

    private func showError(_ title: String, _ text: String) {
        present(title, text, style: .warning)
    }

    private func present(_ title: String, _ text: String, style: NSAlert.Style) {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.alertStyle = style
        alert.messageText = title
        alert.informativeText = text
        alert.runModal()
    }
}
