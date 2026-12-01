// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import Combine
import Foundation

/// Where Copy puts text: the system's general pasteboard in the app; tests give one that keeps what it was given.
/// (Not "Pasteboard": Carbon has a type of that name, which every file importing AppKit also sees.)
public protocol TextPasteboard: AnyObject {
    func setString(_ text: String)
}

/// Copy's pasteboard: the system's general one, as plain text.
public final class SystemPasteboard: TextPasteboard {
    public init() {}

    public func setString(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}

/// A step a message action needs from the person before it can go on: a question to answer, or a picker or sheet
/// to show. The views (Task 12) show it and answer with `confirm()`, a picker's own call, or `dismissRequest()`.
public enum MessageActionRequest: Equatable, Sendable {
    /// Unsend and Delete for Me ask first, with this question.
    case confirm(MessageAction, messageID: String, prompt: String)
    /// The forward picker, for this message.
    case forward(messageID: String)
    /// The forward picker, for the messages selected together (oldest first).
    case forwardMany(messageIDs: [String])
    /// Delete for Me asks first, for the messages selected together (oldest first), with this question.
    case confirmDeleteMany(messageIDs: [String], prompt: String)
    case reactionPicker(messageID: String)
    /// Edit History: the versions (`history(of:)`) below the bubble, in the timeline it was asked from (the chat's or
    /// the thread pane's).
    case history(messageID: String, source: MessageSource)
    /// The Send Later picker, for the composer's text.
    case sendLater
    /// "Create quick reply from draft": a title, then `createQuickReply(title:)`.
    case quickReplyTitle
    /// "Report a Problem", pre-filled with the active chat and/or message ID.
    case reportProblem(roomID: String?, eventID: String?)
}

extension MessageActionRequest {
    /// The question a confirmation shows, with the action it is for; nil for a request that is not one.
    public var confirmation: (action: MessageAction, prompt: String)? {
        switch self {
        case let .confirm(action, _, prompt): (action, prompt)
        case let .confirmDeleteMany(_, prompt): (.deleteForMe, prompt)
        default: nil
        }
    }
}

/// Where a message was acted on: the chat's timeline, or the thread pane (a thread's root is in both).
public enum MessageSource: Hashable, Sendable {
    case chat, thread
}

/// Which message the keys and the Message menu act on: the chat's selected message, or, after a click in the
/// thread pane, the pane's (acted on `from: .thread`, so what goes into a composer goes into the pane's).
@MainActor
public final class MessageFocus: ObservableObject {
    /// The message selected in the thread pane: with several selected, the end that moves. Choosing one message any
    /// other way (a click, Esc) ends the several, as in the chat (`ConversationModel.selectedMessageID`).
    @Published public var paneSelection: String? {
        didSet { if !isExtendingPaneSelection { paneRangeAnchorID = nil } }
    }
    /// The message the several selected in the pane began at; nil with none or one selected.
    @Published public private(set) var paneRangeAnchorID: String?
    private var isExtendingPaneSelection = false
    /// The pane was clicked last (its messages or its composer), not the chat.
    @Published public var inPane = false

    public init() {}

    /// Every message selected in the pane, oldest first (`ids`: the pane's messages): none, one, or a run.
    public func paneSelectedIDs(in ids: [String]) -> [String] {
        MessageRangeSelection.selected(focus: paneSelection, anchor: paneRangeAnchorID, in: ids)
    }

    /// Several messages are selected in the pane: its Copy, Forward and Delete bar shows.
    public func isMultiSelectingInPane(in ids: [String]) -> Bool { paneSelectedIDs(in: ids).count > 1 }

    private func applyPane(_ state: MessageRangeSelection.State) {
        isExtendingPaneSelection = true
        paneSelection = state.focus
        paneRangeAnchorID = state.anchor
        isExtendingPaneSelection = false
    }

    /// Shift+↑ (`step` -1) or Shift+↓ (+1) in the pane, with the same rules as in the chat. False when not used.
    @discardableResult
    public func extendPaneSelection(by step: Int, in ids: [String]) -> Bool {
        guard let state = MessageRangeSelection.step(focus: paneSelection, anchor: paneRangeAnchorID, by: step, in: ids)
        else { return false }
        applyPane(state)
        return true
    }

    /// A Shift-click on `id` in the pane.
    public func extendPaneSelection(to id: String, in ids: [String]) {
        guard let state = MessageRangeSelection.extend(focus: paneSelection, anchor: paneRangeAnchorID, to: id, in: ids)
        else { return }
        applyPane(state)
    }

    /// The pane's messages changed (a reply was deleted, the thread was closed or another opened): what is selected
    /// but gone is let go. A selected message that is gone ends the selection; an anchor that is gone leaves the
    /// moving end alone.
    public func prunePaneSelection(in ids: [String]) {
        if let selected = paneSelection, !ids.contains(selected) {
            paneSelection = nil
            return
        }
        if let anchor = MessageRangeSelection.anchorAfterPruning(focus: paneSelection, anchor: paneRangeAnchorID, in: ids) {
            paneRangeAnchorID = anchor
        }
    }

    /// Where ⌘C is: the pane after a click there, else the chat; anywhere when the keyboard isn't in the chat.
    public func copyPlace(inConversation: Bool) -> CopyPlace {
        guard inConversation else { return .elsewhere }
        return inPane ? .pane : .chat
    }

