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

import AgentTelemetry
import Foundation
import VitruvianToolKit
import VitruvianToolProtocol

/// What a meetings handler asks the panel to do next.
public enum MeetingEventResult: Equatable, Sendable {
    /// Draw the panel again.
    case render
    /// Open one of the tool's window panels.
    case open(String)
    /// Leave the panel as it is.
    case keep
}

extension MeetingController {
    static let turnsPerPage = 120
    static let maxTextBlock = 3_500

    // MARK: - Island

    public func islandBlocks(sections: Bool) -> [UIBlock] {
        var blocks: [UIBlock] = [divider(), heading("Meetings", section: sections ? true : nil)]
        if let app = offer, live == nil {
            blocks.append(row(nil, .plain("\(callName(app)) call detected"),
                              subtitle: "Record it with Scribe? Nothing joins the call.", icon: "phone.fill"))
            blocks.append(button("meeting_offer_record", "Record This Call", style: .prominent))
            blocks.append(button("meeting_offer_dismiss", "Not Now", style: .plain))
        }
        if let state = live {
            var detail = state.microphoneName + (state.recordingSystemAudio ? " + call audio" : "")
            detail += " · \(state.segments.count) lines"
            let backlog = state.session.backlog
            if backlog > 1 { detail += " · \(backlog) to transcribe" }
            blocks.append(row(nil, state.stopping ? "Finishing meeting…" : "Recording meeting",
                              subtitle: .plain(detail), icon: "record.circle"))
            if let meeting = try? env.store.meeting(id: state.meetingID) {
                for turn in MeetingFormat.turns(state.segments, meeting: meeting).suffix(3) {
                    blocks.append(text(.plain("\(turn.speakerName): \(Self.clip(turn.text, 180))"), style: .caption, lines: 3))
                }
            }
            if let warning = state.warning {
                blocks.append(row(nil, "Check call audio", subtitle: .plain(warning), icon: "exclamationmark.triangle"))
                blocks.append(button("meeting_open_audio_privacy", "Open Privacy Settings", style: .plain))
            }
            if !state.stopping {
                blocks.append(button("meeting_stop", "Stop Meeting", style: .destructive))
            }
            blocks.append(button("meeting_open_live", "Live Transcript…", style: .plain))
        } else if isSupported {
            if offer == nil {
                blocks.append(button("meeting_start", "Record Meeting", style: .plain))
            }
        } else {
            blocks.append(text("Recording meetings needs macOS 14.4 or later.", style: .caption))
        }
        for (id, stage) in processing.sorted(by: { $0.key < $1.key }) {
            let title = recent.first(where: { $0.id == id })?.title ?? "Meeting"
            blocks.append(progress(nil, label: .plain("\(Self.clip(title, 40)): \(stage)")))
        }
        if let fraction = speakerModelProgress {
            blocks.append(progress(fraction, label: "Downloading the speaker model…"))
        }
        let finished = recent.filter { $0.id != live?.meetingID }.prefix(3)
        if !finished.isEmpty {
            blocks.append(list("meeting_recent", finished.map { meeting in
                UIListRow(id: "m_\(meeting.id)", title: .plain(meeting.title),
                          subtitle: .plain(Self.subtitle(meeting)), icon: Self.icon(meeting))
            }))
        }
        blocks.append(button("meeting_open_all", "All Meetings…", style: .plain))
        return blocks
    }

    public func islandEvent(_ event: PanelEvent) -> MeetingEventResult? {
        guard let block = event.block, block.hasPrefix("meeting_") else { return nil }
        switch block {
        case "meeting_start":
            do {
                try startMeeting(appBundleID: nil)
            } catch {
                host.showMessage(refusalMessage(error), icon: "exclamationmark.triangle")
            }
            return .render
        case "meeting_stop":
            stopMeeting()
            return .render
        case "meeting_offer_record":
            do {
                try acceptOffer()
            } catch {
                host.showMessage(refusalMessage(error), icon: "exclamationmark.triangle")
            }
            return .render
        case "meeting_offer_dismiss":
            dismissOffer()
            return .render
        case "meeting_open_live":
            showInWindow(live?.meetingID)
            return .open(Self.windowPanel)
        case "meeting_open_all":
            showInWindow(nil)
            return .open(Self.windowPanel)
        case "meeting_recent":
            guard let row = event.row, row.hasPrefix("m_") else { return .keep }
            showInWindow(String(row.dropFirst(2)))
            return .open(Self.windowPanel)
        case "meeting_open_audio_privacy":
            _ = host.open(SystemAudioPermission.settingsURL)
            return .keep
        default:
            return .keep
        }
    }

    func showInWindow(_ meetingID: String?) {
        windowMeetingID = meetingID
        windowPageIndex = nil
        renamingSpeaker = nil
        confirmingDelete = false
        windowDirty = true
    }

    // MARK: - Settings

