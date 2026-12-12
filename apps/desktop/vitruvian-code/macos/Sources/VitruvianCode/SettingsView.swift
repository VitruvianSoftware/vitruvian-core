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

import MacPermissions
import SwiftUI
import VitruvianCodeCore
import VitruvianCodeUI

/// Settings window for configuring the bot's .env file.
struct SettingsView: View {
    @ObservedObject var configManager: ConfigManager
    @ObservedObject var botManager: BotManager
    @ObservedObject var host: StandaloneHost
    @ObservedObject var updateChecker: UpdateChecker
    /// The ACP registry list, made with the view so the sheet always has it.
    /// It was made on first tap before, and the sheet, built with the
    /// value from before that tap, showed an empty box.
    @StateObject private var registryList: ACPRegistryAgentList

    init(configManager: ConfigManager, botManager: BotManager, host: StandaloneHost, updateChecker: UpdateChecker) {
        self.configManager = configManager
        self.botManager = botManager
        self.host = host
        self.updateChecker = updateChecker
        // Making the list reads nothing and installs nothing: the sheet loads the registry when it opens.
        _registryList = StateObject(wrappedValue: ACPRegistryAgentList(installer: configManager.makeRegistryInstaller()))
    }
    private let chatStrings = VitruvianCodeChatStrings()
    @State private var showSaveConfirmation = false
    /// What the last Save returned; decides which message the confirmation shows.
    @State private var saveSucceeded = true
    /// The failure line, worded at the moment the save failed. Reading the
    /// engine's problem while drawing would show a later, unrelated one (a
    /// failed Start, say) as the reason for this save.
    @State private var saveFailureText = "Could not save .env"
    /// Counts saves. An auto-hide timer only acts if no newer save has
    /// happened since it was scheduled, so an old "Saved!" timer cannot hide
    /// a later failure.
    @State private var saveCounter = 0
    @State private var showAddProviderForm = false
    @State private var newProviderName = ""
    @State private var newProviderTemplate = ""
    @State private var showRegistryPicker = false

    /// The Claude provider's connection: choosing "Claude ACP" installs its adapter.
    private var claudeConnection: AgentConnectionKind? {
        configManager.providers.first { $0.id == CLIProvider.claude.id }?.connection
    }

    private func installClaudeAdapter() {
        let list = registryList
        Task {
            guard let adapter = await list.installClaudeAdapter(),
                  let index = configManager.providers.firstIndex(where: { $0.id == CLIProvider.claude.id }) else { return }
            configManager.providers[index].registryAgent = adapter
        }
    }
    // Antigravity tab state, loaded off the main thread on appear.
    @State private var agyPath: String? = nil
    @State private var agyVersion: String? = nil
    @State private var agyChecked = false
    @State private var agyModels: [AgyInfo.Model] = []
    @State private var loadingModels = false
    @State private var useCustomModel = false