    /// The message the keys act on, and where it was selected; nil with none selected there.
    public func target(chatSelection: String?) -> (id: String, source: MessageSource)? {
        if inPane { return paneSelection.map { ($0, .thread) } }
        return chatSelection.map { ($0, .chat) }
    }
}

/// Where the keyboard is, for ⌘C: the open chat, its thread pane, or anywhere else (search, a sheet, Settings).
public enum CopyPlace: Sendable {
    case chat, pane, elsewhere
}

/// What ⌘C copies.
public enum CopyChoice: Equatable, Sendable {
    /// The text selected in a text view: the system's Copy.
    case text
    /// The selected message, as the message menu's Copy does.
    case message(id: String, source: MessageSource)
    /// Nothing to copy: the system's Copy, which says so.
    case nothing
}

/// What a message's menu, its keys and its commands do (02 §3.4.2, the 4.3 subset), for the open chat.
///
/// Every action is checked against `MessageActions.available` first: one the chat shows greyed says why (its toast is
/// the greyed line, naming the network) and sends nothing; one it doesn't offer does nothing.
///
/// **Nothing is shown as done before the engine says so** (Review Focus 1). Unsend, Delete for Me, bookmarks and
/// votes go to the engine, and the chat is read again for what it stores. A refusal the engine gives at once is a
/// toast in Vitruvian Courier's words (-32024 is "That message can’t be changed any more.", Ruling 35). An unsend or an edit
/// the engine took can still be refused by the network later: the engine marks the redaction, or the edit, failed,
/// the chat shows the message as it was, and the toast says "Couldn’t unsend: WhatsApp said no." (or "Couldn’t edit:
/// …"), once. An unsend is followed by its redaction's ID; an edit (sent by the composer) by the status changes the
/// engine reports in the open chat, which bring the timeline's "Edit not sent".
///
/// Toasts go through `onToast`, which the app points at the inbox's one toast surface. Message text, names and
/// search text are never logged.
@MainActor
public final class MessageActionsModel: ObservableObject {
    /// What the views are to ask or show; nil when nothing is waiting.
    @Published public private(set) var request: MessageActionRequest?
    /// Per-event inline translation dispositions (`MessageTranslations.tsx` / `MessageTranslationRow.tsx`).
    @Published public private(set) var translations: [String: AIProviderDisposition] = [:]
    /// Per-event requested translation target language names.
    @Published public private(set) var translationTargetLanguages: [String: String] = [:]
    /// Per-event active translation requests in flight.
    @Published public private(set) var translatingEventIDs: Set<String> = []
    /// Per-event provenance footers (`via <model> · on this Mac` or `via <model> · sent to <Provider>`).
    @Published public private(set) var translationProvenance: [String: String] = [:]
    /// AI provider used for message translation and article summaries.
    public var aiProvider: any AIProvider = UnavailableAIProvider() {
        didSet { articleSummaries.aiProvider = aiProvider }
    }
    /// The summaries of linked articles shown under link cards ("Summarize"), and the cache that keeps them.
    public let articleSummaries: ArticleSummaryModel
    /// AI preferences (`AIPreferences`) used to resolve `responseLanguage` and provenance.
    public var aiPreferences: AIPreferences = AIPreferences()
    /// Opens Settings ▸ AI.
    public var onOpenAISettings: @MainActor () -> Void = {}
    /// Where toasts go: the inbox's (`InboxModel.announce`).
    public var onToast: @MainActor (String) -> Void = { _ in }
    /// Opens a link in the browser (NSWorkspace in the app).
    public var openURL: @MainActor (URL) -> Void = { _ in }
    /// How Copy with Timestamp writes a message's time.
    public var formatTime: @MainActor (Date) -> String = { date in
        DateFormatter.localizedString(from: date, dateStyle: .short, timeStyle: .short)
    }
    /// Where "Create quick reply from draft" saves; nil offers none.
    public var quickReplies: QuickReplies?
    /// Shared Read Aloud service (`VitruvianSpeaker --say` or `AVSpeechSynthesizer` fallback).
    public let readAloud: ReadAloudService
    /// How long a forward waits for the engine's answer; nil is the client's own limit. Tests shorten it.
    var forwardTimeout: TimeInterval?

    private let conversation: ConversationModel
    private let appModel: AppModel
    private let preferences: ComposerPreferences
    private let pasteboard: TextPasteboard
    private weak var observedLifecycle: SystemLifecycleModel?
    private var subscriptions: [AnyCancellable] = []
    private var aiStoreCancellable: AnyCancellable?
    private var translationTasks: [String: Task<Void, Never>] = [:]
    /// Unsends the engine took, by their redaction's event ID, with the chat's network for the toast: the network
    /// may still refuse them.
    private var pendingUnsends: [String: String] = [:]
    /// Events of the open chat whose status changed since the timeline last showed them: a refused edit among them
    /// is news.
    private var changedStatuses: Set<String> = []
    /// Refused edits already told, so a later read doesn't tell them again.
    private var toldEdits: Set<String> = []

    public init(conversation: ConversationModel, appModel: AppModel, preferences: ComposerPreferences,
                pasteboard: TextPasteboard, readAloud: ReadAloudService? = nil) {
        let resolvedReadAloud = readAloud ?? ReadAloudService()
        let summaries = ArticleSummaryModel(reader: EngineArticleReader(client: { [weak appModel] in appModel?.client }))
        self.articleSummaries = summaries
        self.conversation = conversation
        self.appModel = appModel
        self.preferences = preferences
        self.pasteboard = pasteboard
        self.readAloud = resolvedReadAloud
        self.formatTime = { [weak preferences] date in
            (preferences?.timeFormat ?? .system).formatDateTime(date, dateStyle: .short)
        }
        if readAloud == nil {
            resolvedReadAloud.onNotice = { [weak self] message in
                self?.onToast(message)
            }
        }
        summaries.providerName = { [weak self] in
            self.map { $0.aiProvider.providerName(preferences: $0.aiPreferences) } ?? ""
        }
        summaries.provenance = { [weak self] in
            self.map { $0.aiProvider.provenanceFooter(preferences: $0.aiPreferences) } ?? ""
        }
        summaries.isLocked = { [weak self] in self?.isLocked ?? false }
        // The cards' panels redraw when a summary moves on: the timeline reads it through this model.
        subscriptions.append(summaries.objectWillChange.sink { [weak self] _ in self?.objectWillChange.send() })
        appModel.onChange { [weak self] change in self?.handle(change) }
        subscriptions.append(resolvedReadAloud.objectWillChange.sink { [weak self] _ in
            self?.objectWillChange.send()
        })
        // @Published hands over the new value before it is stored: it is the one looked at.
        subscriptions.append(conversation.$items.sink { [weak self] items in self?.timelineChanged(items) })
        subscriptions.append(conversation.thread.$items.sink { [weak self] items in self?.timelineChanged(items) })
        subscriptions.append(conversation.$roomID.removeDuplicates().sink { [weak self] _ in
            self?.changedStatuses = []
            self?.request = nil
            self?.cancelAllTranslations()
        })
        subscriptions.append(
            NotificationCenter.default
                .publisher(for: SystemLifecycleModel.didLockNotification)
                .sink { [weak self] notification in
                    self?.observedLifecycle = notification.object as? SystemLifecycleModel
                    self?.dismissAllPresentations()
                }
        )
    }