    public func settingsBlocks(choices: Bool, sections: Bool) -> [UIBlock] {
        // An app without ui.composer ignores submitTitle and clearOnSubmit; Return still submits.
        let save: UIText? = host.supports(.composer) ? "Save" : nil
        let clears: Bool? = host.supports(.composer) ? true : nil
        var blocks: [UIBlock] = [divider(), heading("Meetings", section: sections ? true : nil)]
        if !isSupported {
            blocks.append(text("Recording meetings needs macOS 14.4 or later.", style: .caption))
        }
        if choices {
            let dictation = catalog.model(id: scribePrefs.selectedModel)?.name ?? "dictation model"
            var models = [UIChoiceOption(value: "", title: .plain("Same as dictation (\(dictation))"))]
            models += catalog.featuredModels.map { model in
                let status = resolver.resolve(model) != nil ? "Ready" : model.sizeLabel
                return UIChoiceOption(value: model.id, title: .plain("\(model.name) (\(status))"))
            }
            blocks.append(choice("mset_model", title: "Meeting speech model", value: settings.speechModel,
                                 options: models,
                                 help: sections ? "Download a model first from Speech Models above." : nil))
            blocks.append(choice("mset_speakers", title: "Tell speakers apart", value: settings.diarizationModel,
                                 options: [
                                     UIChoiceOption(value: "Nemotron-3-Diarization", title: "Up to 8 voices (Nemotron, 109 MB)"),
                                     UIChoiceOption(value: "diar_streaming_sortformer_4spk-v2.1",
                                                    title: "Up to 4 voices (Sortformer, 139 MB)"),
                                     UIChoiceOption(value: "", title: "Off: everyone on the call is \"Them\""),
                                 ],
                                 help: sections ? "Runs on this Mac, during the call and again once it ends." : nil))
        }
        if let model = speakerModel {
            if resolver.resolve(model) != nil {
                blocks.append(row(nil, .plain(model.name), subtitle: "Speaker model installed", icon: "checkmark.circle.fill"))
            } else if let fraction = speakerModelProgress {
                blocks.append(progress(fraction, label: .plain("Downloading \(model.name)…")))
            } else {
                blocks.append(row(nil, .plain(model.name), subtitle: .plain(speakerModelError ?? "Not downloaded yet"),
                                  icon: "arrow.down.circle"))
                blocks.append(button("mset_speakers_download", .plain("Download Speaker Model (\(model.sizeLabel))"),
                                     style: .plain))
            }
        }
        if !settings.diarizationModel.isEmpty {
            blocks.append(toggle("mset_live_speakers", "Name speakers during the call", isOn: settings.liveSpeakers,
                                 help: sections ? "Labels voices as the call goes; they are redone once it ends." : nil))
        }
        blocks.append(toggle("mset_diarize_mic", "Several people share my microphone", isOn: settings.diarizeMicrophone,
                             help: sections ? "Also separates voices on the microphone, for a room on one Mac." : nil))
        blocks.append(toggle("mset_echo", "Hide my speakers' echo", isOn: settings.suppressEcho,
                             help: sections ? "Drops microphone lines that only repeat the call." : nil))
        if choices {
            blocks.append(choice("mset_detection", title: "When a call starts", value: settings.detection.rawValue,
                                 options: MeetingDetectionMode.allCases.map {
                                     UIChoiceOption(value: $0.rawValue, title: .plain($0.title))
                                 }))
        }
        blocks.append(toggle("mset_autostop", "Stop recording when the call ends", isOn: settings.stopWhenCallEnds,
                             help: sections ? "For meetings started for a detected call." : nil))
        let calendarAccess = env.calendar.access
        blocks.append(toggle("mset_calendar", "Name meetings from my calendar", isOn: settings.useCalendar,
                             help: sections ? .plain(Self.calendarHelp(calendarAccess)) : nil))
        if settings.useCalendar, calendarAccess == .notAsked {
            blocks.append(button("mset_calendar_allow", "Allow Calendar Access", style: .plain))
        } else if settings.useCalendar, calendarAccess == .denied {
            blocks.append(button("mset_calendar_settings", "Open Calendar Privacy Settings", style: .plain))
        }
        blocks.append(toggle("mset_webcalls", "Spot calls in browser tabs", isOn: settings.detectWebCalls,
                             help: sections ? .plain(webCallHelp()) : nil))
        if choices {
            blocks.append(choice("mset_retention", title: "Keep meetings", value: settings.retention.rawValue,
                                 options: MeetingRetention.allCases.map {
                                     UIChoiceOption(value: $0.rawValue, title: .plain($0.title))
                                 },
                                 help: sections ? "Older meetings go to the Trash. Exported Markdown stays." : nil))
        }
        blocks.append(toggle("mset_keep_audio", "Keep meeting audio", isOn: settings.keepAudio))
        blocks.append(toggle("mset_compress", "Compress audio after the meeting", isOn: settings.compressAudio,
                             enabled: settings.keepAudio))
        blocks.append(toggle("mset_export", "Save Markdown after each meeting", isOn: settings.autoExport))
        blocks.append(field("mset_export_folder", title: "Markdown folder", value: settings.exportFolder,
                            placeholder: .plain(settings.exportFolderURL(home: env.home).path),
                            submitTitle: save))

        // Notes
        if choices {
            blocks.append(choice("mset_provider", title: "Meeting notes", value: settings.summaryProvider.rawValue,
                                 options: SummaryProviderKind.allCases.map {
                                     UIChoiceOption(value: $0.rawValue, title: .plain($0.title))
                                 }))
        }
        let kind = settings.summaryProvider
        blocks.append(row(nil, "Notes", subtitle: .plain(providerDescription(kind)), icon: "text.badge.checkmark"))
        if kind.hasModelChoice {
            let placeholder: String
            if !kind.defaultModel.isEmpty {
                placeholder = kind.defaultModel
            } else if kind == .omlx {
                placeholder = "Auto-detect first chat model"
            } else {
                placeholder = "The CLI's default model"
            }
            blocks.append(field("mset_provider_model", title: "Model", value: settings.summaryModels[kind.rawValue] ?? "",
                                placeholder: .plain(placeholder), submitTitle: save))
        }
        if kind.secretKey != nil {
            let saved = env.secrets.hasSavedKey(for: kind)
            let placeholder: UIText
            if saved {
                placeholder = .plain("Saved: \(SecretStore.masked(env.secrets.key(for: kind) ?? ""))")
            } else if kind.requiresAPIKey {
                placeholder = "Paste your API key"
            } else {
                placeholder = "Optional (auto-reads ~/.omlx/settings.json)"
            }
            blocks.append(field("mset_provider_key", title: kind.requiresAPIKey ? "API key" : "API key (optional)",
                                value: nil, placeholder: placeholder,
                                kind: .secret, submitTitle: save, clearOnSubmit: clears))
            if saved {
                blocks.append(button("mset_provider_key_clear", "Remove Saved Key", style: .destructive))
            }
        }
        if kind == .omlx {
            blocks.append(field("mset_omlx_url", title: "oMLX address", value: settings.omlxBaseURL,
                                placeholder: "http://127.0.0.1:8000/v1", submitTitle: save))
        }
        if kind == .ollama {
            blocks.append(field("mset_ollama_url", title: "Ollama address", value: settings.ollamaBaseURL,
                                placeholder: "http://localhost:11434", submitTitle: save))
        }
        blocks.append(toggle("mset_autonotes", "Write notes when a meeting ends", isOn: settings.autoSummarize))
        blocks.append(button("mset_provider_test", "Test Notes Provider", style: .plain))
        if let check = providerCheck {
            blocks.append(text(.plain(check), style: .caption, lines: 4))
        }

        // Agents
        blocks.append(row(nil, "Meetings in AI agents (MCP)", subtitle: .plain(mcpCommand), icon: "terminal"))
        blocks.append(button("mset_mcp_copy", "Copy MCP Command", style: .plain))
        blocks.append(button("mset_mcp_claude", "Add to Claude Code", style: .plain))
        if let result = mcpResult {
            blocks.append(text(.plain(result), style: .caption, lines: 3))
        }

        // Permission
        let permission = env.systemAudioPermission()
        let permissionText: String
        switch permission {
        case .granted: permissionText = "Allowed for Vitruvian Atrium"
        case .denied: permissionText = "Blocked: allow Vitruvian Atrium under System Audio Recording Only"
        case .unknown: permissionText = "macOS asks the first time a meeting records"
        }
        blocks.append(row(nil, "Call audio", subtitle: .plain(permissionText),
                          icon: permission == .denied ? "exclamationmark.triangle" : "speaker.wave.2"))
        blocks.append(button("mset_open_audio_privacy", "Open Privacy Settings", style: .plain))
        return blocks
    }