        var body: some View {
        VStack(spacing: 0) {
            TabView {
                // Tab 1: General (App & Telegram)
                Form {
                    Section(header: Text("App")) {


                HStack {
                    Text("")
                        .frame(width: 120, alignment: .trailing)
                    Toggle("Auto-start bot when app launches", isOn: $configManager.autoStart)
                }

                HStack {
                    Text("")
                        .frame(width: 120, alignment: .trailing)
                    TimelineSideToggle(session: botManager.engine.session)
                }

                HStack {
                    Text("Quick Prompt Hotkey")
                        .frame(width: 120, alignment: .trailing)
                    HotkeyRecorderView(
                        key: $configManager.hotkeyKey,
                        modifiers: $configManager.hotkeyModifiers
                    )
                }
            }
                    
                    Section(header: Text("Telegram")) {
                HStack {
                    Text("Bot Token")
                        .frame(width: 120, alignment: .trailing)
                    SecureField("From @BotFather", text: $configManager.botToken)
                        .textFieldStyle(.roundedBorder)
                }

                HStack {
                    Text("Allowed User IDs")
                        .frame(width: 120, alignment: .trailing)
                    TextField("Comma-separated IDs", text: $configManager.allowedUserIds)
                        .textFieldStyle(.roundedBorder)
                }
            }
                }
                .formStyle(.grouped)
                .tabItem { Label("General", systemImage: "gearshape") }
                
                // Tab 2: Antigravity CLI
                Form {
                    Section {
                        HStack(alignment: .firstTextBaseline) {
                            Text("Status")
                                .frame(width: 120, alignment: .trailing)
                            if !agyChecked {
                                ProgressView().controlSize(.small)
                                Text("Checking…").foregroundStyle(.secondary)
                            } else if let path = agyPath {
                                Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text("agy \(agyVersion ?? "")").font(.body)
                                    Text(path).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                                }
                            } else {
                                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text("Not installed")
                                    Text("Google retired Gemini CLI; the bot and Quick Prompt need the Antigravity CLI.")
                                        .font(.caption).foregroundStyle(.secondary)
                                    Link("Install from antigravity.google", destination: URL(string: "https://antigravity.google")!)
                                        .font(.caption)
                                }
                            }
                            Spacer()
                            Button {
                                refreshAgyStatus()
                            } label: { Image(systemName: "arrow.clockwise") }
                            .buttonStyle(.plain)
                            .help("Re-check the agy install")
                        }
                    } header: {
                        Text("Antigravity CLI (agy)")
                    }

                    Section {
                        HStack {
                            Text("Working Directory")
                                .frame(width: 120, alignment: .trailing)
                            TextField("/path/to/project", text: $configManager.workingDirectory)
                                .textFieldStyle(.roundedBorder)
                            Button("Browse") {
                                selectDirectory()
                            }
                        }

                        HStack(alignment: .top) {
                            Text("Approval Mode")
                                .frame(width: 120, alignment: .trailing)
                            VStack(alignment: .leading, spacing: 4) {
                                Picker("", selection: $configManager.approvalMode) {
                                    ForEach(VitruvianCodeApprovalMode.globalChoices) { mode in
                                        Text(approvalModeLabel(mode)).tag(mode.rawValue)
                                    }
                                }
                                .labelsHidden()
                                Text(approvalModeHelp)
                                    .font(.caption)
                                    .foregroundStyle(configManager.approvalMode == "default" ? .orange : .secondary)
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                        }

                        HStack(alignment: .top) {
                            Text("Model")
                                .frame(width: 120, alignment: .trailing)
                            VStack(alignment: .leading, spacing: 4) {
                                if useCustomModel || (agyModels.isEmpty && !loadingModels) {
                                    TextField("Leave empty for agy's default", text: $configManager.model)
                                        .textFieldStyle(.roundedBorder)
                                } else {
                                    Picker("", selection: $configManager.model) {
                                        Text("agy default").tag("")
                                        ForEach(agyModels) { m in
                                            Text("\(m.name)  ·  \(m.id)").tag(m.id)
                                        }
                                        if !configManager.model.isEmpty && !agyModels.contains(where: { $0.id == configManager.model }) {
                                            Text(configManager.model).tag(configManager.model)
                                        }
                                    }
                                    .labelsHidden()
                                }
                                HStack(spacing: 8) {
                                    if loadingModels {
                                        ProgressView().controlSize(.mini)
                                        Text("Fetching models from agy…").font(.caption).foregroundStyle(.secondary)
                                    } else if !agyModels.isEmpty {
                                        Toggle("Type a model id instead", isOn: $useCustomModel)
                                            .toggleStyle(.checkbox)
                                            .font(.caption)
                                    }
                                }
                            }
                        }

                        HStack(alignment: .top) {
                            Text("Effort")
                                .frame(width: 120, alignment: .trailing)
                            VStack(alignment: .leading, spacing: 4) {
                                Picker("", selection: $configManager.effort) {
                                    Text("agy default").tag("")
                                    Text("Low — fastest").tag("low")
                                    Text("Medium").tag("medium")
                                    Text("High — deepest reasoning, slowest").tag("high")
                                    // A word in `.env` that is none of the
                                    // rows above is shown as itself, and
                                    // kept until another row is picked.
                                    if let written = configManager.effortFromFile {
                                        Text("\(written) (from .env)").tag(written)
                                    }
                                }
                                .labelsHidden()
                                Text("Passed as --effort. High also raises the bot's wait to 10 minutes.")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    } header: {
                        Text("Runs")
                    } footer: {
                        Text("These apply to Telegram and to Quick Prompt. The bot reads them from ~/.config/vitruvian-code/.env after Save.")
                    }
                }
                .formStyle(.grouped)
                .tabItem { Label("Antigravity", systemImage: "terminal") }
                .onAppear { refreshAgyStatus() }

                // Tab 3: Providers (AI Backend)
                Form {
                    // ── AI Backend ──
            Section(header: Text("AI Backend")) {
                HStack {
                    Text("Active Provider")
                        .frame(width: 120, alignment: .trailing)
                    Picker("", selection: $configManager.activeProviderId) {
                        ForEach(configManager.providers) { provider in
                            Text(provider.name).tag(provider.id)
                        }
                    }
                    .labelsHidden()
                }

                // Provider list
                VStack(alignment: .leading, spacing: 4) {
                    ForEach($configManager.providers) { $provider in
                        ProviderRow(
                            provider: $provider,
                            isActive: configManager.activeProviderId == provider.id,
                            strings: chatStrings,
                            onDelete: provider.isBuiltIn ? nil : {
                                // Read the row before removing it: `provider` reads the list by
                                // position, so after the removal it is past the end for the last row.
                                let removed = provider.shared
                                configManager.providers.removeAll { $0.id == removed.id }
                                if configManager.activeProviderId == removed.id {
                                    configManager.activeProviderId = CLIProvider.antigravity.id
                                }
                                if removed.registryAgent != nil {
                                    // Its installed copy goes once no provider runs it.
                                    let list = registryList
                                    let remaining = configManager.providers.map(\.shared)
                                    Task { await list.removed(removed, remaining: remaining) }
                                }
                            }
                        )
                    }
                }

                if claudeConnection == .claudeACP {
                    if registryList.isInstallingClaudeAdapter {
                        HStack(spacing: 6) {
                            ProgressView().controlSize(.small)
                            Text("Installing the Claude ACP adapter…").font(.caption).foregroundStyle(.secondary)
                        }
                    } else if let error = registryList.claudeAdapterError {
                        HStack(spacing: 6) {
                            Text(error).font(.caption).foregroundStyle(.red).lineLimit(3)
                            Button("Try again") { installClaudeAdapter() }.controlSize(.small)
                        }
                    }
                }

                // Add custom provider
                if showAddProviderForm {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            Text("Name")
                                .frame(width: 80, alignment: .trailing)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            TextField("e.g. Aider", text: $newProviderName)
                                .textFieldStyle(.roundedBorder)
                                .font(.caption)
                        }
                        HStack(alignment: .top) {
                            Text("Command")
                                .frame(width: 80, alignment: .trailing)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            TextField("/usr/local/bin/aider --message \"{prompt}\"", text: $newProviderTemplate)
                                .textFieldStyle(.roundedBorder)
                                .font(.caption)
                        }
                        Text("Use {prompt} for the user's message, {model} for the active model.")
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                            .padding(.leading, 84)
                        HStack {
                            Spacer()
                            Button("Cancel") {
                                showAddProviderForm = false
                                newProviderName = ""
                                newProviderTemplate = ""
                            }
                            .controlSize(.small)
                            Button("Add") {
                                guard !newProviderName.isEmpty, !newProviderTemplate.isEmpty else { return }
                                let p = CLIProvider(id: UUID(), name: newProviderName,
                                                   commandTemplate: newProviderTemplate, isBuiltIn: false)
                                configManager.providers.append(p)
                                showAddProviderForm = false
                                newProviderName = ""
                                newProviderTemplate = ""
                            }
                            .controlSize(.small)
                            .buttonStyle(.borderedProminent)
                            .disabled(newProviderName.isEmpty || newProviderTemplate.isEmpty)
                        }
                    }
                    .padding(.vertical, 4)
                } else {
                    HStack(spacing: 16) {
                        Button("+ Add Custom Provider") {
                            showAddProviderForm = true
                        }
                        Button("+ Add from ACP Registry") {
                            showRegistryPicker = true
                        }
                    }
                    .controlSize(.small)
                    .buttonStyle(.plain)
                    .foregroundStyle(.blue)
                    .sheet(isPresented: $showRegistryPicker) {
                        RegistryAgentPicker(list: registryList, configManager: configManager) {
                            showRegistryPicker = false
                        }
                    }
                }
            }
                }
                .formStyle(.grouped)
                .tabItem { Label("Providers", systemImage: "network") }
                .onChange(of: claudeConnection) { _, connection in
                    // Choosing "Claude ACP" is the user's add: install its adapter (an install
                    // already in place is reused). Nothing else installs it.
                    if connection == .claudeACP { installClaudeAdapter() }
                }

                // Tab 4: Permissions, the same rows and center as the first-run step.
                PermissionsSettingsView(center: AppDelegate.permissionCenter)
                    .tabItem { Label("Permissions", systemImage: "lock.shield") }

                // Tab 5: About
                AboutTabView(updateChecker: updateChecker, autoCheckUpdates: $configManager.autoCheckUpdates)
                    .tabItem { Label("About", systemImage: "info.circle") }
            }
            
            // ── Status ──
            HStack {
                Text(configManager.configStatus)
                    .font(.caption)
                    .foregroundColor(.secondary)

                Spacer()

                if showSaveConfirmation {
                    if saveSucceeded {
                        Text("✅ Saved!")
                            .font(.caption)
                            .foregroundColor(.green)
                            .transition(.opacity)
                    } else {
                        // Long reasons wrap rather than being cut off.
                        Text(saveFailureText)
                            .font(.caption)
                            .foregroundColor(.red)
                            .lineLimit(2)
                            .fixedSize(horizontal: false, vertical: true)
                            .transition(.opacity)
                    }
                }

                Button("Save") {
                    showSaveResult(configManager.save())
                }
                .buttonStyle(.borderedProminent)

                if botManager.isRunning {
                    Button("Save & Restart") {
                        // Restarting after a failed save would run the old settings.
                        let saved = configManager.save()
                        if saved {
                            botManager.restart()
                        }
                        showSaveResult(saved)
                    }
                    .buttonStyle(.bordered)
                }
            }
            .padding(.horizontal, 20)
            .padding(.top, 6)
        }
        .padding()
        .frame(minWidth: 520, maxWidth: .infinity, minHeight: 460, maxHeight: .infinity)
    }

    /// Shows what a Save did. "Saved!" fades after two seconds; a failure
    /// stays until the next save, because the person may not be looking when
    /// it happens and nothing else on screen says the settings were lost.
    private func showSaveResult(_ saved: Bool) {
        saveSucceeded = saved
        saveCounter += 1
        let thisSave = saveCounter

        if !saved {
            saveFailureText = failureText(for: botManager.engine.problem)
        }
        withAnimation {
            showSaveConfirmation = true
        }
        guard saved else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
            guard thisSave == saveCounter else { return }
            withAnimation {
                showSaveConfirmation = false
            }
        }
    }

    /// The line for a failed save. The generic save failure adds nothing
    /// ("The settings could not be saved" would only repeat it, and the
    /// hotkey and provider settings were saved), so only a more specific
    /// reason, such as the bot folder being missing, is appended.
    private func failureText(for problem: VitruvianCodeEngine.Problem?) -> String {
        guard let problem, problem != .saveFailed,
              let reason = botManager.engine.problemDescription else {
            return "Could not save .env"
        }
        return "Could not save .env: \(reason)"
    }

    private func approvalModeLabel(_ mode: VitruvianCodeApprovalMode) -> String {
        switch mode {
        case .yolo: return "YOLO — auto-approve everything"
        case .acceptEdits: return "Accept Edits — file edits only"
        case .plan: return "Plan — read-only"
        case .standard, .auto: return "Default — ask for each tool"
        }
    }

    private var approvalModeHelp: String {
        switch configManager.approvalMode {
        case "yolo": return "Runs with --dangerously-skip-permissions: every file edit and command is executed without asking."
        case "accept-edits": return "File edits run unasked; any other tool that would need approval is denied in headless runs."
        case "plan": return "Read-only. agy explains what it would do and changes nothing."
        default: return "Nobody is present to click Approve when agy runs headless, so tools that need approval are denied. Pick YOLO or Accept Edits for unattended use."
        }
    }

    private func refreshAgyStatus() {
        agyChecked = false
        loadingModels = true
        DispatchQueue.global(qos: .userInitiated).async {
            let path = AgyInfo.locate()
            let version = path == nil ? nil : AgyInfo.version()
            let models = path == nil ? [] : AgyInfo.models()
            DispatchQueue.main.async {
                agyPath = path
                agyVersion = version
                agyChecked = true
                agyModels = models
                loadingModels = false
            }
        }
    }

    private func selectDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.message = "Select the working directory for the Antigravity CLI"

        if panel.runModal() == .OK, let url = panel.url {
            configManager.workingDirectory = url.path
        }
    }


}

