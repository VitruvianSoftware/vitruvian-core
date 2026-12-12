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

import ColabGPU
import Foundation
import VitruvianToolKit
import VitruvianToolProtocol

extension ScribeTool {
    // MARK: - Island Panel ("scribe")

    public func islandPage() -> UITree {
        let model = selectedCatalogModel
        let resolved = resolvedSelectedModel()
        let micPerm = audio.microphonePermission()
        let supportsChoice = host.supports(.choice)
        let supportsSections = host.supports(.sections)
        let supportsComposer = host.supports(.composer)

        let readySubtitle: String = {
            guard let m = model else { return "Ready" }
            let src = resolved?.source == .huggingFaceCache ? "HF cache" : "Local"
            if let backend = activeBackendName {
                return "\(m.name) · \(backend) · \(src)"
            }
            return "\(m.name) · \(src)"
        }()
        let featuredOptions = catalog.featuredModels.map { m -> UIChoiceOption in
            let badge = resolver.resolve(m) != nil ? "Ready" : m.sizeLabel
            return UIChoiceOption(value: m.id, title: .plain("\(m.name) (\(badge))"))
        }
        let recentRows = recentHistory.prefix(5).map { entry -> UIListRow in
            let preview = entry.text.count > 72 ? String(entry.text.prefix(71)) + "…" : entry.text
            let seconds = String(format: "%.1fs", Double(entry.durationMs) / 1000.0)
            return UIListRow(
                id: "history_\(entry.id)",
                title: .plain(preview),
                subtitle: .plain("\(entry.modelID) · \(seconds)"),
                icon: "text.quote",
                trailing: "Paste"
            )
        }

        return UITree {
            heading("Vitruvian Scribe", section: supportsSections ? true : nil)

            switch state {
            case .recording(_, let preview, let deviceName):
                row(nil, "Listening…", subtitle: .plain(deviceName), icon: "waveform")
                if !preview.isEmpty {
                    text(.plain(preview), style: .body, lines: 4)
                } else {
                    text("Speak now — press Stop when finished.", style: .caption)
                }
                button("toggle_dictation", "Stop & Transcribe", style: .prominent)
                button("cancel_dictation", "Cancel", style: .destructive)

            case .transcribing(let preview):
                progress(nil, label: "Transcribing locally…")
                if !preview.isEmpty {
                    text(.plain(preview), style: .caption, lines: 3)
                }
                button("cancel_dictation", "Cancel", style: .plain)

            case .provisioningRuntime(let frac):
                progress(frac, label: "Preparing speech runtime…")
                button("cancel_dictation", "Cancel", style: .plain)

            case .downloadingModel(_, _, let frac, let detail):
                progress(frac, label: .plain(detail))
                button("cancel_dictation", "Cancel Download", style: .destructive)

            case .offloadingToColab(let fileName, let stage, let frac):
                row(nil, .plain("Colab GPU: \(fileName)"), subtitle: .plain(stage), icon: "cloud.bolt")
                progress(frac, label: .plain(stage))
                button("cancel_dictation", "Cancel Colab Job", style: .destructive)

            case .error(let message):
                row(nil, "Attention needed", subtitle: .plain(message), icon: "exclamationmark.triangle")
                if micPerm == .denied || micPerm == .restricted {
                    button("open_mic_privacy", "Open Microphone Privacy Settings", style: .prominent)
                } else if let m = model, resolved == nil {
                    button("download_selected", .plain("Download \(m.name) (\(m.sizeLabel))"), style: .prominent)
                } else {
                    button("toggle_dictation", "Start Dictation", style: .prominent)
                }
                button("dismiss_error", "Dismiss", style: .plain)

            case .idle:
                if micPerm == .denied || micPerm == .restricted {
                    row(nil, "Microphone access needed",
                        subtitle: "Allow Vitruvian Atrium in System Settings -> Privacy -> Microphone.",
                        icon: "mic.slash")
                    button("open_mic_privacy", "Open Microphone Privacy Settings", style: .prominent)
                } else if let m = model, resolved == nil {
                    row(nil, "Download a speech model",
                        subtitle: .plain("\(m.name) (\(m.sizeLabel)) is ready to download."),
                        icon: "arrow.down.circle")
                    button("download_selected", .plain("Download \(m.name) (\(m.sizeLabel))"), style: .prominent)
                    if let flash = catalog.model(id: "canary-180m-flash"), flash.id != m.id {
                        button("download_fast", .plain("Download Canary Flash (\(flash.sizeLabel))"), style: .plain)
                    }
                } else {
                    row(nil, "Ready to dictate", subtitle: .plain(readySubtitle), icon: "mic.fill")
                    button("toggle_dictation", "Start Dictation", style: .prominent)
                }
            }

            if accessibilityNeedsPermission {
                divider()
                row(nil, "Accessibility needed for auto-paste",
                    subtitle: "Transcripts copy to clipboard until Accessibility is granted.",
                    icon: "hand.raised")
                button("open_ax_privacy", "Open Accessibility Settings", style: .plain)
            }

            if !featuredOptions.isEmpty {
                divider()
                if supportsChoice {
                    choice("select_model", title: "Model", value: prefs.selectedModel, options: featuredOptions)
                } else if let m = model {
                    row(nil, "Model", subtitle: .plain(m.name), icon: "cpu")
                }
            }

            if let meetings {
                meetings.islandBlocks(sections: supportsSections)
            }

            if case .idle = state {
                divider()
                heading("Colab Batch & Diarization", section: supportsSections ? true : nil)
                field(
                    "colab_file_path",
                    title: "Audio / Video File",
                    value: colabFilePath,
                    placeholder: "/path/to/meeting.m4a",
                    help: supportsSections ? "Offload long recordings to Google Colab GPU." : nil,
                    submitTitle: supportsComposer ? "Offload" : nil,
                    submitIcon: supportsComposer ? "cloud.bolt" : nil
                )
                button("transcribe_colab_file", "Transcribe File on Colab GPU", style: .plain)
            }

            if !recentRows.isEmpty {
                divider()
                heading("Recent Transcripts", section: supportsSections ? true : nil)
                list("recent_transcripts", Array(recentRows))
            }

            divider()
            button("open_settings", "Settings & Models", style: .plain)
        }
    }