    func providerDescription(_ kind: SummaryProviderKind) -> String {
        switch kind {
        case .automatic:
            return env.appleIntelligenceAvailable()
                ? "Written by Apple Intelligence on this Mac."
                : "Apple Intelligence isn't available here, so no notes are written until you choose a provider."
        case .appleIntelligence:
            return env.appleIntelligenceAvailable()
                ? "Written by Apple Intelligence on this Mac."
                : "Apple Intelligence isn't available on this Mac (it needs macOS 26 and Apple Intelligence turned on)."
        case .claudeCode:
            return "Written by the claude CLI with your Claude subscription. The transcript goes to Anthropic."
        case .antigravity:
            return "Written by the agy CLI with your Google subscription. The transcript goes to Google."
        case .anthropic:
            return "Written with your Anthropic API key. The transcript goes to Anthropic."
        case .openAI:
            return "Written with your OpenAI API key. The transcript goes to OpenAI."
        case .gemini:
            return "Written with your Gemini API key. The transcript goes to Google."
        case .openRouter:
            return "Written with your OpenRouter API key. The transcript goes to OpenRouter and its model's provider."
        case .omlx:
            return "Written by a local MLX model in oMLX in one pass. The transcript stays on this Mac."
        case .ollama:
            return "Written by a model running in Ollama. The transcript stays on the machine Ollama runs on."
        case .off:
            return "No notes are written."
        }
    }

    var mcpCommand: String {
        "claude mcp add --scope user vitruvian-scribe -- '\(env.toolExecutable)' --mcp"
    }