// MARK: - Provider Row

/// A single row in the provider list — shows name, truncated template, edit/delete controls.
/// The chat's timeline edge. Bound to the session, as the chat's own
/// right-click menu is, so the two cannot disagree; the session keeps it
/// through the host, under `timelineOnLeft`.
struct TimelineSideToggle: View {
    @ObservedObject var session: VitruvianCodeQuickPromptSession

    var body: some View {
        Toggle("Show the conversation timeline on the left", isOn: $session.timelineOnLeft)
    }
}

struct ProviderRow: View {
    @Binding var provider: CLIProvider
    let isActive: Bool
    let strings: VitruvianCodeChatStrings
    let onDelete: (() -> Void)?

    @State private var isEditing: Bool = false
    @State private var draftTemplate: String = ""
    @FocusState private var isFieldFocused: Bool

    private var connectionChoices: [AgentConnectionKind?] {
        var choices = provider.shared.availableConnections
        if let current = provider.connection, !choices.contains(current) {
            choices.append(current)
        }
        return choices
    }

    private func connectionLabel(_ kind: AgentConnectionKind?) -> String {
        switch kind {
        case nil:
            // Default names what it means for this provider (agy: ACP, Claude: Agent SDK).
            return "\(strings.connectionDefault) (\(connectionLabel(provider.shared.defaultConnection)))"
        case .commandLine: return strings.connectionCommandLine
        case .acp: return strings.connectionACP
        case .claudeSDK: return strings.connectionClaudeSDK
        case .claudeACP: return strings.connectionClaudeACP
        }
    }