    public func islandEvent(_ event: PanelEvent) -> PanelAnswer {
        if let meetings, let result = meetings.islandEvent(event) {
            switch result {
            case .render:
                publishStatusAndCommands()
                return .page(islandPage())
            case .open(let panel):
                return .open(panel)
            case .keep:
                return .keep
            }
        }
        switch event.block {
        case "toggle_dictation":
            do {
                try toggleDictation()
            } catch {
                host.log("toggle_dictation refused: \(error)")
            }
            return .page(islandPage())

        case "cancel_dictation":
            cancelDictation()
            return .page(islandPage())

        case "dismiss_error":
            state = .idle
            publishStatusAndCommands()
            return .page(islandPage())

        case "download_selected":
            if let model = selectedCatalogModel {
                downloadModel(id: model.id)
            }
            return .page(islandPage())

        case "download_fast":
            downloadModel(id: "canary-180m-flash")
            return .page(islandPage())

        case "select_model":
            if let picked = event.text, !picked.isEmpty {
                prefs.selectedModel = picked
                host.setValue(.string(picked), for: "selectedModel")
                publishStatusAndCommands()
            }
            return .page(islandPage())

        case "recent_transcripts":
            if let rowID = event.row, rowID.hasPrefix("history_"),
               let num = Int64(rowID.dropFirst("history_".count)),
               let entry = recentHistory.first(where: { $0.id == num }) {
                deliverTranscript(entry.text, modeOverride: nil)
                return .page(islandPage())
            }
            return .keep

        case "open_mic_privacy":
            _ = host.open(Self.micPrivacyURL)
            return .keep

        case "open_ax_privacy":
            _ = host.open(Self.accessibilityPrivacyURL)
            return .keep

        case "open_settings":
            if host.supports(.openSettings) {
                return .open(Self.settingsPanel)
            }
            host.showMessage("Open Vitruvian Atrium Settings -> Vitruvian Scribe", icon: "gearshape")
            return .keep

        case "colab_file_path":
            if let path = event.text {
                colabFilePath = path
            }
            if event.kind == .submit {
                do {
                    try transcribeFileOnColab()
                } catch {
                    host.showMessage(error.localizedDescription, icon: "exclamationmark.triangle")
                }
                return .page(islandPage())
            }
            return .keep

        case "transcribe_colab_file":
            do {
                try transcribeFileOnColab()
            } catch {
                host.showMessage(error.localizedDescription, icon: "exclamationmark.triangle")
            }
            return .page(islandPage())

        default:
            return .keep
        }
    }

    // MARK: - Settings Panel ("settings")