    public func settingsEvent(_ event: PanelEvent) -> MeetingEventResult? {
        guard let block = event.block, block.hasPrefix("mset_") else { return nil }
        switch block {
        case "mset_model":
            if let value = event.text { updateSettings { $0.speechModel = value } }
        case "mset_speakers":
            if let value = event.text {
                updateSettings { $0.diarizationModel = value }
                speakerModelError = nil
            }
        case "mset_speakers_download":
            ensureSpeakerModel()
        case "mset_live_speakers":
            if let on = event.isOn { updateSettings { $0.liveSpeakers = on } }
        case "mset_diarize_mic":
            if let on = event.isOn { updateSettings { $0.diarizeMicrophone = on } }
        case "mset_echo":
            if let on = event.isOn { updateSettings { $0.suppressEcho = on } }
        case "mset_detection":
            if let value = event.text, let mode = MeetingDetectionMode(rawValue: value) {
                updateSettings { $0.detection = mode }
            }
        case "mset_autostop":
            if let on = event.isOn { updateSettings { $0.stopWhenCallEnds = on } }
        case "mset_calendar":
            if let on = event.isOn {
                calendarReadAt = nil
                updateSettings { $0.useCalendar = on }
            }
        case "mset_calendar_allow":
            let controller = self
            let hostRef = host
            env.calendar.requestAccess { _ in
                hostRef.scheduleOnToolThread {
                    controller.calendarReadAt = nil
                    controller.changed()
                }
            }
        case "mset_calendar_settings":
            _ = host.open(Self.calendarSettingsURL)
        case "mset_webcalls":
            if let on = event.isOn { updateSettings { $0.detectWebCalls = on } }
        case "mset_retention":
            if let value = event.text, let retention = MeetingRetention(rawValue: value) {
                updateSettings { $0.retention = retention }
            }
        case "mset_keep_audio":
            if let on = event.isOn { updateSettings { $0.keepAudio = on } }
        case "mset_compress":
            if let on = event.isOn { updateSettings { $0.compressAudio = on } }
        case "mset_export":
            if let on = event.isOn { updateSettings { $0.autoExport = on } }
        case "mset_export_folder":
            guard event.kind == .submit, let value = event.text else { return .keep }
            updateSettings { $0.exportFolder = value.trimmingCharacters(in: .whitespacesAndNewlines) }
        case "mset_provider":
            if let value = event.text, let kind = SummaryProviderKind(rawValue: value) {
                providerCheck = nil
                updateSettings { $0.summaryProvider = kind }
            }
        case "mset_provider_model":
            guard event.kind == .submit, let value = event.text else { return .keep }
            let kind = settings.summaryProvider
            updateSettings { $0.summaryModels[kind.rawValue] = value.trimmingCharacters(in: .whitespacesAndNewlines) }
        case "mset_provider_key":
            guard event.kind == .submit, let value = event.text, !value.isEmpty else { return .keep }
            do {
                try env.secrets.setKey(value, for: settings.summaryProvider)
                host.showMessage("API key saved", icon: "key.fill")
            } catch {
                host.showMessage("Could not save the key", icon: "exclamationmark.triangle")
            }
        case "mset_provider_key_clear":
            try? env.secrets.setKey(nil, for: settings.summaryProvider)
            host.showMessage("API key removed", icon: "trash")
        case "mset_omlx_url":
            guard event.kind == .submit, let value = event.text else { return .keep }
            updateSettings { $0.omlxBaseURL = value.trimmingCharacters(in: .whitespacesAndNewlines) }
        case "mset_ollama_url":
            guard event.kind == .submit, let value = event.text else { return .keep }
            updateSettings { $0.ollamaBaseURL = value.trimmingCharacters(in: .whitespacesAndNewlines) }
        case "mset_autonotes":
            if let on = event.isOn { updateSettings { $0.autoSummarize = on } }
        case "mset_provider_test":
            testNotesProvider()
        case "mset_mcp_copy":
            _ = host.copyText(mcpCommand)
            host.showMessage("MCP command copied", icon: "doc.on.doc")
            return .keep
        case "mset_mcp_claude":
            addToClaudeCode()
        case "mset_open_audio_privacy":
            _ = host.open(SystemAudioPermission.settingsURL)
            return .keep
        default:
            return .keep
        }
        return .render
    }

    func testNotesProvider() {
        let chosen = MeetingNotesProviders.effectiveKind(settings, appleIntelligenceAvailable: env.appleIntelligenceAvailable())
        guard let kind = chosen else {
            providerCheck = settings.summaryProvider == .off
                ? "Notes are off."
                : "Apple Intelligence isn't available on this Mac. Choose another provider."
            return
        }
        let generator: any MeetingTextGenerating
        do {
            generator = try env.makeGenerator(kind, settings, env.secrets)
        } catch {
            providerCheck = refusalMessage(error)
            return
        }
        providerCheck = "Asking \(generator.credit)…"
        let hostRef = host
        Task { [weak self] in
            guard let controller = self else { return }
            let answer: String
            do {
                let reply = try await generator.generate(instructions: "Answer with one short sentence.",
                                                         prompt: "Say that you are ready to write meeting notes.")
                answer = "Works: \(Self.clip(reply.trimmingCharacters(in: .whitespacesAndNewlines), 160))"
            } catch {
                answer = "Failed: \(controller.refusalMessage(error))"
            }
            hostRef.scheduleOnToolThread {
                controller.providerCheck = answer
                controller.changed()
            }
        }
    }

    func addToClaudeCode() {
        guard let claude = ClaudeQuotaReader.findClaudeExecutable() else {
            mcpResult = "The claude command was not found. Copy the command and run it where Claude Code is installed."
            return
        }
        mcpResult = "Adding…"
        let runner = env.runner
        let exe = env.toolExecutable
        let hostRef = host
        Task { [weak self] in
            guard let controller = self else { return }
            let message: String
            do {
                let result = try await runner.run(
                    executable: claude.path,
                    arguments: ["mcp", "add", "--scope", "user", "vitruvian-scribe", "--", exe, "--mcp"],
                    environment: ClaudeQuotaReader.cliEnvironment(), workingDirectory: nil, stdinData: nil,
                    timeout: 60, onOutputLine: nil
                )
                if result.exitCode == 0 {
                    message = "Added: Claude Code can now list, search and read your meetings."
                } else {
                    let why = [result.stderr, result.stdout].map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                        .first { !$0.isEmpty } ?? "exit \(result.exitCode)"
                    message = "claude mcp add failed: \(Self.clip(why, 200))"
                }
            } catch {
                message = "claude mcp add failed: \(controller.refusalMessage(error))"
            }
            hostRef.scheduleOnToolThread {
                controller.mcpResult = message
                controller.changed()
            }
        }
    }