    public func dismissAllPresentations() {
        request = nil
        // A summary in flight stops, so a read the lock refused can't go on to a web search.
        articleSummaries.dismissAll()
    }

    /// Binds this model to a shared `AIProviderStore` so `aiPreferences` and live `aiProvider` updates stay in sync.
    public func bindAIProviderStore(_ store: AIProviderStore) {
        aiPreferences = store.preferences
        aiProvider = store.provider
        aiStoreCancellable = store.$provider
            .sink { [weak self] nextProvider in
                self?.aiProvider = nextProvider
            }
    }

    /// Summarizes the article behind a link ("Summarize" on a card, "Summarize Link" in a message's menu): the panel
    /// under the card shows it. Nothing is posted to the chat. A summary kept for the link is shown without sending
    /// anything.
    public func summarizeLink(_ request: ArticleSummaryRequest) {
        guard !isLocked else { return }
        articleSummaries.summarize(request)
    }

    /// Requests inline translation for `eventID` into `targetLanguage` (defaulting to `aiPreferences.responseLanguage`) using `aiProvider`.
    public func translateMessage(eventID: String, targetLanguage: String? = nil) {
        guard !isLocked else { return }
        let messageText = (conversation.message(eventID, from: .chat) ?? conversation.message(eventID, from: .thread))?.rich.text ?? ""
        guard !messageText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        let trimmedTarget = targetLanguage?.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedLanguage = (trimmedTarget?.isEmpty == false ? trimmedTarget : nil) ?? aiPreferences.responseLanguage
        translationTargetLanguages[eventID] = resolvedLanguage
        translationTasks[eventID]?.cancel()
        translationTasks[eventID] = nil

        guard aiProvider.isAvailable else {
            translatingEventIDs.remove(eventID)
            translationProvenance.removeValue(forKey: eventID)
            let reason = (aiProvider as? UnavailableAIProvider)?.hasCustomReason == true
                ? aiProvider.unavailableReason
                : String(localized: "Message translation isn’t available yet in Vitruvian Courier.")
            translations[eventID] = .unavailable(reason: reason)
            return
        }

        let provider = aiProvider
        let provenance = provider.provenanceFooter(preferences: aiPreferences)
        let startedRoom = conversation.roomID
        translatingEventIDs.insert(eventID)
        translations.removeValue(forKey: eventID)

        translationTasks[eventID] = Task { @MainActor [weak self] in
            let disposition = await provider.translate(text: messageText, targetLanguage: resolvedLanguage)
            guard !Task.isCancelled, let self, self.conversation.roomID == startedRoom else { return }
            self.translatingEventIDs.remove(eventID)
            self.translationTasks[eventID] = nil
            self.translations[eventID] = disposition
            if case .text = disposition {
                self.translationProvenance[eventID] = provenance
            } else {
                self.translationProvenance.removeValue(forKey: eventID)
            }
        }
    }

    /// Waits for an in-flight translation of `eventID` to finish (for deterministic tests).
    public func waitForTranslation(eventID: String) async {
        await translationTasks[eventID]?.value
    }

    private func cancelAllTranslations() {
        for task in translationTasks.values {
            task.cancel()
        }
        translationTasks.removeAll()
        translatingEventIDs.removeAll()
    }

    /// Dismisses the inline translation row for `eventID`.
    public func dismissTranslation(eventID: String) {
        translationTasks[eventID]?.cancel()
        translationTasks.removeValue(forKey: eventID)
        translatingEventIDs.remove(eventID)
        translations.removeValue(forKey: eventID)
        translationTargetLanguages.removeValue(forKey: eventID)
        translationProvenance.removeValue(forKey: eventID)
    }

    public var lifecycle: SystemLifecycleModel {
        observedLifecycle
            ?? conversation.composer.hotkeyDispatcher?.lifecycle
            ?? conversation.lifecycle
    }

    public var isLocked: Bool {
        !AppLockGate.shared.canPerform(.other, lifecycle: lifecycle)
            || conversation.isLocked
    }

    /// Copies plain text (such as a voice-note transcript) to the pasteboard when unlocked.
    public func copyPlainText(_ text: String) {
        guard !isLocked, !text.isEmpty else { return }
        pasteboard.setString(text)
        onToast(String(localized: "Copied to clipboard"))
    }

    /// Reads a timeline message aloud (`docs/read-aloud.md` §1) when unlocked.
    public func readAloudMessage(
        _ messageID: String,
        transcript: String? = nil,
        chatTitle: String = "",
        from source: MessageSource = .chat
    ) {
        guard !isLocked else { return }
        guard let message = conversation.message(messageID, from: source) else { return }
        guard let spoken = ReadAloudText.forMessage(message, transcript: transcript, chatTitle: chatTitle) else { return }
        let service = readAloud
        Task { [weak self] in
            await service.readAloud(spoken) { [weak self] notice in
                self?.onToast(notice)
            }
        }
    }