    /// The actual command Vitruvian Code runs for built-in providers (not the stored template).
    private var actualCommand: String {
        if let agent = provider.shared.shownRegistryAgent {
            return "ACP registry: \(agent.agentID) \(agent.version)"
        }
        if provider.id == CLIProvider.antigravity.id {
            return "agy -p \"{prompt}\" --output-format stream-json --dangerously-skip-permissions"
        } else if provider.id == CLIProvider.claude.id {
            return "claude -p \"{prompt}\" --output-format stream-json --verbose --permission-mode bypassPermissions"
        } else if provider.id == CLIProvider.ollama.id {
            return "ollama launch claude --model {model} -- -p \"{prompt}\" --output-format stream-json --verbose --permission-mode bypassPermissions"
        } else if provider.id == CLIProvider.opencode.id {
            return "opencode run --format json -- \"{prompt}\""
        }
        return provider.commandTemplate
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                // Active indicator dot
                Circle()
                    .fill(isActive ? Color.green : Color.clear)
                    .frame(width: 6, height: 6)
                    .overlay(Circle().stroke(Color.secondary.opacity(0.4), lineWidth: 1))

                Text(provider.name)
                    .font(.system(size: 12, weight: isActive ? .semibold : .regular))
                    .foregroundStyle(isActive ? .primary : .secondary)
                    .lineLimit(1)
                    .layoutPriority(1)

                if provider.isBuiltIn {
                    Text("built-in")
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                        .padding(.horizontal, 4)
                        .padding(.vertical, 1)
                        .background(RoundedRectangle(cornerRadius: 3).fill(Color.secondary.opacity(0.12)))
                }

                Spacer()

                // Only custom providers can be edited; a registry agent runs its installed copy.
                if !provider.isBuiltIn && provider.registryAgent == nil {
                    Button(isEditing ? "Done" : "Edit") {
                        if isEditing {
                            provider.commandTemplate = draftTemplate
                            isEditing = false
                        } else {
                            draftTemplate = provider.commandTemplate
                            isEditing = true
                            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) {
                                isFieldFocused = true
                            }
                        }
                    }
                    .controlSize(.mini)
                    .buttonStyle(.plain)
                    .foregroundStyle(.blue)
                }