    public func settingsPage() -> UITree {
        let supportsChoice = host.supports(.choice)
        let supportsSections = host.supports(.sections)
        let micPerm = audio.microphonePermission()
        let devices = audio.availableInputDevices()

        let modelOptions = catalog.featuredModels.map { m -> UIChoiceOption in
            let status = resolver.resolve(m) != nil ? "Installed" : m.sizeLabel
            return UIChoiceOption(value: m.id, title: .plain("\(m.name) — \(status)"))
        }
        let catalogRows = catalog.featuredModels.map { m -> UIListRow in
            let resolved = resolver.resolve(m)
            let statusText: String
            if let r = resolved {
                statusText = r.source == .huggingFaceCache ? "HF Cache" : "Installed"
            } else {
                statusText = "Download (\(m.sizeLabel))"
            }
            let streamTag = m.capabilities.streaming ? "Streaming" : "Batch"
            return UIListRow(
                id: "model_\(m.id)",
                title: .plain(m.name),
                subtitle: .plain("\(m.description) · \(streamTag)"),
                icon: resolved != nil ? "checkmark.circle.fill" : "arrow.down.circle",
                trailing: .plain(statusText)
            )
        }
        let removableSelectedModel: CatalogModel? = {
            guard let selected = selectedCatalogModel,
                  let resolved = resolver.resolve(selected),
                  resolved.source == .toolData else {
                return nil
            }
            return selected
        }()
        var deviceOptions = [UIChoiceOption(value: "", title: "System Default")]
        for dev in devices {
            let label = dev.isDefault ? "\(dev.name) (Default)" : dev.name
            deviceOptions.append(UIChoiceOption(value: dev.uid, title: .plain(label)))
        }
        if !prefs.inputDevice.isEmpty && !deviceOptions.contains(where: { $0.value == prefs.inputDevice }) {
            deviceOptions.append(UIChoiceOption(value: prefs.inputDevice,
                                                title: .plain("Saved device (\(prefs.inputDevice))")))
        }
        let historyRows = recentHistory.prefix(10).map { entry -> UIListRow in
            let preview = entry.text.count > 80 ? String(entry.text.prefix(79)) + "…" : entry.text
            return UIListRow(
                id: "copy_\(entry.id)",
                title: .plain(preview),
                subtitle: .plain(entry.modelID),
                icon: "doc.on.doc",
                trailing: "Copy"
            )
        }

        return UITree {
            heading("Speech Models", section: supportsSections ? true : nil)

            if case .downloadingModel(_, _, let frac, let detail) = state {
                progress(frac, label: .plain(detail))
                button("cancel_dictation", "Cancel Download", style: .destructive)
            }

            if supportsChoice {
                choice(
                    "settings_model",
                    title: "Active model",
                    value: prefs.selectedModel,
                    options: modelOptions,
                    help: supportsSections
                        ? "Models already in ~/.cache/huggingface/hub are reused automatically."
                        : nil
                )
            }

            list("model_catalog", catalogRows)

            if let removable = removableSelectedModel {
                button("delete_selected_model", .plain("Remove \(removable.name) from ToolData"), style: .destructive)
            }

            divider()
            heading("Audio & Transcription", section: supportsSections ? true : nil)

            if supportsChoice {
                choice("settings_input_device", title: "Microphone", value: prefs.inputDevice, options: deviceOptions)

                choice(
                    "settings_output_mode",
                    title: "Output mode",
                    value: prefs.outputMode,
                    options: [
                        UIChoiceOption(value: "paste", title: "Auto-paste at cursor"),
                        UIChoiceOption(value: "copy", title: "Copy to clipboard"),
                        UIChoiceOption(value: "pasteAndCopy", title: "Auto-paste and keep in clipboard"),
                    ]
                )
            }

            toggle(
                "settings_use_vad",
                "Trim silence with Silero VAD",
                isOn: prefs.useVad,
                help: supportsSections ? "Removes leading and trailing silence using bundled Silero VAD v6.2." : nil
            )
            toggle(
                "settings_streaming",
                "Show live streaming preview",
                isOn: prefs.streamingPreview,
                help: supportsSections ? "Updates the island panel as you speak on streaming-capable models." : nil
            )
            toggle(
                "settings_fillers",
                "Remove filler words (um, uh)",
                isOn: prefs.removeFillerWords,
                help: supportsSections ? "Cleans common speech fillers and orphaned punctuation." : nil
            )
            toggle(
                "settings_save_history",
                "Save recent transcripts locally",
                isOn: prefs.saveHistory,
                help: supportsSections ? "Stored only on this Mac in ToolData SQLite history." : nil
            )
            toggle(
                "settings_island_status",
                "Show status on closed island",
                isOn: prefs.showIslandStatus
            )

            if let meetings {
                meetings.settingsBlocks(choices: supportsChoice, sections: supportsSections)
            }

            divider()
            heading("Google Colab GPU Offload", section: supportsSections ? true : nil)

            if case .offloadingToColab(let fileName, let stage, let frac) = state {
                progress(frac, label: .plain("\(fileName): \(stage)"))
                button("cancel_dictation", "Cancel Colab Job", style: .destructive)
            }

            switch colabAvailability {
            case .available(let path, let version, let balance, let isAuth):
                let balanceLabel = balance.map { String(format: "%.1f compute units · ", $0) } ?? ""
                let sub = isAuth
                    ? "\(balanceLabel)\(path)"
                    : "Not authenticated · run 'colab auth login'"
                row(
                    nil,
                    .plain("Colab CLI \(version)"),
                    subtitle: .plain(sub),
                    icon: isAuth ? "checkmark.circle.fill" : "exclamationmark.triangle"
                )
            case .notInstalled(let installHint):
                row(
                    nil,
                    "Colab CLI not installed",
                    subtitle: .plain("Install with: \(installHint)"),
                    icon: "arrow.down.circle"
                )
            case .error(let detail):
                row(
                    nil,
                    "Colab CLI unavailable",
                    subtitle: .plain(detail),
                    icon: "exclamationmark.triangle"
                )
            case nil:
                row(
                    nil,
                    "Colab CLI",
                    subtitle: .plain("Install with: \(ColabCLIAvailability.installHint)"),
                    icon: "cloud.bolt"
                )
            }
            button("refresh_colab_status", "Check Colab CLI Status", style: .plain)

            if supportsChoice {
                choice(
                    "settings_colab_gpu",
                    title: "Colab GPU tier",
                    value: prefs.colabGpuTier,
                    options: [
                        UIChoiceOption(value: "T4", title: "NVIDIA T4"),
                        UIChoiceOption(value: "L4", title: "NVIDIA L4"),
                        UIChoiceOption(value: "A100", title: "NVIDIA A100"),
                        UIChoiceOption(value: "H100", title: "NVIDIA H100"),
                    ]
                )
                choice(
                    "settings_colab_model",
                    title: "Colab Whisper model",
                    value: prefs.colabModel,
                    options: [
                        UIChoiceOption(value: "large-v3-turbo", title: "Whisper Large v3 Turbo"),
                        UIChoiceOption(value: "large-v3", title: "Whisper Large v3"),
                        UIChoiceOption(value: "medium", title: "Whisper Medium"),
                    ]
                )
            }

            toggle(
                "settings_colab_diarize",
                "Speaker diarization on Colab",
                isOn: prefs.colabDiarize,
                help: supportsSections ? "Uses whisperx + pyannote on Colab GPU (requires HF_TOKEN)." : nil
            )

            divider()
            heading("macOS Permissions", section: supportsSections ? true : nil)
            row(
                nil,
                "Microphone",
                subtitle: .plain(micPermissionLabel(micPerm)),
                icon: micPerm == .authorized ? "checkmark.shield" : "exclamationmark.triangle"
            )
            button("open_mic_privacy", "Open Microphone Privacy Settings", style: .plain)
            row(
                nil,
                "Accessibility (Auto-paste)",
                subtitle: .plain(accessibilityNeedsPermission
                                 ? "Grant Accessibility to Vitruvian Atrium to auto-paste at cursor."
                                 : "Managed by Vitruvian Atrium for keystrokes/paste."),
                icon: accessibilityNeedsPermission ? "exclamationmark.triangle" : "hand.raised"
            )
            button("open_ax_privacy", "Open Accessibility Privacy Settings", style: .plain)

            if !historyRows.isEmpty {
                divider()
                heading("Transcript History", section: supportsSections ? true : nil)
                list("settings_history", Array(historyRows))
                button("clear_history", "Clear Transcript History", style: .destructive)
            }
        }
    }