    // MARK: - Window

    public func windowOpened() {
        windowOpen = true
        reloadRecent()
    }

    public func windowClosed() {
        windowOpen = false
        renamingSpeaker = nil
        confirmingDelete = false
    }

    /// Draws the meetings window again, at most once a second unless `force`.
    func renderWindow(force: Bool) {
        guard windowOpen else { return }
        let now = clock()
        if !force, let last = lastWindowRender, now.timeIntervalSince(last) < 1 {
            windowDirty = true
            return
        }
        lastWindowRender = now
        windowDirty = false
        host.render(panel: Self.windowPanel, windowPage())
    }

    public func windowPage() -> UITree {
        if let id = windowMeetingID, let meeting = try? env.store.meeting(id: id) {
            return detailPage(meeting)
        }
        return listPage()
    }

    private func listPage() -> UITree {
        let sections = host.supports(.sections)
        let composer = host.supports(.composer)
        var blocks: [UIBlock] = [heading("Meetings", section: sections ? true : nil)]
        if let state = live {
            blocks.append(row(nil, "Recording now", subtitle: .plain("\(state.segments.count) lines so far"),
                              icon: "record.circle"))
            blocks.append(button("mw_open_live", "Show Live Transcript", style: .prominent))
            if !state.stopping { blocks.append(button("mw_stop", "Stop Meeting", style: .destructive)) }
        } else if isSupported {
            blocks.append(button("mw_record", "Record Meeting", style: .prominent))
        }
        blocks.append(field("mw_search", value: windowQuery, placeholder: "Search every transcript",
                            submitTitle: composer ? UIText.plain("Search") : nil,
                            submitIcon: composer ? "magnifyingglass" : nil))
        if !windowQuery.isEmpty {
            blocks.append(button("mw_clear_search", "Clear Search", style: .plain))
            if windowHits.isEmpty {
                blocks.append(text(.plain("Nothing matches “\(windowQuery)”."), style: .caption))
            } else {
                blocks.append(list("mw_hits", windowHits.prefix(100).map { hit -> UIListRow in
                    let name = hit.meeting.speakerName(hit.segment.speakerKey)
                    return UIListRow(id: "h_\(hit.meeting.id)", title: .plain(Self.clip(hit.segment.text, 140)),
                                     subtitle: .plain("\(hit.meeting.title) · \(MeetingFormat.clock(hit.segment.startMs)) · \(name)"),
                                     icon: "text.magnifyingglass")
                }))
            }
            return UITree(blocks: blocks)
        }
        let meetings = (try? env.store.meetings(since: nil, limit: 150)) ?? []
        if meetings.isEmpty {
            blocks.append(text("No meetings yet. Record one from the island, the command bar or a shortcut.",
                               style: .caption))
        } else {
            blocks.append(list("mw_list", meetings.map { meeting in
                UIListRow(id: "m_\(meeting.id)", title: .plain(meeting.title),
                          subtitle: .plain(Self.subtitle(meeting)), icon: Self.icon(meeting),
                          trailing: processing[meeting.id] != nil ? UIText.plain("Processing") : nil)
            }))
        }
        return UITree(blocks: blocks)
    }