                if let onDelete {
                    Button(action: onDelete) {
                        Image(systemName: "trash")
                            .font(.caption)
                            .foregroundStyle(.red.opacity(0.7))
                    }
                    .buttonStyle(.plain)
                }
            }

            if isEditing {
                TextField("Command template", text: $draftTemplate)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 11, design: .monospaced))
                    .padding(.leading, 14)
                    .focused($isFieldFocused)
            } else {
                Text(actualCommand)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .padding(.leading, 14)
                    .help(actualCommand) // Full command on hover
            }

            // On its own line: in the header row the picker squeezed the name to one letter per line.
            if provider.shared.showsConnectionPicker {
                HStack(spacing: 6) {
                    Text(strings.connectionPreviewLabel)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Picker(strings.connectionPreviewLabel, selection: $provider.connection) {
                        ForEach(Array(connectionChoices.enumerated()), id: \.offset) { _, choice in
                            Text(connectionLabel(choice))
                                .tag(choice as AgentConnectionKind?)
                        }
                    }
                    .labelsHidden()
                    .controlSize(.small)
                    .fixedSize()
                    Spacer(minLength: 0)
                }
                .padding(.leading, 14)
            }
        }
        .padding(.vertical, 3)
    }
}

// MARK: - Hotkey Recorder