    public func settingsEvent(_ event: PanelEvent) -> PanelAnswer {
        if let meetings, let result = meetings.settingsEvent(event) {
            switch result {
            case .render:
                publishStatusAndCommands()
                return .page(settingsPage())
            case .open(let panel):
                return .open(panel)
            case .keep:
                return .keep
            }
        }
        switch event.block {
        case "settings_model":
            if let picked = event.text, !picked.isEmpty {
                prefs.selectedModel = picked
                host.setValue(.string(picked), for: "selectedModel")
                publishStatusAndCommands()
                renderThrottled(panel: Self.islandPanel)
            }
            return .page(settingsPage())

        case "model_catalog":
            if let rowID = event.row, rowID.hasPrefix("model_") {
                let modelID = String(rowID.dropFirst("model_".count))
                if let model = catalog.model(id: modelID) {
                    if resolver.resolve(model) != nil {
                        prefs.selectedModel = model.id
                        host.setValue(.string(model.id), for: "selectedModel")
                        host.showMessage("Selected \(model.name)", icon: "checkmark.circle")
                        publishStatusAndCommands()
                        renderThrottled(panel: Self.islandPanel)
                    } else {
                        downloadModel(id: model.id)
                    }
                }
                return .page(settingsPage())
            }
            return .keep

        case "delete_selected_model":
            if let selected = selectedCatalogModel {
                deleteModel(id: selected.id)
            }
            return .page(settingsPage())

        case "cancel_dictation":
            cancelDictation()
            return .page(settingsPage())

        case "settings_input_device":
            if let uid = event.text {
                prefs.inputDevice = uid
                host.setValue(.string(uid), for: "inputDevice")
            }
            return .page(settingsPage())

        case "settings_output_mode":
            if let mode = event.text, !mode.isEmpty {
                prefs.outputMode = mode
                host.setValue(.string(mode), for: "outputMode")
            }
            return .page(settingsPage())

        case "settings_use_vad":
            if let on = event.isOn {
                prefs.useVad = on
                host.setValue(.bool(on), for: "useVad")
            }
            return .page(settingsPage())

        case "settings_streaming":
            if let on = event.isOn {
                prefs.streamingPreview = on
                host.setValue(.bool(on), for: "streamingPreview")
            }
            return .page(settingsPage())

        case "settings_fillers":
            if let on = event.isOn {
                prefs.removeFillerWords = on
                host.setValue(.bool(on), for: "removeFillerWords")
            }
            return .page(settingsPage())

        case "settings_save_history":
            if let on = event.isOn {
                prefs.saveHistory = on
                host.setValue(.bool(on), for: "saveHistory")
            }
            return .page(settingsPage())

        case "settings_island_status":
            if let on = event.isOn {
                prefs.showIslandStatus = on
                host.setValue(.bool(on), for: "showIslandStatus")
                publishStatusAndCommands()
            }
            return .page(settingsPage())

        case "refresh_colab_status":
            refreshColabAvailability(renderSettings: true)
            return .keep

        case "settings_colab_gpu":
            if let picked = event.text, !picked.isEmpty {
                prefs.colabGpuTier = picked
                host.setValue(.string(picked), for: "colabGpuTier")
            }
            return .page(settingsPage())

        case "settings_colab_model":
            if let picked = event.text, !picked.isEmpty {
                prefs.colabModel = picked
                host.setValue(.string(picked), for: "colabModel")
            }
            return .page(settingsPage())

        case "settings_colab_diarize":
            if let on = event.isOn {
                prefs.colabDiarize = on
                host.setValue(.bool(on), for: "colabDiarize")
            }
            return .page(settingsPage())

        case "open_mic_privacy":
            _ = host.open(Self.micPrivacyURL)
            return .keep

        case "open_ax_privacy":
            _ = host.open(Self.accessibilityPrivacyURL)
            return .keep

        case "settings_history":
            if let rowID = event.row, rowID.hasPrefix("copy_"),
               let num = Int64(rowID.dropFirst("copy_".count)),
               let entry = recentHistory.first(where: { $0.id == num }) {
                deliverTranscript(entry.text, modeOverride: "copy")
            }
            return .keep

        case "clear_history":
            try? history.clear()
            recentHistory.removeAll()
            lastTranscript = nil
            host.showMessage("Transcript history cleared", icon: "trash")
            publishStatusAndCommands()
            renderThrottled(panel: Self.islandPanel)
            return .page(settingsPage())

        default:
            return .keep
        }
    }

    private func micPermissionLabel(_ status: MicrophonePermissionStatus) -> String {
        switch status {
        case .authorized: return "Granted (via Vitruvian Atrium)"
        case .notDetermined: return "Will prompt on first dictation"
        case .denied: return "Denied — enable Microphone for Vitruvian Atrium"
        case .restricted: return "Restricted by macOS policy"
        }
    }
}