    /// Reads a voice-note transcript aloud (`"<Sender> says: <transcript>"` or `"You said: <transcript>"`).
    public func readAloudTranscript(_ transcript: String, message: TimelineMessage, chatTitle: String = "") {
        guard !isLocked else { return }
        guard let spoken = ReadAloudText.forTranscript(
            transcript,
            mine: message.mine,
            senderName: message.senderName,
            chatTitle: chatTitle
        ) else { return }
        let service = readAloud
        Task { [weak self] in
            await service.readAloud(spoken) { [weak self] notice in
                self?.onToast(notice)
            }
        }
    }

    /// Reads an AI chat summary aloud.
    public func readAloudSummary(_ summary: String) {
        guard !isLocked else { return }
        guard let spoken = ReadAloudText.forSummary(summary) else { return }
        let service = readAloud
        Task { [weak self] in
            await service.readAloud(spoken) { [weak self] notice in
                self?.onToast(notice)
            }
        }
    }

    // MARK: - The menu

    /// Does `action` to the open chat's message `messageID`, acted on `from` the chat or the thread pane, or asks
    /// first (Unsend, Delete for Me), or asks the views for a picker (Forward, React, Edit History). The message is
    /// looked for where it was acted on first, then in the other (a reply is only in the pane; the root is in both).
    /// What goes into a composer (Edit, Reply, Insert as Draft) goes into the one of the place it is found in.
    public func perform(_ action: MessageAction, on messageID: String, from source: MessageSource = .chat) async {
        guard !isLocked else { return }
        let thread = conversation.thread
        let paneOpen = thread.roomID != nil && thread.roomID == conversation.roomID
        let inChat = conversation.message(messageID)
        let inThread = paneOpen ? thread.message(messageID) : nil
        let inPane: Bool
        let message: TimelineMessage
        switch (source, inChat, inThread) {
        case let (.thread, _, found?), let (.chat, nil, found?):
            message = found
            inPane = true
        case let (_, found?, _):
            message = found
            inPane = false
        default:
            return
        }
        let composer = inPane ? thread.composer : conversation.composer
        let available = conversation.availableActions(for: message)
        if let greyed = available.unavailable.first(where: { $0.action == action }) {
            onToast(greyed.reason)
            return
        }
        guard available.actions.contains(action) else { return }
        switch action {
        case .reply:
            composer.startReply(to: message.quoted)
        case .replyInThread:
            // A reply in the pane is in its thread already: the pane's composer writes there.
            if !inPane { conversation.openThread(messageID) }
        case .edit:
            composer.startEditing(message)
        case .forward:
            request = .forward(messageID: messageID)
        case .copy:
            copy(message, withTime: preferences.copyWithTimestamps)
        case .copyWithTimestamp:
            copy(message, withTime: true)
        case .insertAsDraft:
            composer.insertAsDraft(message.rich)
        case .bookmark, .removeBookmark:
            await setBookmark(messageID, on: action == .bookmark)
        case .react:
            request = .reactionPicker(messageID: messageID)
        case .unsend:
            request = .confirm(.unsend, messageID: messageID,
                               prompt: String(localized: "Unsend this message? It’s removed for everyone in the chat."))
        case .deleteForMe:
            let prompt = conversation.features.deleteReachesPhone
                ? String(localized: "Delete this message from this Mac and your phone?")
                : String(localized: "Delete this message from this Mac?")
            request = .confirm(.deleteForMe, messageID: messageID, prompt: prompt)
        case .openFirstLink:
            if let url = MessageActions.firstLink(in: message.rich) { openURL(url) }
        case .showHistory:
            request = .history(messageID: messageID, source: inPane ? .thread : .chat)
        case .markUnread:
            await conversation.markUnread(from: messageID)
        case .markAsPlayed:
            await conversation.markMediaPlayed(eventID: messageID, roomID: message.roomID)
        case .replyPrivately:
            await conversation.replyPrivately(to: messageID)
        }
    }