/// A keyboard shortcut recorder control. Click to start recording, then press the desired key combo.
struct HotkeyRecorderView: View {
    @Binding var key: String
    @Binding var modifiers: Int
    @State private var isRecording = false
    
    private var displayString: String {
        var parts: [String] = []
        let mods = NSEvent.ModifierFlags(rawValue: UInt(modifiers))
        if mods.contains(.control) { parts.append("⌃") }
        if mods.contains(.option) { parts.append("⌥") }
        if mods.contains(.shift) { parts.append("⇧") }
        if mods.contains(.command) { parts.append("⌘") }
        parts.append(key.uppercased())
        return parts.joined()
    }
    
    var body: some View {
        HStack(spacing: 8) {
            if isRecording {
                Text("Press shortcut…")
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .strokeBorder(.orange, lineWidth: 1.5)
                    )
                    .background(KeyEventCatcher(onKeyDown: { event in
                        let eventMods = event.modifierFlags.intersection([.command, .shift, .option, .control])
                        guard let chars = event.charactersIgnoringModifiers?.lowercased(),
                              !chars.isEmpty,
                              eventMods.rawValue != 0 else { return }
                        
                        key = chars
                        modifiers = Int(eventMods.rawValue)
                        isRecording = false
                    }))
                
                Button("Cancel") {
                    isRecording = false
                }
                .controlSize(.small)
            } else {
                Text(displayString)
                    .font(.system(.body, design: .rounded))
                    .fontWeight(.medium)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(
                        RoundedRectangle(cornerRadius: 6)
                            .fill(.tertiary)
                    )
                
                Button("Record") {
                    isRecording = true
                }
                .controlSize(.small)
                
                Button("Reset") {
                    key = "g"
                    modifiers = Int(NSEvent.ModifierFlags([.command, .shift]).rawValue)
                }
                .controlSize(.small)
                .foregroundStyle(.secondary)
            }
        }
    }
}

/// NSView wrapper to capture key events for the hotkey recorder.
struct KeyEventCatcher: NSViewRepresentable {
    let onKeyDown: (NSEvent) -> Void
    
    func makeNSView(context: Context) -> KeyCatcherView {
        let view = KeyCatcherView()
        view.onKeyDown = onKeyDown
        DispatchQueue.main.async {
            view.window?.makeFirstResponder(view)
        }
        return view
    }
    
    func updateNSView(_ nsView: KeyCatcherView, context: Context) {
        nsView.onKeyDown = onKeyDown
    }
}

class KeyCatcherView: NSView {
    var onKeyDown: ((NSEvent) -> Void)?
    
    override var acceptsFirstResponder: Bool { true }
    
    override func keyDown(with event: NSEvent) {
        onKeyDown?(event)
    }
    
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        window?.makeFirstResponder(self)
    }
}

// MARK: - About Tab

struct AboutTabView: View {
    @ObservedObject var updateChecker: UpdateChecker
    @Binding var autoCheckUpdates: Bool
    @State private var isCheckingForUpdate = false
    @State private var checkComplete = false
    