    private func detailPage(_ meeting: MeetingRecord) -> UITree {
        let sections = host.supports(.sections)
        let composer = host.supports(.composer)
        let isLive = live?.meetingID == meeting.id
        let segments = (try? env.store.segments(meetingID: meeting.id)) ?? []
        let turns = MeetingFormat.turns(segments, meeting: meeting)
        var blocks: [UIBlock] = [button("mw_back", "‹ All Meetings", style: .plain), heading(.plain(meeting.title))]

        var info = "\(MeetingFormat.longDate(meeting.startedAt, timeZone: .current))"
        if meeting.durationMs > 0 { info += " · \(MeetingFormat.duration(meeting.durationMs))" }
        if let app = meeting.app { info += " · \(app)" }
        blocks.append(text(.plain(info), style: .caption))

        if isLive, let state = live {
            blocks.append(row(nil, state.stopping ? "Finishing…" : "Recording", subtitle: .plain(state.microphoneName),
                              icon: "record.circle"))
            if let warning = state.warning { blocks.append(text(.plain(warning), style: .caption)) }
            if !state.stopping { blocks.append(button("mw_stop", "Stop Meeting", style: .destructive)) }
        } else if let stage = processing[meeting.id] {
            blocks.append(progress(nil, label: .plain(stage)))
        } else if meeting.status == .interrupted {
            blocks.append(text("Scribe stopped while this meeting was recording; what was transcribed is kept.",
                               style: .caption))
        }

        if confirmingDelete {
            blocks.append(row(nil, "Delete this meeting?",
                              subtitle: "Its transcript, notes and audio go to the Trash. Exported Markdown stays.",
                              icon: "trash"))
            blocks.append(button("mw_delete_confirm", "Delete Meeting", style: .destructive))
            blocks.append(button("mw_delete_cancel", "Keep It", style: .plain))
            return UITree(blocks: blocks)
        }

        if !isLive {
            blocks.append(field("mw_title", title: "Title", value: meeting.title,
                                submitTitle: composer ? UIText.plain("Rename") : nil))
            blocks += actionBlocks(meeting)
        }

        // Notes
        if let notes = meeting.notes, !notes.isEmpty {
            blocks.append(heading("Notes", section: sections ? true : nil))
            if !notes.summary.isEmpty {
                for piece in Self.pieces(notes.summary) { blocks.append(text(.plain(piece), style: .body)) }
            }
            let lists: [(String, [String])] = [
                ("Key points", notes.keyPoints),
                ("Decisions", notes.decisions),
                ("Action items", notes.actionItems.map { item -> String in
                    var line = item.task
                    if let owner = item.owner, !owner.isEmpty { line = "\(owner): \(line)" }
                    if let due = item.due, !due.isEmpty { line += " (due \(due))" }
                    return line
                }),
            ]
            for (title, items) in lists where !items.isEmpty {
                blocks.append(text(.plain(title), style: .secondary))
                for piece in Self.pieces(items.map { "• \($0)" }.joined(separator: "\n")) {
                    blocks.append(text(.plain(piece), style: .body))
                }
            }
            if !notes.chapters.isEmpty {
                blocks.append(list("mw_chapters", notes.chapters.prefix(40).enumerated().map { index, chapter in
                    UIListRow(id: "c_\(index)", title: .plain(chapter.title),
                              subtitle: chapter.summary.map { UIText.plain($0) }, icon: "bookmark",
                              trailing: .plain(MeetingFormat.clock(chapter.startMs)))
                }))
            }
            blocks.append(text(.plain("Written by \(MeetingFormat.providerCredit(notes))."), style: .caption))
        }
        for problem in [meeting.notesError, meeting.speakersError, meeting.exportError, meeting.error].compactMap({ $0 }) {
            blocks.append(text(.plain(problem), style: .caption))
        }

        // Speakers
        let keys = Self.speakerKeys(turns)
        if !keys.isEmpty {
            blocks.append(heading("Speakers", section: sections ? true : nil))
            if let key = renamingSpeaker {
                blocks.append(field("mw_speaker_name", title: .plain("Name for \(meeting.speakerName(key))"),
                                    value: meeting.speakerNames[key] ?? "", placeholder: "A name",
                                    submitTitle: composer ? UIText.plain("Save") : nil))
                blocks.append(button("mw_speaker_cancel", "Cancel", style: .plain))
            } else {
                blocks.append(list("mw_speakers", keys.map { key -> UIListRow in
                    let lines = turns.filter { $0.speakerKey == key }.count
                    return UIListRow(id: "s_\(key)", title: .plain(meeting.speakerName(key)),
                                     subtitle: .plain("\(lines) turns · tap to rename"),
                                     icon: key == MeetingSpeaker.you ? "person.fill" : "person.2.fill")
                }))
            }
        }

        // Transcript, a page at a time to stay within a panel's size.
        blocks.append(heading("Transcript", section: sections ? true : nil))
        let pages = max(1, (turns.count + Self.turnsPerPage - 1) / Self.turnsPerPage)
        let page = min(pages - 1, max(0, windowPageIndex ?? (isLive ? pages - 1 : 0)))
        if turns.isEmpty {
            blocks.append(text(.plain(isLive ? "Listening… lines appear a few seconds after each pause."
                                             : "No speech was transcribed."), style: .caption))
        } else {
            if pages > 1 {
                blocks.append(text(.plain("Part \(page + 1) of \(pages)"), style: .caption))
                if page > 0 { blocks.append(button("mw_page_prev", "Earlier", style: .plain)) }
            }
            let start = page * Self.turnsPerPage
            let shown = turns[start..<min(turns.count, start + Self.turnsPerPage)]
            let messages = host.supports(.messages)
            for turn in shown {
                let body = Self.clip(turn.text, Self.maxTextBlock)
                if messages {
                    blocks.append(message(sender: .plain(turn.speakerName), text: .plain(body),
                                          timestamp: .plain(MeetingFormat.clock(turn.startMs)),
                                          outgoing: turn.speakerKey == MeetingSpeaker.you,
                                          fallback: .plain("\(turn.speakerName): \(body)")))
                } else {
                    blocks.append(text(.plain("[\(MeetingFormat.clock(turn.startMs))] \(turn.speakerName): \(body)"),
                                       style: .body))
                }
            }
            if pages > 1 && page < pages - 1 { blocks.append(button("mw_page_next", "Later", style: .plain)) }
        }
        // A panel holds at most 200 blocks.
        if blocks.count > UILimits.maxBlocks {
            blocks = Array(blocks.prefix(UILimits.maxBlocks))
        }
        return UITree(blocks: blocks, scrollToBottom: isLive && composer ? true : nil)
    }