    /// Copies a scrubbed JSON summary (`event_id`, `room_id`, `network`, `type`, `ts`, `status`, `status_reason`,
    /// `has_media`, `is_redacted`) of `messageID` to the clipboard and announces `"Message details copied"`.
    public func copyMessageDetails(_ messageID: String, from source: MessageSource = .chat) {
        guard !isLocked else { return }
        guard let message = conversation.message(messageID, from: source) else { return }
        let roomID = message.roomID.isEmpty ? (conversation.roomID ?? "") : message.roomID
        let network = conversation.activeReplyNetwork ?? conversation.network
        let type: String = switch message.kind {
        case .poll: "org.matrix.msc3381.poll.start"
        case .sticker: "m.sticker"
        default: "m.room.message"
        }
        let status: String = switch message.statusLine {
        case .queued: "queued"
        case .waiting, .noAccount: "waiting"
        case .sending: "pending"
        case .failed, .mayHaveBeenSent, .notSent: "failed"
        case .sent, .delivered, .seen, nil: "sent"
        }
        let rawReason: String = switch message.statusLine {
        case let .failed(reason): reason
        case .mayHaveBeenSent: StatusLine.mayHaveBeenSentReason
        case .notSent(.appClosed): StatusLine.notSentReason
        case .notSent(.notConnected): StatusLine.notConnectedReason
        case .noAccount: StatusLine.noAccountReason
        default: ""
        }
        let diagnostic = MessageDiagnostic(
            eventID: message.id,
            roomID: roomID,
            network: network,
            type: type,
            ts: message.ts,
            status: status,
            statusReason: StderrExportFilter.scrubPath(rawReason),
            hasMedia: message.kind.isMedia || !message.mediaPath.isEmpty,
            isRedacted: message.kind == .deleted
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        guard let data = try? encoder.encode(diagnostic),
              let json = String(data: data, encoding: .utf8) else { return }
        pasteboard.setString(json)
        onToast(String(localized: "Message details copied"))
    }

    /// Opens the Report a Problem sheet pre-filled with `contextRoomID` and `contextEventID`.
    public func reportProblem(for messageID: String? = nil, from source: MessageSource = .chat) {
        guard !isLocked else { return }
        if let messageID, let message = conversation.message(messageID, from: source) {
            let room = message.roomID.isEmpty ? conversation.roomID : message.roomID
            request = .reportProblem(roomID: room, eventID: message.id)
        } else {
            request = .reportProblem(roomID: conversation.roomID, eventID: messageID)
        }
    }

    /// "Don't Send" on a message waiting for its network: takes it back as Undo does (message.undo), and what was
    /// typed goes back into the composer of the place it was acted on. Only a message of mine that waits.
    public func dontSend(_ messageID: String, from source: MessageSource = .chat) async {
        guard !isLocked else { return }
        guard let message = conversation.message(messageID, from: source), message.mine,
              message.statusLine?.isWaiting == true else { return }
        let inPane = conversation.thread.roomID == conversation.roomID && conversation.thread.message(messageID) != nil
            && (source == .thread || conversation.message(messageID) == nil)
        let composer = inPane ? conversation.thread.composer : conversation.composer
        guard await composer.dontSend(messageID) else {
            onToast(String(localized: "Couldn’t take the message back. Try again."))
            return
        }
    }

    /// The person said yes to the question asked (`request` is `.confirm`): it is done now.
    public func confirm() async {
        guard !isLocked else {
            request = nil
            return
        }
        if case let .confirmDeleteMany(messageIDs, _)? = request {
            request = nil
            for id in messageIDs { await deleteForMe(id, refreshing: false) }
            endSelection(containing: messageIDs)
            conversation.refresh()
            return
        }
        guard case let .confirm(action, messageID, _)? = request else { return }
        request = nil
        switch action {
        case .unsend: await unsend(messageID)
        case .deleteForMe: await deleteForMe(messageID)
        default: break
        }
    }

    /// The person said no, or closed the picker.
    public func dismissRequest() {
        request = nil
    }

    // MARK: - Keys and commands

    /// ⌘⇧F: the forward picker for the selected message, or a toast saying to select one.
    public func forwardSelected() {
        guard !isLocked else { return }
        if focus?.inPane == true, focus?.isMultiSelectingInPane(in: conversation.thread.messageIDs) == true {
            forwardSelectedMessages(from: .thread)
            return
        }
        if conversation.isMultiSelecting, focus?.inPane != true {
            forwardSelectedMessages()
            return
        }
        guard let selected = conversation.selectedMessage,
              conversation.availableActions(for: selected).actions.contains(.forward) else {
            onToast(String(localized: "Select a message to forward"))
            return
        }
        request = .forward(messageID: selected.id)
    }

    /// What ⌘C copies. Anything in the responder chain that can copy now (selected text in the composer, in a
    /// message's code block, in a sheet or Settings) copies with the system's Copy. Only when nothing can, and the
    /// keyboard is in the open chat or its thread pane, is the selected message there copied; anywhere else (the
    /// search panel, a sheet, another window) ⌘C copies no message.
    public static func copyChoice(responderCanCopy: Bool, place: CopyPlace, chatSelection: String?,
                                  paneSelection: String?) -> CopyChoice {
        if responderCanCopy { return .text }
        switch place {
        case .chat: return chatSelection.map { .message(id: $0, source: .chat) } ?? .nothing
        case .pane: return paneSelection.map { .message(id: $0, source: .thread) } ?? .nothing
        case .elsewhere: return .nothing
        }
    }

    /// ⌘C (`copyChoice`): copies the selected message as the menu's Copy copies it (with its time when Settings says
    /// so), when that is the choice and the message offers Copy. Returns what was done: for `.text` and `.nothing`
    /// the view sends the system's Copy.
    @discardableResult
    public func copySelected(responderCanCopy: Bool, inConversation: Bool, focus: MessageFocus) async -> CopyChoice {
        guard !isLocked else { return .nothing }
        let choice = Self.copyChoice(responderCanCopy: responderCanCopy, place: focus.copyPlace(inConversation: inConversation),
                                     chatSelection: conversation.selectedMessageID, paneSelection: focus.paneSelection)
        // Several selected together (Shift+↑ / Shift+↓): ⌘C copies all of them, as the bar's Copy does.
        if case .message(_, .chat) = choice, conversation.isMultiSelecting {
            copySelectedMessages()
            return choice
        }
        if case .message(_, .thread) = choice, selectedMessageIDs(from: .thread).count > 1 {
            copySelectedMessages(from: .thread)
            return choice
        }
        guard case let .message(id, source) = choice, let message = conversation.message(id, from: source),
              conversation.availableActions(for: message).actions.contains(.copy) else {
            return choice == .text ? .text : .nothing
        }
        await perform(.copy, on: id, from: source)
        return choice
    }

    /// ⌘⇧L and "Send later": the Send Later picker, when the composer has text that can be scheduled.
    public func requestSendLater() {
        guard !isLocked else { return }
        guard conversation.composer.canSchedule else { return }
        request = .sendLater
    }

    /// "Create quick reply from draft": asks for a title for the composer's text.
    public func requestQuickReplyFromDraft() {
        guard !isLocked else { return }
        guard canCreateQuickReply else { return }
        request = .quickReplyTitle
    }

    /// There is a draft to make a quick reply of, and somewhere to keep it.
    public var canCreateQuickReply: Bool {
        quickReplies != nil && !conversation.composer.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    /// Saves the composer's text as a quick reply called `title`. False, with a toast saying why, when it can't be.
    @discardableResult
    public func createQuickReply(title: String) -> Bool {
        guard !isLocked else { return false }
        guard let quickReplies else { return false }
        do {
            try quickReplies.add(title: title, text: conversation.composer.text)
        } catch let error as QuickReplyError {
            onToast(Self.text(for: error))
            return false
        } catch {
            return false
        }
        if request == .quickReplyTitle { request = nil }
        return true
    }

    // MARK: - Several messages at once

    /// The thread pane's selection (`MessageFocus.paneSelection`), for Copy, Forward and Delete on the pane's
    /// messages. Set where the pane and its actions are made; without it only the chat's selection is acted on.
    public weak var focus: MessageFocus? {
        didSet {
            // The pane's selection goes with its thread: closing it, changing chat or opening another ends it.
            conversation.thread.onLeave = { [weak focus] in focus?.paneSelection = nil }
        }
    }

    /// The messages selected together in the chat or in the thread pane, oldest first.
    public func selectedMessageIDs(from source: MessageSource = .chat) -> [String] {
        switch source {
        case .chat: conversation.selectedMessageIDs
        case .thread: focus?.paneSelectedIDs(in: conversation.thread.messageIDs) ?? []
        }
    }

    /// The selected messages that offer `action`.
    public func selectedMessageIDs(offering action: MessageAction, from source: MessageSource = .chat) -> [String] {
        selectedMessageIDs(from: source).filter { id in
            conversation.message(id, from: source).map { conversation.availableActions(for: $0).actions.contains(action) }
                ?? false
        }
    }

    /// When only some of the `total` selected messages can be acted on: "3 of 5", with what to tell the person
    /// about the rest. Nil when all of them can (or none were selected).
    static func mixedNote(eligible: Int, total: Int, cannot: String) -> String? {
        guard eligible < total else { return nil }
        let rest = total - eligible
        return rest == 1 ? String(localized: "1 can’t be \(cannot).") : String(localized: "\(rest) can’t be \(cannot).")
    }

    /// The question Delete asks for `eligible` of `total` selected messages: the same count as the bar's, and plain
    /// about the ones that can't go.
    public static func deletePrompt(eligible: Int, total: Int, reachesPhone: Bool) -> String {
        let place = reachesPhone ? String(localized: "this Mac and your phone") : String(localized: "this Mac")
        let base: String
        if eligible == 1, total == 1 {
            base = String(localized: "Delete this message from \(place)?")
        } else if eligible == total {
            base = String(localized: "Delete \(eligible) messages from \(place)?")
        } else {
            base = String(localized: "Delete \(eligible) of \(total) messages from \(place)?")
        }
        guard let note = mixedNote(eligible: eligible, total: total, cannot: String(localized: "deleted")) else { return base }
        return "\(base) \(note)"
    }

    /// Copy on the bar: every selected message's text, a line each in the chat's order (with each one's time when
    /// Settings says Copy with timestamps). Messages without text (a picture, a deleted one) leave no line.
    @discardableResult
    public func copySelectedMessages(from source: MessageSource = .chat) -> Bool {
        guard !isLocked else { return false }
        let withTime = preferences.copyWithTimestamps
        let lines = selectedMessageIDs(offering: .copy, from: source)
            .compactMap { conversation.message($0, from: source) }
            .filter { !$0.rich.text.isEmpty }
            .map { text(of: $0, withTime: withTime) }
        guard !lines.isEmpty else {
            onToast(String(localized: "There’s no text to copy in the selected messages"))
            return false
        }
        pasteboard.setString(lines.joined(separator: "\n"))
        onToast(lines.count == 1 ? String(localized: "Copied 1 message") : String(localized: "Copied \(lines.count) messages"))
        return true
    }

    /// Forward on the bar: the forward picker for the selected messages that can be forwarded. When only some can,
    /// a toast says how many and why.
    public func forwardSelectedMessages(from source: MessageSource = .chat) {
        guard !isLocked else { return }
        let total = selectedMessageIDs(from: source).count
        let ids = selectedMessageIDs(offering: .forward, from: source)
        guard !ids.isEmpty else {
            onToast(String(localized: "Select messages that can be forwarded"))
            return
        }
        if let note = Self.mixedNote(eligible: ids.count, total: total, cannot: String(localized: "forwarded")) {
            onToast(String(localized: "Forwarding \(ids.count) of \(total) messages. \(note)"))
        }
        request = ids.count == 1 ? .forward(messageID: ids[0]) : .forwardMany(messageIDs: ids)
    }

    /// Delete on the bar: asks first, for the selected messages that can be deleted for me, and says so when that
    /// is fewer than the bar's count.
    public func requestDeleteSelectedMessages(from source: MessageSource = .chat) {
        guard !isLocked else { return }
        let total = selectedMessageIDs(from: source).count
        let ids = selectedMessageIDs(offering: .deleteForMe, from: source)
        guard !ids.isEmpty else {
            onToast(String(localized: "Select messages that can be deleted"))
            return
        }
        let prompt = Self.deletePrompt(eligible: ids.count, total: total,
                                       reachesPhone: conversation.features.deleteReachesPhone)
        request = ids.count == 1 ? .confirm(.deleteForMe, messageID: ids[0], prompt: prompt)
            : .confirmDeleteMany(messageIDs: ids, prompt: prompt)
    }

    /// The several messages `ids` were forwarded or deleted: whichever selection held them ends.
    private func endSelection(containing ids: [String]) {
        let wanted = Set(ids)
        if !wanted.isDisjoint(with: conversation.selectedMessageIDs) { conversation.deselectMessage() }
        if let focus, !wanted.isDisjoint(with: focus.paneSelectedIDs(in: conversation.thread.messageIDs)) {
            focus.paneSelection = nil
        }
    }

    /// Sends a copy of each message, oldest first, to each chat. The toast says how many chats got all of them, and
    /// names the chats that didn't (the engine said no, or did not answer: the copies may have gone).
    public func forward(_ messageIDs: [String], to roomIDs: [String]) async {
        guard !isLocked else { return }
        var unique: [String] = []
        for id in roomIDs where !unique.contains(id) { unique.append(id) }
        guard !unique.isEmpty, !messageIDs.isEmpty else { return }
        if case .forwardMany? = request { request = nil }
        var failedIDs: [String] = []
        var unansweredIDs: [String] = []
        for id in messageIDs {
            let outcome = await sendForward(id, to: unique)
            for room in outcome.failedIDs where !failedIDs.contains(room) { failedIDs.append(room) }
            for room in outcome.unansweredIDs where !unansweredIDs.contains(room) { unansweredIDs.append(room) }
        }
        let failed = await chatNames(failedIDs)
        let unanswered = await chatNames(unansweredIDs)
        if !failed.isEmpty || !unanswered.isEmpty {
            let some = ListFormatter.localizedString(byJoining: failed + unanswered)
            onToast(String(localized: "Couldn’t forward everything to \(some). Check before forwarding again."))
        } else {
            let reached = unique.count
            onToast(reached == 1
                ? String(localized: "Forwarded \(messageIDs.count) messages to 1 chat")
                : String(localized: "Forwarded \(messageIDs.count) messages to \(reached) chats"))
        }
        endSelection(containing: messageIDs)
    }

    // MARK: - Forward, polls, history

    /// Sends a copy of the message to each chat (at most `ForwardParams.maxRooms` a call). Returns how many got one,
    /// the names of those that didn't, and the names of those the engine didn't answer for (the call timed out or the
    /// connection ended: the copies may have gone, so they are never called failed), and says so in a toast.
    @discardableResult
    public func forward(_ messageID: String, to roomIDs: [String]) async
        -> (sent: Int, failed: [String], unanswered: [String]) {
        guard !isLocked else { return (0, [], []) }
        var unique: [String] = []
        for id in roomIDs where !unique.contains(id) { unique.append(id) }
        guard !unique.isEmpty else { return (0, [], []) }
        if request == .forward(messageID: messageID) { request = nil }
        let (sent, failedIDs, unansweredIDs) = await sendForward(messageID, to: unique)
        let failed = await chatNames(failedIDs)
        let unanswered = await chatNames(unansweredIDs)
        let mayHaveGone = ListFormatter.localizedString(byJoining: unanswered)
        if !failed.isEmpty, !unanswered.isEmpty {
            let couldNot = ListFormatter.localizedString(byJoining: failed)
            onToast(String(localized: "Couldn’t forward to \(couldNot). The message may have been forwarded to \(mayHaveGone): check before forwarding it again."))
        } else if !unanswered.isEmpty {
            onToast(String(localized: "Vitruvian Courier’s engine did not answer. The message may have been forwarded to \(mayHaveGone): check before forwarding it again."))
        } else if !failed.isEmpty {
            onToast(String(localized: "Couldn’t forward to \(ListFormatter.localizedString(byJoining: failed))"))
        } else if sent == 1 {
            onToast(String(localized: "Forwarded to 1 chat"))
        } else {
            onToast(String(localized: "Forwarded to \(sent) chats"))
        }
        return (sent, failed, unanswered)
    }

    /// The engine's forward of one message to these chats (already without repeats), in chunks it accepts: how many
    /// got a copy, the chats that didn't, and those it didn't answer for.
    private func sendForward(_ messageID: String, to unique: [String]) async
        -> (sent: Int, failedIDs: [String], unansweredIDs: [String]) {
        var sent = 0
        var failedIDs: [String] = []
        var unansweredIDs: [String] = []
        if let client = appModel.client {
            for chunk in unique.chunked(ForwardParams.maxRooms) {
                do {
                    let result: ForwardResult = try await client.call(
                        "message.forward", ForwardParams(eventID: messageID, roomIDs: chunk), timeout: forwardTimeout)
                    sent += result.sent.count
                    failedIDs += result.failed.map(\.roomID)
                } catch let error as EngineError where error.mayHaveBeenHandled {
                    unansweredIDs += chunk
                } catch {
                    failedIDs += chunk
                }
            }
        } else {
            failedIDs = unique
        }
        return (sent, failedIDs, unansweredIDs)
    }

    /// Votes in a poll with these options ([] takes my vote back). The chat is read again for the tally.
    public func vote(_ pollID: String, options: [String]) async {
        guard !isLocked else { return }
        await call(fallback: String(localized: "Your vote wasn’t counted. Try again.")) { client in
            let _: Sent = try await client.call("poll.vote", VoteParams(eventID: pollID, optionIDs: options))
        }
        conversation.refresh()
    }

    /// A message's versions, first as sent and then each edit that changed it, oldest first (a silent edit with the same
    /// words and formatting, such as a link preview added, is left out); [] (and a toast) when they can't be read.
    public func history(of messageID: String) async -> [Version] {
        guard !isLocked, let client = appModel.client else { return [] }
        do {
            let result: HistoryResult = try await client.call("message.history", EventParams(eventID: messageID))
            return EditHistory.visibleVersions(result.versions)
        } catch {
            onToast(EngineErrorText.text(for: error, fallback: String(localized: "That didn’t work. Try again.")))
            return []
        }
    }

    /// Sends a new poll to the open chat. False when it wasn't: the chat has no polls (the toast says why), the
    /// draft has problems (the window shows them), or the engine refused it (a toast).
    @discardableResult
    public func createPoll(_ draft: PollDraft) async -> Bool {
        guard !isLocked else { return false }
        // A merged chat's poll goes to the room it replies in, not to its merge ID.
        guard let room = conversation.activeReplyRoomID ?? conversation.roomID else { return false }
        guard let polls = conversation.features.poll else {
            if let reason = conversation.features.pollsUnavailableReason(network: conversation.network) {
                onToast(reason)
            }
            return false
        }
        guard draft.problems(in: polls).isEmpty else { return false }
        var sent = false
        await call(fallback: String(localized: "The poll couldn’t be sent.")) { client in
            let params = PollParams(roomID: room, question: draft.sendableQuestion, options: draft.sendableOptions,
                                    multiple: draft.multiple)
            let _: Sent = try await client.call("poll.create", params)
            sent = true
        }
        conversation.refresh()
        return sent
    }

    // MARK: - Doing it

    private func copy(_ message: TimelineMessage, withTime: Bool) {
        pasteboard.setString(text(of: message, withTime: withTime))
    }

    /// What Copy writes for `message`: its text, or with the time `[time] name: text`.
    private func text(of message: TimelineMessage, withTime: Bool) -> String {
        let text = message.rich.text
        guard withTime else { return text }
        let time = formatTime(Date(timeIntervalSince1970: Double(message.ts) / 1000))
        // Named as the timeline names them: me as "You", anyone else by name (or, with none, their ID).
        let name = message.mine ? String(localized: "You") : message.senderName.isEmpty ? message.sender : message.senderName
        return "[\(time)] \(name): \(text)"
    }

    private func setBookmark(_ messageID: String, on: Bool) async {
        await call(fallback: String(localized: "That didn’t work. Try again.")) { client in
            let _: Empty = try await client.call("message.setBookmarked", BookmarkParams(eventID: messageID, on: on))
        }
        conversation.refresh()
    }

    private func unsend(_ messageID: String) async {
        guard let room = conversation.roomID else { return }
        let network = conversation.network
        await call(fallback: Self.couldntUnsend(network)) { client in
            let sent: Sent = try await client.call("message.unsend", EventParams(eventID: messageID))
            // The engine took it; the network may still say no.
            if self.pendingUnsends.count > 100 { self.pendingUnsends = [:] }
            self.pendingUnsends[sent.eventID] = network
            self.checkUnsend(sent.eventID, in: room)
        }
        conversation.refresh()
    }

    private func deleteForMe(_ messageID: String, refreshing: Bool = true) async {
        await call(fallback: String(localized: "That didn’t work. Try again.")) { client in
            let _: Empty = try await client.call("message.deleteForMe", EventParams(eventID: messageID))
        }
        if refreshing { conversation.refresh() }
    }

    /// Calls the engine; a refusal is a toast in Vitruvian Courier's words (`fallback` for a code it has none for).
    private func call(fallback: String, _ body: (EngineClient) async throws -> Void) async {
        guard let client = appModel.client else {
            onToast(EngineErrorText.text(for: EngineError.notConnected, fallback: fallback))
            return
        }
        do {
            try await body(client)
        } catch {
            onToast(EngineErrorText.text(for: error, fallback: fallback))
        }
    }

    /// The chats' names, by their rows; "a chat" for one the engine doesn't have.
    private func chatNames(_ ids: [String]) async -> [String] {
        guard !ids.isEmpty else { return [] }
        var names: [String: String] = [:]
        if let client = appModel.client,
           let result: InboxResult = try? await client.call("inbox.list", InboxListParams(roomIDs: ids)) {
            for row in result.rooms where !row.name.isEmpty { names[row.roomID] = row.name }
        }
        return ids.map { names[$0] ?? String(localized: "a chat") }
    }

    // MARK: - Refusals that come later

    private func handle(_ change: Change) {
        guard case let .status(room, eventID) = change else { return }
        if pendingUnsends[eventID] != nil { checkUnsend(eventID, in: room) }
        if room == conversation.roomID {
            if changedStatuses.count > 500 { changedStatuses = [] }
            changedStatuses.insert(eventID)
        }
    }

    /// Reads an unsend's redaction: refused by the network, it is told (once); sent, it is done; still pending, it
    /// waits for its next status change.
    private func checkUnsend(_ redactionID: String, in room: String) {
        guard let client = appModel.client else { return }
        Task { [weak self] in
            let page: EventsPage? = try? await client.call(
                "room.events", RoomEventsParams(roomID: room, around: redactionID, limit: 1))
            guard let self, let event = page?.events.first(where: { $0.eventID == redactionID }) else { return }
            switch event.status {
            case .failed:
                guard let network = self.pendingUnsends.removeValue(forKey: redactionID) else { return }
                self.onToast(Self.couldntUnsend(network))
            case .sent:
                self.pendingUnsends[redactionID] = nil
            default:
                break
            }
        }
    }

    /// The open chat's timeline, or its thread pane's, as just read: an edit of mine that is now refused, after a
    /// status change the engine reported, is told once.
    private func timelineChanged(_ items: [TimelineItem]) {
        guard !changedStatuses.isEmpty else { return }
        for case let .message(message) in items {
            guard let edit = message.failedEditID, changedStatuses.contains(edit) else { continue }
            changedStatuses.remove(edit)
            guard toldEdits.insert(edit).inserted else { continue }
            onToast(Self.couldntEdit(conversation.network))
        }
    }

    // MARK: - Words

    static func couldntUnsend(_ network: String) -> String {
        guard let name = NetworkNames.displayName(of: network) else {
            return String(localized: "Couldn’t unsend: the network said no.")
        }
        return String(localized: "Couldn’t unsend: \(name) said no.")
    }

    static func couldntEdit(_ network: String) -> String {
        guard let name = NetworkNames.displayName(of: network) else {
            return String(localized: "Couldn’t edit: the network said no.")
        }
        return String(localized: "Couldn’t edit: \(name) said no.")
    }

    public static func text(for error: QuickReplyError) -> String {
        switch error {
        case .full: String(localized: "You have as many quick replies as Vitruvian Courier keeps. Delete one to add another.")
        case .emptyTitle: String(localized: "Give the quick reply a title.")
        case .titleTooLong: String(localized: "Titles can be up to \(QuickReplies.maxTitle) characters.")
        case .emptyText: String(localized: "Type the quick reply’s text first.")
        case .textTooLong: String(localized: "That’s too long for a quick reply.")
        case .duplicateTitle: String(localized: "A quick reply already has that title.")
        case .notFound: String(localized: "That didn’t work. Try again.")
        }
    }
}