    var body: some View {
        VStack(spacing: 0) {
            Spacer()
            
            // App Icon
            VStack(spacing: 16) {
                Image(systemName: "paperplane.fill")
                    .font(.system(size: 56))
                    .foregroundStyle(.linearGradient(
                        colors: [.blue, .purple],
                        startPoint: .topLeading,
                        endPoint: .bottomTrailing
                    ))
                    .frame(width: 96, height: 96)
                    .background(
                        RoundedRectangle(cornerRadius: 22, style: .continuous)
                            .fill(.ultraThinMaterial)
                            .shadow(color: .black.opacity(0.1), radius: 8, y: 4)
                    )
                
                VStack(spacing: 4) {
                    Text("Vitruvian Code")
                        .font(.title2.weight(.semibold))
                    Text("Version \(appVersion)")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                
                Text("A native macOS menu bar companion for AI CLI tools with a Spotlight-style quick prompt interface.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 360)
                    .padding(.top, 4)
            }
            
            Spacer().frame(height: 24)
            
            // Links
            HStack(spacing: 20) {
                Link(destination: URL(string: "https://github.com/\(appRepoOwner)/\(appRepoName)")!) {
                    Label("GitHub", systemImage: "link")
                        .font(.callout)
                }
                
                Link(destination: URL(string: "https://github.com/\(appRepoOwner)/\(appRepoName)/releases")!) {
                    Label("Releases", systemImage: "arrow.down.circle")
                        .font(.callout)
                }
                
                Link(destination: URL(string: "https://github.com/\(appRepoOwner)/\(appRepoName)/issues")!) {
                    Label("Issues", systemImage: "exclamationmark.bubble")
                        .font(.callout)
                }
            }
            
            Spacer().frame(height: 28)
            
            // Update Section
            VStack(spacing: 12) {
                Divider().padding(.horizontal, 40)
                
                if updateChecker.updateAvailable {
                    // Update available state
                    VStack(spacing: 10) {
                        HStack(spacing: 6) {
                            Image(systemName: "arrow.down.circle.fill")
                                .foregroundStyle(.blue)
                            Text("v\(updateChecker.latestVersion) is available!")
                                .font(.callout.weight(.medium))
                        }
                        
                        if updateChecker.isDownloading {
                            VStack(spacing: 6) {
                                ProgressView(value: updateChecker.downloadProgress)
                                    .progressViewStyle(.linear)
                                    .frame(width: 220)
                                Text("Downloading… \(Int(updateChecker.downloadProgress * 100))%")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        } else if updateChecker.isInstalling {
                            HStack(spacing: 8) {
                                ProgressView()
                                    .controlSize(.small)
                                Text("Installing update…")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        } else {
                            Button(action: {
                                Task { await updateChecker.downloadAndInstall() }
                            }) {
                                Label("Update & Restart", systemImage: "arrow.triangle.2.circlepath")
                            }
                            .buttonStyle(.borderedProminent)
                            .controlSize(.regular)
                        }
                    }
                } else if isCheckingForUpdate {
                    HStack(spacing: 8) {
                        ProgressView()
                            .controlSize(.small)
                        Text("Checking for updates…")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                } else if checkComplete && !updateChecker.updateAvailable {
                    HStack(spacing: 6) {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(.green)
                        Text("You're up to date!")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                } else {
                    Button(action: {
                        isCheckingForUpdate = true
                        checkComplete = false
                        Task {
                            await updateChecker.checkForUpdates()
                            isCheckingForUpdate = false
                            checkComplete = true
                            // Reset "up to date" message after a few seconds
                            if !updateChecker.updateAvailable {
                                DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
                                    checkComplete = false
                                }
                            }
                        }
                    }) {
                        Label("Check for Updates", systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.regular)
                }
                
                if let errorMsg = updateChecker.errorMessage {
                    HStack(spacing: 4) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                            .font(.caption)
                        Text(errorMsg)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .padding(.top, 4)
                }
                
                Toggle("Automatically check for updates on launch", isOn: $autoCheckUpdates)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .padding(.top, 4)
            }
            
            Spacer()
            
            // Copyright
            Text("© 2026 Vitruvian Software. Open source under MIT License.")
                .font(.caption2)
                .foregroundStyle(.quaternary)
                .padding(.bottom, 12)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