    private func actionBlocks(_ meeting: MeetingRecord) -> [UIBlock] {
        let items: [(String, String, String)] = [
            ("copy_md", "Copy Markdown", "doc.on.doc"),
            ("copy_text", "Copy Text", "text.alignleft"),
            ("copy_srt", "Copy SRT", "captions.bubble"),
            ("copy_vtt", "Copy VTT", "captions.bubble"),
            ("export", "Export", "square.and.arrow.down"),
            ("reveal", "Show in Finder", "folder"),
        ]
        let more: [(String, String, String)] = [
            ("notes", meeting.notes == nil ? "Write Notes" : "Write Notes Again", "text.badge.checkmark"),
            ("speakers", "Find Speakers Again", "person.2.wave.2"),
            ("colab", "Transcribe on Colab", "cloud.bolt"),
            ("delete", "Delete", "trash"),
        ]
        if host.supports(.actions) {
            return [
                actions("mw_actions", items: items.map { UIAction(id: $0.0, title: .plain($0.1), icon: $0.2) },
                        fallback: "Copy or export from Scribe's Meetings window"),
                actions("mw_more", items: more.map {
                    UIAction(id: $0.0, title: .plain($0.1), icon: $0.2,
                             style: $0.0 == "delete" ? ButtonBlock.Style.destructive : nil)
                }, fallback: "More actions in Scribe's Meetings window"),
            ]
        }
        return (items + more).map { button("mw_act_\($0.0)", .plain($0.1), style: $0.0 == "delete" ? .destructive : .plain) }
    }

    public func windowEvent(_ event: PanelEvent) -> PanelAnswer {
        guard let block = event.block else { return .keep }
        switch block {
        case "mw_back":
            showInWindow(nil)
        case "mw_record":
            do {
                try startMeeting(appBundleID: nil)
                showInWindow(live?.meetingID)
            } catch {
                host.showMessage(refusalMessage(error), icon: "exclamationmark.triangle")
            }
        case "mw_stop":
            stopMeeting()
        case "mw_open_live":
            showInWindow(live?.meetingID)
        case "mw_search":
            guard let query = event.text else { return .keep }
            windowQuery = query.trimmingCharacters(in: .whitespacesAndNewlines)
            if event.kind == .change && !windowQuery.isEmpty { return .keep }
            windowHits = windowQuery.isEmpty ? [] : ((try? env.store.search(windowQuery, since: nil, limit: 100)) ?? [])
        case "mw_clear_search":
            windowQuery = ""
            windowHits = []
        case "mw_list", "mw_hits":
            guard let row = event.row else { return .keep }
            if row.hasPrefix("m_") { showInWindow(String(row.dropFirst(2))) }
            if row.hasPrefix("h_") { showInWindow(String(row.dropFirst(2))) }
        case "mw_page_prev", "mw_page_next":
            guard let id = windowMeetingID, let meeting = try? env.store.meeting(id: id) else { return .keep }
            let turns = MeetingFormat.turns((try? env.store.segments(meetingID: id)) ?? [], meeting: meeting).count
            let pages = max(1, (turns + Self.turnsPerPage - 1) / Self.turnsPerPage)
            let current = windowPageIndex ?? (live?.meetingID == id ? pages - 1 : 0)
            windowPageIndex = min(pages - 1, max(0, current + (block == "mw_page_next" ? 1 : -1)))
        case "mw_chapters":
            guard let id = windowMeetingID, let row = event.row, row.hasPrefix("c_"),
                  let index = Int(row.dropFirst(2)), let meeting = try? env.store.meeting(id: id),
                  let chapters = meeting.notes?.chapters, index < chapters.count else { return .keep }
            let turns = MeetingFormat.turns((try? env.store.segments(meetingID: id)) ?? [], meeting: meeting)
            let position = turns.firstIndex { $0.startMs >= chapters[index].startMs } ?? 0
            windowPageIndex = position / Self.turnsPerPage
        case "mw_title":
            guard event.kind == .submit, let value = event.text else { return .keep }
            let title = MeetingFormat.oneLine(value)
            guard !title.isEmpty else { return .keep }
            editMeeting { meeting in
                meeting.title = title
                meeting.titleSource = "user"
            }
        case "mw_speakers":
            guard let row = event.row, row.hasPrefix("s_") else { return .keep }
            renamingSpeaker = String(row.dropFirst(2))
        case "mw_speaker_name":
            guard event.kind == .submit, let key = renamingSpeaker, let value = event.text else { return .keep }
            let name = MeetingFormat.oneLine(value)
            editMeeting { meeting in
                if name.isEmpty {
                    meeting.speakerNames.removeValue(forKey: key)
                } else {
                    meeting.speakerNames[key] = name
                }
            }
            renamingSpeaker = nil
        case "mw_speaker_cancel":
            renamingSpeaker = nil
        case "mw_actions", "mw_more":
            guard let item = event.row else { return .keep }
            return windowAction(item)
        case "mw_delete_confirm":
            if let id = windowMeetingID { deleteMeeting(id) }
            showInWindow(nil)
        case "mw_delete_cancel":
            confirmingDelete = false
        default:
            if block.hasPrefix("mw_act_") {
                return windowAction(String(block.dropFirst("mw_act_".count)))
            }
            return .keep
        }
        lastWindowRender = clock()
        windowDirty = false
        return .page(windowPage())
    }

    private func windowAction(_ item: String) -> PanelAnswer {
        guard let id = windowMeetingID, var meeting = try? env.store.meeting(id: id) else { return .keep }
        let segments = (try? env.store.segments(meetingID: id)) ?? []
        let turns = MeetingFormat.turns(segments, meeting: meeting)
        switch item {
        case "copy_md":
            copy(MeetingFormat.markdown(meeting: meeting, segments: segments), what: "Markdown")
        case "copy_text":
            copy(MeetingFormat.plainText(turns), what: "Transcript")
        case "copy_srt":
            copy(MeetingFormat.srt(turns), what: "SRT")
        case "copy_vtt":
            copy(MeetingFormat.vtt(turns), what: "WebVTT")
        case "export":
            do {
                let url = try makeProcessor().export(&meeting)
                try env.store.save(meeting)
                host.showMessage("Saved \(url.lastPathComponent)", icon: "square.and.arrow.down")
            } catch {
                host.showMessage("Export failed: \(refusalMessage(error))", icon: "exclamationmark.triangle")
            }
        case "reveal":
            let target = meeting.exportPath.map { URL(fileURLWithPath: $0).deletingLastPathComponent() }
                ?? env.store.audioFolder(for: id)
            if !host.open(target.absoluteString) {
                copy(target.path, what: "Folder path")
            }
        case "notes":
            process(meetingID: id, steps: meeting.exportPath == nil ? [.notes] : [.notes, .export])
        case "speakers":
            process(meetingID: id, steps: meeting.exportPath == nil ? [.speakers] : [.speakers, .export])
        case "colab":
            transcribeOnColab(meetingID: id)
        case "delete":
            confirmingDelete = true
        default:
            return .keep
        }
        lastWindowRender = clock()
        windowDirty = false
        return .page(windowPage())
    }

    private func copy(_ text: String, what: String) {
        if host.copyText(text) {
            host.showMessage("\(what) copied", icon: "doc.on.doc")
        } else {
            host.showMessage("Could not copy to the clipboard", icon: "exclamationmark.triangle")
        }
    }

    /// Changes the shown meeting, saves it, and refreshes its exported Markdown.
    private func editMeeting(_ change: (inout MeetingRecord) -> Void) {
        guard let id = windowMeetingID, var meeting = try? env.store.meeting(id: id) else { return }
        change(&meeting)
        if meeting.exportPath != nil {
            _ = try? makeProcessor().export(&meeting)
        }
        try? env.store.save(meeting)
        reloadRecent()
        onChange?()
    }

    func deleteMeeting(_ id: String) {
        guard live?.meetingID != id else {
            host.showMessage("Stop the meeting before deleting it", icon: "exclamationmark.triangle")
            return
        }
        tasks[id]?.cancel()
        let folder = env.store.audioFolder(for: id)
        if FileManager.default.fileExists(atPath: folder.path) {
            if (try? FileManager.default.trash(folder)) == nil {
                try? FileManager.default.removeItem(at: folder)
            }
        }
        try? env.store.deleteMeeting(id: id)
        host.showMessage("Meeting deleted", icon: "trash")
        reloadRecent()
        onChange?()
    }

    // MARK: - Helpers

    static func subtitle(_ meeting: MeetingRecord) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "EEE d MMM, HH:mm"
        var parts = [formatter.string(from: meeting.startedAt)]
        if meeting.durationMs > 0 { parts.append(MeetingFormat.duration(meeting.durationMs)) }
        switch meeting.status {
        case .recording: parts.append("recording")
        case .processing: parts.append("processing")
        case .failed: parts.append("failed")
        case .interrupted: parts.append("interrupted")
        case .ready:
            if meeting.remoteSpeakerCount > 1 { parts.append("\(meeting.remoteSpeakerCount + 1) speakers") }
            if meeting.notes != nil { parts.append("notes") }
        }
        return parts.joined(separator: " · ")
    }

    static func icon(_ meeting: MeetingRecord) -> String {
        switch meeting.status {
        case .recording: return "record.circle"
        case .processing: return "hourglass"
        case .failed, .interrupted: return "exclamationmark.triangle"
        case .ready: return meeting.notes == nil ? "waveform" : "text.badge.checkmark"
        }
    }

    static func speakerKeys(_ turns: [MeetingTurn]) -> [String] {
        var seen = Set<String>()
        return turns.compactMap { seen.insert($0.speakerKey).inserted ? $0.speakerKey : nil }
    }

    static func clip(_ text: String, _ limit: Int) -> String {
        text.count > limit ? String(text.prefix(limit - 1)) + "…" : text
    }

    /// Long text split at line breaks into pieces a text block takes.
    static func pieces(_ text: String) -> [String] {
        var out: [String] = []
        var current = ""
        for line in text.components(separatedBy: "\n") {
            if !current.isEmpty, current.count + line.count + 1 > maxTextBlock {
                out.append(current)
                current = ""
            }
            current += current.isEmpty ? clip(line, maxTextBlock) : "\n" + clip(line, maxTextBlock)
        }
        if !current.isEmpty { out.append(current) }
        return out
    }
}

extension MeetingController {
    static let calendarSettingsURL = "x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars"

    static func calendarHelp(_ access: CalendarAccess) -> String {
        let what = "Uses the event under way for the meeting's title and who was invited, and trusts a call sooner during one."
        switch access {
        case .granted: return what
        case .notAsked: return what + " macOS asks once, for Vitruvian Atrium."
        case .denied:
            return "Calendar access is off for Vitruvian Atrium: allow it in System Settings › Privacy & Security › Calendars."
        case .unavailable: return "There is no calendar to read here."
        }
    }

    func webCallHelp() -> String {
        var help = "Reads the tab addresses of a browser that is using your microphone, so a Google Meet, Teams or "
            + "Zoom call in it is noticed in seconds. macOS asks once per browser."
        let refused = webCallsRefused.keys.sorted().map(CallAppCatalog.name(of:))
        if !refused.isEmpty {
            help += " \(refused.joined(separator: ", ")) said no: allow Vitruvian Atrium to control it in System "
                + "Settings › Privacy & Security › Automation."
        }
        return help
    }
}
