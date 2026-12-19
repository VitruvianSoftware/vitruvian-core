// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import SwiftUI

/// What a message row can ask for. The conversation (or the thread pane) gives each its call; a preview gives none.
struct MessageActions {
    var select: (String) -> Void = { _ in }
    /// A click on the selected message again: nothing is selected.
    var deselect: () -> Void = {}
    var reply: (String) -> Void = { _ in }
    var react: (String, String) -> Void = { _, _ in }
    /// Takes back a reaction of mine, by its own event id.
    var unreact: (String) -> Void = { _ in }
    /// The full reaction picker is open for this message: its row keeps the action bar up meanwhile.
    var isPickingReaction: (String) -> Bool = { _ in false }
    var retry: (String) -> Void = { _ in }
    var discard: (String) -> Void = { _ in }
    /// Don't Send, on a message waiting for its network: takes it back, as Undo does. Nil where nothing can (a
    /// preview), and the line then has no button.
    var dontSend: ((String) -> Void)?
    /// The help on "Waiting to send": when it goes, naming the chat's network.
    var waitingHelp: () -> String = { StatusLine.waitingHelp(network: "") }
    /// The message's menu, in its sections (`MessageMenu`).
    var menu: (TimelineMessage) -> [[MessageMenuItem]] = { _ in [] }
    /// A menu item chosen, for the message.
    var perform: (MessageMenuItem.Command, String) -> Void = { _, _ in }
    var hotkeys: HotkeyRegistry? = nil
    var hotkeyDispatcher: HotkeyDispatcher? = nil
    /// A held ("Queued") message clicked: undoes it, when the preference says so.
    var undoHeld: ((String) -> Void)?
    /// A poll's options chosen ([] takes my vote back).
    var vote: (String, [String]) -> Void = { _, _ in }
    /// A thread's root: its replies, in the pane. Nil in the pane itself, which shows them already.
    var openThread: ((String) -> Void)?
    /// The note for a timer-change message, in Vitruvian Courier's words.
    var timerNote: (TimelineMessage) -> String? = { _ in nil }
    /// Who to name beside a call note: the caller, in a group; nil in a one-to-one chat.
    var callCaller: (TimelineMessage) -> String? = { _ in nil }
    /// "Disappears in …", for a message whose timer runs.
    var disappearsIn: (TimelineMessage) -> String? = { _ in nil }
    /// The chat's disappearing-timer choices and how to set one, for "Change Setting" on a timer note.
    var timerChoices: () -> [DisappearingChoice] = { [] }
    var setTimer: (DisappearingChoice) -> Void = { _ in }
    /// A double click, as Settings ▸ Messages says.
    var doubleClick: (String) -> Void = { _ in }
    /// A double click shows the message's menu, beside it.
    var doubleClickShowsMenu = false
    /// In a merged chat, the network id of the message's underlying room; nil in a single-room chat.
    var messageNetwork: (TimelineMessage) -> String? = { _ in nil }
    /// Hovering a sender's avatar or name in a message row (`hovering, message`).
    var hoverSender: (Bool, TimelineMessage) -> Void = { _, _ in }
    /// Reference time for future date detection in message text.
    var now: () -> Date = Date.init
    /// Local calendar bridge used when clicking a detected date in a message bubble.
    var calendarBridge: CalendarBridge? = nil
    /// Opens an image or gallery tile in the in-app lightbox instead of an external app.
    var openLightbox: (String) -> Void = { _ in }
    /// Opens an unopened view-once message in `ViewOnceSheet`.
    var openViewOnce: (TimelineMessage) -> Void = { _ in }
    /// Shared voice-note & audio player model.
    var audioPlayer: AudioPlayerModel? = nil
    /// Shared voice-note transcript cache & auto-transcribe queue.
    var voiceNoteTranscripts: VoiceNoteTranscriptStore? = nil
    /// Copies plain text (such as a voice-note transcript) to the clipboard.
    var copyPlainText: (String) -> Void = { text in
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
    /// Reads a voice-note transcript aloud (`"<Sender> says: <transcript>"` or `"You said: <transcript>"`).
    var readAloudTranscript: (TimelineMessage, String) -> Void = { _, _ in }
    /// Title of the chat a message belongs to, for `VoiceNoteView` and `GlobalAudioPlayerBar`.
    var chatTitle: (TimelineMessage) -> String = { _ in "" }
    /// Consecutive voice-note queue starting at the given message ID in the same chat.
    var voiceNoteQueue: (String) -> [AudioPlayerModel.Track] = { _ in [] }
    /// Whether external media embeds load automatically without click-to-load consent.
    var loadExternalEmbedsAutomatically = false
    /// Whether link cards may fetch their picture and title (`ComposerPreferences.showLinkPreviews`).
    var showLinkPreviews = true
    /// Where link cards get the page's picture when the chat network's preview came without one; nil asks for nothing.
    var linkPreviewImages: LinkPreviewImages? = nil
    /// Preferred time format (`ComposerPreferences.timeFormat`).
    var timeFormat: TimeFormatPreference = .system
    /// Whether message timestamps are shown in the timeline header (`ComposerPreferences.showMessageTimestamps`).
    var showMessageTimestamps = true
    /// Shows a message's menu from a button (the hover pill's and the action bar's More); a test replaces it to see what
    /// was shown without opening a real menu.
    var presentMenu: @MainActor (NSMenu, NSView?) -> Void = { MessageContextMenuBuilder.popUp($0, relativeTo: $1) }
    /// Shared composer preferences instance to avoid per-row `UserDefaults` allocation in `FileAttachmentChip`.
    var composerPreferences: ComposerPreferences? = nil
    /// Optional appearance preferences for theme bubble colours, font scaling, and name/avatar redaction.
    var appearance: AppearancePreferences? = nil
    /// Per-message inline translation disposition (`MessageTranslationRowView`).
    var translation: (String) -> (targetLanguage: String, disposition: AIProviderDisposition)? = { _ in nil }
    var isTranslating: (String) -> Bool = { _ in false }
    var translationProvenance: (String) -> String? = { _ in nil }
    var retryTranslation: ((String) -> Void)? = nil
    var openAISettings: (() -> Void)? = nil
    /// Dismisses an inline translation row for a message ID.
    var dismissTranslation: (String) -> Void = { _ in }
    /// "Summarize" on a link card and the panel under it (`ArticleSummaryModel`); nothing offered by default.
    var articleSummary = ArticleSummaryControls()
    /// Pops a video message out into the floating Picture-in-Picture window.
    var popOutPiP: @MainActor (TimelineMessage) -> Void = { message in
        PictureInPictureController.shared.show(
            PiPVideoItem(
                messageID: message.id,
                roomID: message.roomID,
                mediaPath: message.mediaPath,
                thumbnailPath: message.thumbnailPath,
                blurhash: message.blurhash,
                title: message.fileName.isEmpty ? message.senderName : message.fileName,
                width: message.width,
                height: message.height,
                durationMS: message.durationMS
            )
        )
    }
}

/// What the message rows show that is no model's: which messages have their edits open below them, the versions
/// read for them, and whose spoilers were clicked. One per timeline (the chat's, the thread pane's).
@MainActor
final class MessageUI: ObservableObject {
    @Published var historyOpen: Set<String> = []
    @Published var versions: [String: [Version]] = [:]
    @Published var revealed: Set<String> = []
    @Published var loadedEmbeds: Set<String> = []
    /// Reads a message's versions (message.history).
    var history: (String) async -> [Version] = { _ in [] }
    private var reading: Set<String> = []

    /// Opens or closes a message's edits below it, reading them the first time.
    func toggleHistory(_ id: String) {
        if historyOpen.contains(id) {
            historyOpen.remove(id)
        } else {
            historyOpen.insert(id)
            loadHistory(id)
        }
    }

    func showHistory(_ id: String) {
        historyOpen.insert(id)
        loadHistory(id)
    }

    /// Reads the versions once (again after an edit adds one: see `forget`).
    func loadHistory(_ id: String) {
        guard versions[id] == nil, reading.insert(id).inserted else { return }
        Task {
            let read = await history(id)
            reading.remove(id)
            if !read.isEmpty { versions[id] = read }
        }
    }

    /// A message edited again: its versions are read anew.
    func forget(_ id: String) {
        versions[id] = nil
    }

    func revealedBinding(_ id: String) -> Binding<Bool> {
        Binding(get: { self.revealed.contains(id) }, set: { if $0 { self.revealed.insert(id) } else { self.revealed.remove(id) } })
    }
}

/// One row of the timeline: a day, the "New" divider, a timer-change note or a message.
struct TimelineItemView: View {
    let item: TimelineItem
    let isSelected: Bool
    /// One of several messages selected together (Shift+↑ / Shift+↓): tinted like the selected one, with no action
    /// bar of its own.
    var isInSelection = false
    /// The message a search result opened the chat at.
    var isHighlighted = false
    let showsSent: Bool
    let actions: MessageActions
    @ObservedObject var ui: MessageUI

    var body: some View {
        let _ = ScrollPerfCounters.rowBody()
        switch item {
        case let .dateSeparator(day):
            DaySeparator(day: day)
        case .newDivider:
            NewDivider(appearance: actions.appearance)
        case let .membershipRun(_, _, summary):
            MembershipRunRow(summary: summary, isSelected: isSelected)
        case let .message(message):
            if message.timerChange != nil {
                TimerNoteRow(message: message, isSelected: isSelected || isInSelection, actions: actions)
            } else if let call = message.call {
                CallNoteRow(message: message, call: call, isSelected: isSelected || isInSelection, actions: actions)
            } else {
                MessageRowView(message: message, isSelected: isSelected, isInSelection: isInSelection,
                               isHighlighted: isHighlighted, showsSent: showsSent, actions: actions, ui: ui)
            }
        }
    }
}

extension View {
    /// `onGeometryChange` for a row of a stack, read off a clear background of the same frame. Put straight on the
    /// stack's child, `onGeometryChange` hides the row's own `.zIndex` (set inside MessageRowView) from the stack, so
    /// a raised row's reaction card was drawn under the next message (seen on macOS 27.3). `.id` and `.popover` don't.
    /// MessageActionBarSnapshotTests' testAReactionCardReachingOverTheNextMessageIsDrawnAboveIt checks it.
    func onRowGeometryChange(of frame: @escaping @Sendable (GeometryProxy) -> CGRect,
                             action: @escaping (CGRect) -> Void) -> some View {
        background { Color.clear.onGeometryChange(for: CGRect.self, of: frame, action: action) }
    }
}

private struct DaySeparator: View {
    let day: Date

    var body: some View {
        Text(label)
            .font(.caption.weight(.medium))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 10)
            .padding(.vertical, 3)
            .background(Capsule().fill(.quaternary))
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
            .accessibilityAddTraits(.isHeader)
    }

    private var label: String { DayLabel.text(day: day, now: Date()) }
}

private struct NewDivider: View {
    var appearance: AppearancePreferences? = nil
    @Environment(\.appearancePreferences) private var appearanceEnv
    @Environment(\.themeRoomID) private var themeRoomID
    @Environment(\.themeAccentColor) private var envThemeAccent

    private var themeAccent: Color {
        if let resolved = appearance ?? appearanceEnv,
           let color = Color(hex: resolved.effectiveTheme(for: themeRoomID).accentColorHex) {
            return color
        }
        return envThemeAccent
    }

    var body: some View {
        HStack(spacing: 8) {
            line
            Text(String(localized: "New"))
                .font(.caption.weight(.semibold))
                .foregroundStyle(themeAccent)
            line
        }
        .padding(.vertical, 8)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(String(localized: "New messages"))
    }

    private var line: some View {
        Rectangle().fill(themeAccent.opacity(0.5)).frame(height: 1)
    }
}

/// A collapsed run of membership changes (joins/leaves/renames/avatars) in the timeline, styled like the existing
/// timer and call notes: a centred, muted line across the timeline with no bubble and no Sent mark.
struct MembershipRunRow: View {
    let summary: String
    let isSelected: Bool
    @Environment(\.themeAccentColor) private var themeAccent

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "person.2")
                .accessibilityHidden(true)
            Text(verbatim: summary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .multilineTextAlignment(.center)
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(SelectionHighlightBackground(isOn: isSelected, accent: themeAccent))
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// The bridge's note that the chat's disappearing timer changed, in Vitruvian Courier's words, as a line across the timeline:
/// no bubble, no Sent mark. Its menu has Delete for Me, and "Change Setting" opens the timer's choices.
private struct TimerNoteRow: View {
    let message: TimelineMessage
    let isSelected: Bool
    let actions: MessageActions
    @Environment(\.themeAccentColor) private var themeAccent

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "timer")
            Text(actions.timerNote(message) ?? String(localized: "Disappearing messages changed"))
                .fixedSize(horizontal: false, vertical: true)
            let choices = actions.timerChoices()
            if !choices.isEmpty {
                Menu(ConversationModel.changeSettingTitle) {
                    DisappearingItems(choices: choices, set: actions.setTimer)
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
            }
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .multilineTextAlignment(.center)
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(SelectionHighlightBackground(isOn: isSelected, accent: themeAccent))
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .onTapGesture { actions.select(message.id) }
        .overlay { MessageContextMenuOverlay(message: message, actions: actions) }
        .accessibilityElement(children: .combine)
    }
}

/// A bridge's notice of a call, in Vitruvian Courier's words, as a line across the timeline like a timer note: it is something
/// that happened, not anyone's words, so no bubble and no Sent mark. In a group, the caller's name is beside it; a
/// one-to-one chat needs none. Its menu has Delete for Me.
private struct CallNoteRow: View {
    let message: TimelineMessage
    let call: CallNote
    let isSelected: Bool
    let actions: MessageActions
    @Environment(\.themeAccentColor) private var themeAccent

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: call.symbol)
                .accessibilityHidden(true)
            Text(verbatim: message.body)
                .fixedSize(horizontal: false, vertical: true)
            if let caller = actions.callCaller(message) {
                Text(verbatim: "·").foregroundStyle(.tertiary).accessibilityHidden(true)
                Text(verbatim: caller)
            }
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .multilineTextAlignment(.center)
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(SelectionHighlightBackground(isOn: isSelected, accent: themeAccent))
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .onTapGesture { actions.select(message.id) }
        .overlay { MessageContextMenuOverlay(message: message, actions: actions) }
        .accessibilityElement(children: .combine)
    }
}

/// Offers its one child no more width than `BubbleWidth` allows in the row it sits in: about 60% of the conversation.
/// A child that fills what it is offered (a link card) grows to exactly that; text stops where its lines end.
struct BubbleWidthCap: Layout {
    let hasAvatarColumn: Bool

    private func capped(_ proposal: ProposedViewSize) -> ProposedViewSize {
        guard let width = proposal.width, width.isFinite else { return proposal }
        let cap = BubbleWidth.maxWidth(offered: width, hasAvatarColumn: hasAvatarColumn)
        return ProposedViewSize(width: min(width, cap), height: proposal.height)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        subviews.first?.sizeThatFits(capped(proposal)) ?? .zero
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        subviews.first?.place(at: bounds.origin, anchor: .topLeading,
                              proposal: ProposedViewSize(width: bounds.width, height: nil))
    }
}

/// A message: the bubble with what it quotes, its reactions, its thread, and (for mine) how it went.
struct MessageRowView: View {
    let message: TimelineMessage
    let isSelected: Bool
    /// One of several selected together: tinted, with no action bar.
    var isInSelection = false
    /// Opened at from search: a tint that fades over the highlight's time.
    var isHighlighted = false
    let showsSent: Bool
    let actions: MessageActions
    @ObservedObject var ui: MessageUI
    @Environment(\.timelineTopExtension) private var timelineTopExtension
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.appearancePreferences) private var appearanceEnv
    @Environment(\.redactNamesAndPictures) private var redactEnv
    @Environment(\.themeAccentColor) private var envThemeAccent
    @Environment(\.reactionCardOverride) private var cardOverride
    @Environment(\.timelineCovered) private var timelineCovered
    /// Where the pointer is, for the action bar: it goes when the pointer leaves the message.
    @State private var pointer = ActionBarPointer()
    @State private var settling: Task<Void, Never>?
    @State private var barSize: CGSize = .zero
    @State private var hoverPillVisible = false
    @State private var isFadingOutHoverPill = false
    @State private var hoverFadeOutTask: Task<Void, Never>?
    @State private var isNativeMenuOpen = false
    /// The reaction chip under the pointer, and the one whose card is open (after a short rest on it).
    @State private var hoveredChip: String?
    @State private var cardChip: String?
    @State private var openCard: Task<Void, Never>?
    @State private var cardSize: CGSize = .zero
    /// A double click set to show the menu.
    @State private var showsMenu = false
    /// Where the row's own buttons and media are (`takesOwnClick`), in the row's coordinates: a click there is theirs.
    @State private var ownClickFrames: [CGRect] = []
    /// A link in the text was just opened; the row's last click, and whether the message was selected before it.
    /// Which of a link's two handlers runs first isn't fixed, so each looks for the other (`linkOpened`).
    @State private var linkOpenedAt: Date?
    @State private var lastRowClick: (at: Date, wasSelected: Bool)?
    /// Detected date clicked inside the message bubble, presenting `AddCalendarEventPopover`.
    @State private var activeDetectedDate: DetectedMessageDate?

    private static let avatarSize: CGFloat = 28
    /// Plain text and link cards stop at `BubbleWidth` (about 60% of the conversation, 640 to 960 pt) however wide the
    /// pane is (long lines are hard to read); code and pictures may use the whole row.
    /// The time and "Edited" on a bubble. On macOS `.caption` and `.caption2` are both 10 pt, so this is 11 pt.
    static let metaFont = Font.system(size: metaPointSize)
    static let metaPointSize: CGFloat = 11

    /// Whether the last line of `text` reads right to left: its first strong character decides, as it does for the
    /// paragraph when the text is laid out. Hebrew, Arabic and the other right-to-left scripts (including those
    /// outside the first Unicode plane) and the right-to-left marks count; letters of any other script and the
    /// left-to-right marks end the search the other way; digits, spaces and punctuation are skipped.
    static func endsRightToLeft(_ text: String) -> Bool {
        guard let line = text.split(separator: "\n", omittingEmptySubsequences: true).last else { return false }
        for scalar in line.unicodeScalars {
            switch scalar.value {
            case 0x200F, 0x061C, 0x202B, 0x202E, 0x2067: return true // RLM, ALM, RLE, RLO, RLI
            case 0x200E, 0x202A, 0x202D, 0x2066: return false // LRM, LRE, LRO, LRI
            case 0x0590 ... 0x08FF, 0xFB1D ... 0xFDFF, 0xFE70 ... 0xFEFF,
                 0x10800 ... 0x10FFF, 0x1E800 ... 0x1EFFF: return true
            default: if scalar.properties.isAlphabetic { return false }
            }
        }
        return false
    }

    /// What the text reserves for `words` drawn at `metaPointSize`: the text lays it out at 10 pt (RichTextView), so
    /// a few hair spaces make up the difference. Spaces inside `words` are made non-breaking and hair spaces are glued
    /// with word joiners so CoreText never wraps part of the reservation onto a new line while the text still fits.
    static func reservedMeta(_ words: String) -> String {
        let nonBreaking = words.replacingOccurrences(of: " ", with: "\u{00A0}")
        return nonBreaking + String(repeating: "\u{2060}\u{200A}", count: max(3, words.count / 2))
    }

    /// Whether this bubble holds only plain text, which is what the width cap is for.
    private var capsBubbleWidth: Bool {
        guard contentIsText, message.kind == .text || message.kind == .notice || message.kind == .emote,
              message.linkPreviews.isEmpty, ExternalEmbedDescriptor.first(in: message) == nil else { return false }
        return !RichTextLayout.blocks(of: message.rich).contains { $0.kind == .code }
    }

    /// Whether the message carries a link card (a page's picture, title and summary) that draws above its text. A link
    /// with an embed card (YouTube and the like) has that card instead, below the text.
    private var hasLinkCard: Bool {
        message.kind != .deleted && message.kind != .undecryptable
            && ExternalEmbedDescriptor.first(in: message) == nil
            && !ExternalEmbedDescriptor.cardPreviews(in: message).isEmpty
    }

    /// Where the hover pill sits up and down: on a text bubble's last line, at the middle of anything else (a picture,
    /// a video, a link card, a GIF, a file, code). Tall ones are centred whatever they hold (`MessageActionBarPlacement`).
    private var hoverPillLevel: MessageActionBarPlacement.Level {
        let isPlainText = contentIsText && (message.kind == .text || message.kind == .notice || message.kind == .emote)
            && message.linkPreviews.isEmpty && ExternalEmbedDescriptor.first(in: message) == nil
            && message.galleryItems.isEmpty
            && !RichTextLayout.blocks(of: message.rich).contains { $0.kind == .code }
        return isPlainText ? .lastLine : .centre
    }

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            if message.mine {
                Spacer(minLength: 60)
            } else if message.showsAvatarColumn {
                avatarColumn
            }
            VStack(alignment: message.mine ? .trailing : .leading, spacing: 3) {
                if message.startsGroup { header }
                HStack(alignment: .center, spacing: 4) {
                    if message.mine { bookmarkMark }
                    if capsBubbleWidth || hasLinkCard {
                        BubbleWidthCap(hasAvatarColumn: message.showsAvatarColumn) { bubble }
                    } else if ExternalEmbedDescriptor.first(in: message) != nil {
                        // A video card sets the bubble's width; the text above it wraps to the card, not to the row.
                        bubble.frame(maxWidth: EmbedConsentCard.maxWidth + 32, alignment: message.mine ? .trailing : .leading)
                    } else {
                        bubble
                    }
                    if !message.mine { bookmarkMark }
                }
                if let translated = actions.translation(message.id) {
                    MessageTranslationRowView(
                        targetLanguage: translated.targetLanguage,
                        disposition: translated.disposition,
                        isTranslating: actions.isTranslating(message.id),
                        provenance: actions.translationProvenance(message.id),
                        onRetry: actions.retryTranslation.map { retry in { retry(message.id) } },
                        onOpenAISettings: actions.openAISettings,
                        onDismiss: { actions.dismissTranslation(message.id) }
                    )
                    .takesOwnClick()
                }
                if message.editFailed != nil { editNotSent.takesOwnClick() }
                if ui.historyOpen.contains(message.id) {
                    EditHistoryView(versions: ui.versions[message.id], mine: message.mine, timeFormat: actions.timeFormat)
                }
                if let thread = message.thread, thread.replies > 0, let open = actions.openThread {
                    ThreadSummaryLine(summary: thread) { open(message.id) }
                        .takesOwnClick()
                }
                if !message.reactions.isEmpty { reactions }
                if message.mine { statusLine.takesOwnClick() }
                if let countdown = actions.disappearsIn(message) {
                    Label(countdown, systemImage: "timer")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 4)
                }
            }
            if !message.mine { Spacer(minLength: 60) }
        }
        .padding(.top, message.startsGroup ? 10 : 2)
        .padding(.vertical, 1)
        .background(SelectionHighlightBackground(isOn: isSelected || isInSelection, accent: themeAccent))
        .background(JumpHighlightTint(isHighlighted: isHighlighted, rowID: message.id))
        .contentShape(Rectangle())
        .onHover { pointer.rowHover($0); pointerMoved() }
        .onChange(of: isSelected) { _, _ in pointer.selectionChanged() }
        .gesture(TapGesture(count: 2).onEnded {
            guard canAct else { return }
            if actions.doubleClickShowsMenu { showsMenu = true } else { actions.doubleClick(message.id) }
        })
        .popover(isPresented: $showsMenu, arrowEdge: message.mine ? .leading : .trailing) {
            MessageMenuList(sections: actions.menu(message)) { command in
                showsMenu = false
                actions.perform(command, message.id)
            }
        }
        // A message edited again has a new version to read.
        .onChange(of: message.changedEditCount) { _, _ in
            ui.forget(message.id)
            if ui.historyOpen.contains(message.id) { ui.loadHistory(message.id) }
        }
        .simultaneousGesture(SpatialTapGesture(coordinateSpace: .named(OwnClickFramesKey.space)).onEnded { tap in
            rowClicked(at: tap.location)
        })
        // The row's space, around its gesture, for where its own buttons and media are and where a click lands.
        .coordinateSpace(.named(OwnClickFramesKey.space))
        .onPreferenceChange(OwnClickFramesKey.self) { ownClickFrames = $0 }
        // The action bar of the selected message, beside the bubble or over its top outer corner
        // (MessageActionBarPlacement), and who reacted, by the chip the pointer rests on (ReactionCardPlacement),
        // kept off the bar. Drawn by the row, outside its click gestures, so a click on the bar doesn't also select or
        // deselect the message; the card is only to read and takes no clicks.
        // In the table timeline the bar can reach above the row. SwiftUI looks for clicks only inside the frames of a
        // view and the ones around it, so the room above (the hosting view is that much taller, and starts that
        // much higher) is inside this view's own frame, and so inside theirs.
        .padding(.top, timelineTopExtension)
        .overlayPreferenceValue(RowAnchorsKey.self, alignment: .topLeading) { anchors in
            let card = openCardKey.flatMap { key in message.reactions.first { $0.key == key } }
            let showingSelectedBar = actionBarMode == .selectedBar
            let showingHoverPill = !showingSelectedBar && (actionBarMode == .hoverPill || isFadingOutHoverPill)
            if ((showingSelectedBar || showingHoverPill) && anchors.bubble != nil) || (card != nil && anchors.openChip != nil) {
                GeometryReader { proxy in
                    let bar: CGRect? = (showingSelectedBar || showingHoverPill) ? anchors.bubble.map { bubble in
                        // The bookmark mark sits on the bubble's outer side, where the bar goes: the bar clears it too.
                        var frame = proxy[bubble]
                        if let mark = anchors.bubbleMark { frame = frame.union(proxy[mark]) }
                        return CGRect(origin: MessageActionBarPlacement.origin(
                            bubble: frame, row: proxy.size, bar: barSize, mine: message.mine,
                            level: showingHoverPill ? hoverPillLevel : .top
                        ), size: barSize)
                    } : nil
                    if let bar {
                        Group {
                            if showingSelectedBar {
                                MessageActionBar(message: message, actions: actions) { isNativeMenuOpen = $0 }
                            } else {
                                MessageHoverPill(message: message, actions: actions) { isNativeMenuOpen = $0 }
                            }
                        }
                        .fixedSize()
                        .onHover { pointer.barHover($0); pointerMoved() }
                        .onGeometryChange(for: CGSize.self) { $0.size } action: { barSize = $0 }
                        .offset(x: bar.minX, y: bar.minY)
                        .opacity(barSize == .zero ? 0 : (showingSelectedBar ? 1 : (hoverPillVisible ? 1 : 0)))
                        .allowsHitTesting(showingSelectedBar || actionBarMode == .hoverPill)
                        .modifier(ActionBarFrameReport(offset: bar.origin))
                    }
                    if let card, let chip = anchors.openChip {
                        let spot = ReactionCardPlacement.origin(chip: proxy[chip], row: proxy.size, card: cardSize,
                                                                avoiding: bar)
                        ReactionCard(chip: card, isRedacted: isRedacted)
                            .fixedSize()
                            .onGeometryChange(for: CGSize.self) { $0.size } action: { cardSize = $0 }
                            // Where it is drawn, for the tests (it takes no clicks; inside the offset, so it counts).
                            .clickTargetProbe("card/\(message.id)/\(card.key)")
                            .offset(x: spot.x, y: spot.y)
                            .opacity(cardSize == .zero ? 0 : 1)
                            .allowsHitTesting(false)
                    }
                }
            }
        }
        .onChange(of: actionBarMode) { oldMode, newMode in
            switch newMode {
            case .hoverPill:
                hoverFadeOutTask?.cancel()
                hoverFadeOutTask = nil
                isFadingOutHoverPill = false
                if oldMode != .hoverPill { hoverPillVisible = false }
                DispatchQueue.main.async {
                    withAnimation(.easeOut(duration: ActionBarVisibility.hoverFadeDuration)) {
                        hoverPillVisible = true
                    }
                }
            case .selectedBar:
                hoverFadeOutTask?.cancel()
                hoverFadeOutTask = nil
                isFadingOutHoverPill = false
                hoverPillVisible = false
            case .hidden:
                if oldMode == .hoverPill && !timelineCovered {
                    isFadingOutHoverPill = true
                    withAnimation(.easeOut(duration: ActionBarVisibility.hoverFadeDuration)) {
                        hoverPillVisible = false
                    }
                    hoverFadeOutTask?.cancel()
                    let ms = Int((ActionBarVisibility.hoverFadeDuration * 1000).rounded())
                    hoverFadeOutTask = Task { @MainActor in
                        try? await Task.sleep(for: .milliseconds(ms))
                        guard !Task.isCancelled else { return }
                        isFadingOutHoverPill = false
                    }
                } else {
                    hoverFadeOutTask?.cancel()
                    hoverFadeOutTask = nil
                    isFadingOutHoverPill = false
                    hoverPillVisible = false
                }
            }
        }
        .environment(\.openURL, OpenURLAction { url in
            linkOpened()
            if url.scheme == "courier-calendar" {
                if let detected = CalendarBridge.detectedDate(from: url) {
                    activeDetectedDate = detected
                    if let bridge = actions.calendarBridge {
                        Task { await bridge.loadSelectedDay() }
                    }
                }
                return .handled
            }
            return .systemAction
        })
        .popover(
            isPresented: Binding(
                get: { activeDetectedDate != nil },
                set: { if !$0 { activeDetectedDate = nil } }
            ),
            arrowEdge: .bottom
        ) {
            if let detected = activeDetectedDate {
                AddCalendarEventPopover(
                    bridge: actions.calendarBridge ?? CalendarBridge(now: actions.now),
                    defaultTitle: message.rich.text.isEmpty ? message.body : message.rich.text,
                    detectedDate: detected,
                    onCancel: { activeDetectedDate = nil }
                )
            }
        }
        .overlay { MessageContextMenuOverlay(message: message, actions: actions) }
        .onChange(of: message.id) { _, _ in
            if pointer != ActionBarPointer() { pointer = ActionBarPointer() }
            if settling != nil { settling?.cancel(); settling = nil }
            if hoverFadeOutTask != nil { hoverFadeOutTask?.cancel(); hoverFadeOutTask = nil }
            if isFadingOutHoverPill { isFadingOutHoverPill = false }
            if hoverPillVisible { hoverPillVisible = false }
            if isNativeMenuOpen { isNativeMenuOpen = false }
            if hoveredChip != nil { hoveredChip = nil }
            if cardChip != nil { cardChip = nil }
            if openCard != nil { openCard?.cancel(); openCard = nil }
            if cardSize != .zero { cardSize = .zero }
            if showsMenu { showsMenu = false }
            if activeDetectedDate != nil { activeDetectedDate = nil }
            if linkOpenedAt != nil { linkOpenedAt = nil }
            if lastRowClick != nil { lastRowClick = nil }
        }
        .onReceive(NotificationCenter.default.publisher(for: SystemLifecycleModel.didLockNotification)) { _ in
            showsMenu = false
            isNativeMenuOpen = false
            activeDetectedDate = nil
        }
        .accessibilityElement(children: .contain)
        // Above the rows around it while its bar or a reaction card is up: they reach past the row's edges, and a
        // card below its chip reaches down over the next row, which a stack draws later, so over it otherwise. This
        // is the stack's own child, through TimelineItemView, in the thread pane's LazyVStack and the SwiftUI
        // timeline's (the table timeline raises its row views itself), as long as nothing between hides it: an
        // `.onGeometryChange` on the stack's child does (`onRowGeometryChange` doesn't). MessageActionBarSnapshotTests'
        // testAReactionCardReachingOverTheNextMessageIsDrawnAboveIt checks that it takes.
        .zIndex(isRaised ? 1 : 0)
    }

    // MARK: Selection

    /// The action bar is the selected message's (a click, or the arrow keys, select it), and stays up while its
    /// menu or its reaction picker is open. Pointing at a message shows nothing: moving the pointer quickly over
    /// the chat flashed a bar on every row it crossed. It goes when the pointer leaves the message, and while a
    /// panel or a sheet covers the chat (`ActionBarVisibility`).
    private var actionBarMode: ActionBarMode {
        ActionBarVisibility.mode(
            canAct: canAct,
            isSelected: isSelected,
            menuOpen: showsMenu || isNativeMenuOpen,
            pickingReaction: actions.isPickingReaction(message.id),
            pointer: pointer,
            timelineCovered: timelineCovered
        )
    }

    private var showsActionBar: Bool {
        actionBarMode != .hidden
    }

    /// The pointer entered or left the row or the bar: entering shows the bar again at once; leaving hides it once
    /// the pointer has stayed off both for a moment (it crosses from the row to the bar through neither).
    private func pointerMoved() {
        settling?.cancel()
        guard !pointer.isOver else { return }
        settling = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(ActionBarPointer.settleMilliseconds))
            guard !Task.isCancelled else { return }
            pointer.settle()
        }
    }

    /// The chip whose who-reacted card is open: the one the pointer rested on, or the one the snapshot tests open.
    private var openCardKey: String? {
        cardOverride?.messageID == message.id ? cardOverride?.reactionKey : cardChip
    }

    private var isRaised: Bool { showsActionBar || isFadingOutHoverPill || openCardKey != nil }

    /// The pointer on a chip: its hover tint at once, its card after a short rest; off it, both go at once.
    private func chipHovered(_ key: String, _ hovering: Bool) {
        openCard?.cancel()
        if hovering {
            hoveredChip = key
            cardChip = nil
            openCard = Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(300))
                guard !Task.isCancelled, hoveredChip == key else { return }
                cardChip = key
            }
        } else if hoveredChip == key {
            hoveredChip = nil
            cardChip = nil
        }
    }

    /// A click on the row: the message's own (`click`) unless it landed on a button, a chip, a picture or a poll in the
    /// row (they act on it themselves), or opened a link in the text.
    private func rowClicked(at point: CGPoint) {
        if ownClickFrames.contains(where: { $0.contains(point) }) { return }
        if let opened = linkOpenedAt, Date().timeIntervalSince(opened) < Self.sameClick {
            linkOpenedAt = nil
            return
        }
        lastRowClick = (Date(), isSelected)
        click()
    }

    /// A link in the text was opened by a click: that click was the link's. If the row already took it as its own,
    /// the selection goes back to what it was.
    private func linkOpened() {
        if let last = lastRowClick, Date().timeIntervalSince(last.at) < Self.sameClick {
            lastRowClick = nil
            if last.wasSelected { actions.select(message.id) } else { actions.deselect() }
        } else {
            linkOpenedAt = Date()
        }
    }

    /// How close a link's opening and the row's click are when they are one click.
    private static let sameClick: TimeInterval = 0.3

    /// Text (or a deleted or undecrypted message's note): a click on it is the row's. Anything else in the bubble
    /// takes its own clicks.
    private var contentIsText: Bool {
        guard !message.viewOnce, !message.showsMediaRemovedPlaceholder, message.galleryItems.isEmpty else { return false }
        switch message.kind {
        case .text, .notice, .emote, .deleted, .undecryptable: return true
        default: return false
        }
    }

    /// A click selects the message, and a click on the selected one deselects it; on a held one, with "Click pending
    /// messages to undo send" on, it undoes it. The second click of a double click is the double click's alone (the
    /// menu, or what Settings ▸ Messages says): inside a timeline that deselects on an empty click
    /// (`deselectsOnEmptyClick`), SwiftUI doesn't end this tap for it, so a double click leaves the message selected
    /// (MessageSelectionClickTests).
    private func click() {
        if message.statusLine == .queued, let undo = actions.undoHeld {
            undo(message.id)
        } else if isSelected {
            actions.deselect()
        } else {
            actions.select(message.id)
        }
    }

    /// A deleted or undecryptable message, or one that has not been sent, has nothing to reply to or react to.
    private var canAct: Bool {
        guard message.kind != .deleted, message.kind != .undecryptable else { return false }
        return message.statusLine != .sending && message.statusLine != .queued
            && !(message.statusLine?.isWaiting ?? false) && !isFailed
    }

    private var isFailed: Bool {
        switch message.statusLine {
        case .failed, .mayHaveBeenSent, .notSent: true
        default: false
        }
    }

    // MARK: Parts

    private var resolvedAppearance: AppearancePreferences? {
        actions.appearance ?? appearanceEnv
    }

    private var isRedacted: Bool {
        (resolvedAppearance?.redactNamesAndPictures ?? false) || redactEnv
    }

    private var themeAccent: Color {
        if let hex = resolvedAppearance?.effectiveTheme(for: message.roomID).accentColorHex,
           let color = Color(hex: hex) {
            return color
        }
        return envThemeAccent
    }

    @ViewBuilder
    private var avatarColumn: some View {
        // On the first message of a run in a group, beside the name. A one-to-one chat has no column at all.
        if message.showsSenderAvatar {
            let avatar = message.senderAvatar(redacted: isRedacted)
            AvatarView(path: avatar.path, initials: avatar.initials,
                       identity: avatar.seed, size: Self.avatarSize)
                .blur(radius: isRedacted ? 6 : 0)
                .clipShape(Circle())
                .frame(width: Self.avatarSize, height: Self.avatarSize)
                .onHover { hovering in
                    if !message.mine {
                        actions.hoverSender(hovering, message)
                    }
                }
        } else {
            Color.clear.frame(width: Self.avatarSize, height: 1)
        }
    }

    /// The sender's name as shown (pseudonymised when names are redacted).
    private var displaySenderName: String {
        isRedacted
            ? AppearancePreferences.redactedText(message.senderName, kind: .name)
            : message.senderName
    }

    /// Group chats only: someone else's name, shown in the first incoming bubble of a cluster.
    private var showsSender: Bool { !message.mine && !message.isDirect }

    /// A bright, legible per-sender colour for the name inside an incoming bubble.
    private var senderNameColor: Color {
        Color(hex: AppearancePreferences.senderNameColorHex(for: message.sender, isDark: colorScheme == .dark))
            ?? AvatarView.color(for: AvatarColor.identity(id: message.sender, fallbackName: message.senderName))
    }

    /// The name sits inside the first bubble of a sender's run, at the top, unless the bubble has no background to
    /// hold it (stickers). The run's later bubbles carry no name, as in Beeper.
    private var senderNameInBubble: Bool {
        showsSender && message.startsGroup && !message.suppressesBubbleBackground
    }

    private var senderNameLabel: some View {
        Text(displaySenderName)
            // One step up from the 10 pt caption (on macOS caption, caption2 and footnote are all 10 pt).
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(senderNameColor)
            .lineLimit(1)
            .onHover { hovering in
                actions.hoverSender(hovering, message)
            }
    }

    /// Above a cluster: the network badge for merged chats (and the sender's name when the bubble can't hold it).
    /// The time is in the bubble.
    @ViewBuilder
    private var header: some View {
        let net = actions.messageNetwork(message)
        let hasNet = net != nil && !(net?.isEmpty ?? true)
        let namesHere = showsSender && message.suppressesBubbleBackground
        if hasNet || namesHere {
            HStack(spacing: 6) {
                if let net, !net.isEmpty {
                    NetworkBadge(
                        network: net,
                        name: NetworkNames.displayName(of: net) ?? net,
                        size: 12
                    )
                }
                if namesHere { senderNameLabel }
            }
            .padding(.horizontal, 4)
        }
    }

    // MARK: Time inside the bubble

    private var timeText: String? {
        actions.showMessageTimestamps && message.showsTime
            ? actions.timeFormat.formatTime(Date(timeIntervalSince1970: Double(message.ts) / 1000))
            : nil
    }

    private var hasMeta: Bool { timeText != nil || message.isEdited }

    /// Text that is the last thing in its bubble carries the time on the end of its last line (the way Beeper does);
    /// everything else (pictures, files, cards under the text) gets it on a line of its own at the trailing edge.
    private var metaIsInline: Bool {
        // Right-to-left text ends on its left, where the time (drawn at the trailing corner) is not: that time
        // gets a line of its own instead.
        guard hasMeta, message.kind == .text || message.kind == .notice, contentIsText,
              !Self.endsRightToLeft(message.body),
              message.linkPreviews.isEmpty,
              ExternalEmbedDescriptor.first(in: message) == nil else { return false }
        return true
    }

    private var metaColor: Color {
        if message.isPhotoOnly { return .white }
        if message.mine && !message.suppressesBubbleBackground { return Color.white.opacity(0.8) }
        return Color.secondary
    }

    /// What the text reserves at the end of its last line for `metaView`: the same words, drawn clear.
    private var metaPlaceholder: String? {
        guard metaIsInline else { return nil }
        var parts: [String] = []
        if message.isEdited { parts.append(ui.historyOpen.contains(message.id) ? String(localized: "Hide Edits") : String(localized: "Edited")) }
        if let timeText { parts.append(timeText) }
        // The text reserves this at 10 pt (RichTextView); the time is drawn at 11 pt, so it asks for a little more.
        return Self.reservedMeta(parts.joined(separator: "  "))
    }

    private var metaView: some View {
        HStack(spacing: 5) {
            if message.isEdited { editedButton.takesOwnClick() }
            if let timeText { MessageTimeLabel(text: timeText) }
        }
        .foregroundStyle(metaColor)
        .fixedSize()
    }

    @ViewBuilder
    private var bookmarkMark: some View {
        if message.bookmarked {
            Image(systemName: "bookmark.fill")
                .font(.caption2)
                .foregroundStyle(.orange)
                .help(String(localized: "Bookmarked"))
                .accessibilityLabel(String(localized: "Bookmarked"))
                .anchorPreference(key: RowAnchorsKey.self, value: .bounds) { RowAnchors(bubbleMark: $0) }
        }
    }

    private var bubble: some View {
        VStack(alignment: .leading, spacing: 5) {
            if senderNameInBubble { senderNameLabel }
            // The message reads as one line to VoiceOver; "Edited" is a button of its own beside it, and a poll's
            // options stay buttons.
            VStack(alignment: .leading, spacing: 5) {
                if let reply = message.reply {
                    QuoteView(reply: reply, onBubble: message.mine && !message.suppressesBubbleBackground)
                        .padding(.horizontal, message.suppressesBubbleBackground ? 8 : 0)
                        .padding(.vertical, message.suppressesBubbleBackground ? 4 : 0)
                        .background(
                            RoundedRectangle(cornerRadius: 8)
                                .fill(message.suppressesBubbleBackground ? Color.primary.opacity(0.08) : .clear)
                        )
                }
                // The page's card sits above the address it came from, as in Beeper.
                if hasLinkCard { linkCards }
                if contentIsText {
                    content
                } else {
                    // A picture, a video, a file, a poll, a location: what it does with a click is its own.
                    content.takesOwnClick()
                }
                if message.kind != .deleted && message.kind != .undecryptable {
                    if !hasLinkCard { linkCards }
                    // A link with no card ("Summarize Link" from the menu): its summary shows under the message.
                    if ExternalEmbedDescriptor.cardPreviews(in: message).isEmpty,
                       ArticleSummaryRequest.first(in: message, isEmbed: ArticleSummaryControls.isEmbed) != nil {
                        BareLinkSummary(message: message, controls: actions.articleSummary)
                            .takesOwnClick()
                    }
                    if let embed = ExternalEmbedDescriptor.first(in: message) {
                        EmbedConsentCard(
                            messageID: message.id,
                            descriptor: embed,
                            isLoaded: actions.loadExternalEmbedsAutomatically || ui.loadedEmbeds.contains(message.id),
                            title: ExternalEmbedDescriptor.embedTitle(in: message),
                            previewImagePath: ExternalEmbedDescriptor.previewImagePath(in: message),
                            allowsRemoteThumbnail: actions.showLinkPreviews,
                            onBubble: message.mine && !message.suppressesBubbleBackground,
                            onLoadEmbed: { ui.loadedEmbeds.insert(message.id) }
                        )
                        .id(message.id)
                        .takesOwnClick()
                    }
                }
            }
            .accessibilityElement(children: message.kind == .poll ? .contain : .combine)
            // A poll is a group of its option buttons, summed up as "who: question".
            .accessibilityLabel(accessibilityText)
            // Room for the time on a line of its own; the real one is laid over it below (a Spacer here would
            // stretch the bubble to the full row).
            if hasMeta && !metaIsInline && !message.isPhotoOnly { metaView.hidden() }
        }
        .overlay(alignment: .bottomTrailing) {
            if hasMeta {
                if message.isPhotoOnly {
                    // A photo on its own has no bubble to hold its time: it rides in a small dark capsule on the picture.
                    metaView
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(Capsule().fill(Color.black.opacity(0.5)))
                        .padding(6)
                } else {
                    metaView.padding(.horizontal, metaIsInline ? 0 : (message.kind == .image || message.kind == .sticker || message.kind == .video ? 4 : 0))
                }
            }
        }
        .foregroundStyle(foreground)
        .padding(.horizontal, message.isPhotoOnly ? 0 : message.suppressesBubbleBackground ? 2 : (message.kind == .image || message.kind == .sticker || message.kind == .video ? 4 : 11))
        .padding(.vertical, message.isPhotoOnly ? 0 : message.suppressesBubbleBackground ? 2 : (message.kind == .image || message.kind == .sticker || message.kind == .video ? 4 : 7))
        .background(RoundedRectangle(cornerRadius: 14).fill(fill))
        .overlay(RoundedRectangle(cornerRadius: message.isPhotoOnly ? 12 : 14).strokeBorder(isFailed ? Color.red : .clear, lineWidth: 1))
        // Held for undo send: dimmed until it goes.
        .opacity(message.statusLine == .queued ? 0.55 : 1)
        .help(message.statusLine == .queued && actions.undoHeld != nil ? String(localized: "Click to unsend") : "")
        .accessibilityElement(children: .contain)
        // The bubble's own frame, for the hover pill and the action bar. Not its row's (a text bubble sits in a frame
        // as wide as the text may go, and a pill placed by that is far from a short message).
        .anchorPreference(key: RowAnchorsKey.self, value: .bounds) { RowAnchors(bubble: $0) }
    }

    /// The message's link cards (a page's picture, title and summary), each with its footer.
    @ViewBuilder
    private var linkCards: some View {
        ForEach(Array(ExternalEmbedDescriptor.cardPreviews(in: message).enumerated()), id: \.offset) { _, preview in
            LinkPreviewCardView(
                preview: preview, onBubble: message.mine && !message.suppressesBubbleBackground,
                images: actions.linkPreviewImages, allowsRemoteImage: actions.showLinkPreviews
            ) {
                linkCardFooter(preview)
            }
            .takesOwnClick()
        }
    }

    /// What sits under a link card's text, inside the card: the "Summarize" button, or the summary that replaced it.
    @ViewBuilder
    private func linkCardFooter(_ preview: LinkPreviewItem) -> some View {
        if let request = ArticleSummaryRequest(preview: preview) {
            ArticleSummarySection(request: request, onBubble: message.mine && !message.suppressesBubbleBackground,
                                  controls: actions.articleSummary, inCard: true)
        }
    }

    /// "Edited": opens the versions below the bubble ("Hide Edits" closes them). Its tooltip says what it first was,
    /// once read.
    private var editedButton: some View {
        Button {
            ui.toggleHistory(message.id)
        } label: {
            Text(ui.historyOpen.contains(message.id) ? String(localized: "Hide Edits") : String(localized: "Edited"))
                .font(Self.metaFont)
                .underline(ui.historyOpen.contains(message.id))
                .foregroundStyle(message.isPhotoOnly ? Color.white : foreground.opacity(0.75))
        }
        .buttonStyle(.plain)
        .onHover { if $0 { ui.loadHistory(message.id) } }
        .help(originally)
    }

    private var originally: String {
        guard let first = ui.versions[message.id]?.first else { return String(localized: "Show the earlier versions") }
        return String(localized: "Originally: \(first.rich.text)")
    }

    @ViewBuilder
    private var content: some View {
        if message.viewOnce {
            ViewOnceChip(message: message) {
                actions.openViewOnce(message)
            }
            caption
        } else if message.showsMediaRemovedPlaceholder {
            RemovedMediaPlaceholderView(message: message)
            caption
        } else if !message.galleryItems.isEmpty {
            GalleryGridView(message: message, onOpenLightbox: actions.openLightbox)
                .id(message.id)
            caption
        } else {
            switch message.kind {
            case .deleted:
                Label(String(localized: "This message was deleted"), systemImage: "trash")
                    .font(.callout.italic())
                    .foregroundStyle(foreground.opacity(0.75))
            case .undecryptable:
                Label(String(localized: "Waiting for this message to be decrypted"), systemImage: "lock")
                    .font(.callout.italic())
                    .foregroundStyle(foreground.opacity(0.75))
            case .sticker:
                if let sticker = message.sticker {
                    StickerAttachmentView(message: message, sticker: sticker, onOpenLightbox: actions.openLightbox)
                        .id(message.id)
                } else {
                    EnhancedImageView(message: message, onOpenLightbox: actions.openLightbox)
                    caption
                }
            case .image:
                if let gif = message.gif {
                    GIFAttachmentView(
                        message: message,
                        gif: gif,
                        onPopOutPiP: { actions.popOutPiP(message) },
                        onOpenLightbox: actions.openLightbox
                    )
                    .id(message.id)
                    caption
                } else {
                    EnhancedImageView(message: message, onOpenLightbox: actions.openLightbox)
                    caption
                }
            case .video:
                if let gif = message.gif {
                    GIFAttachmentView(
                        message: message,
                        gif: gif,
                        onPopOutPiP: { actions.popOutPiP(message) },
                        onOpenLightbox: actions.openLightbox
                    )
                    .id(message.id)
                    caption
                } else {
                    InlineVideoPlayer(
                        messageID: message.id,
                        roomID: message.roomID,
                        mediaPath: message.mediaPath,
                        thumbnailPath: message.thumbnailPath,
                        blurhash: message.blurhash,
                        width: message.width,
                        height: message.height,
                        durationMS: message.durationMS,
                        isGIF: message.isGIF,
                        onPopOutPiP: { actions.popOutPiP(message) },
                        onOpenLightbox: { actions.openLightbox(message.id) }
                    )
                    .id(message.id)
                    caption
                }
            case .voiceNote:
                VoiceNoteView(
                    message: message,
                    chatTitle: actions.chatTitle(message),
                    audioPlayer: actions.audioPlayer ?? AudioPlayerModel(),
                    queueInRoom: actions.voiceNoteQueue(message.id),
                    transcriptStore: actions.voiceNoteTranscripts ?? VoiceNoteTranscriptStore(),
                    onCopyTranscript: actions.copyPlainText,
                    onReadAloudTranscript: { text in actions.readAloudTranscript(message, text) }
                )
                .id(message.id)
                caption
            case .file:
                FileMessageContent(message: message, preferences: actions.composerPreferences)
                caption
            case .location:
                if let geoURI = message.geoURI,
                   let coordinate = GeoCoordinate.parse(geoURI, fallbackLabel: message.body) {
                    LocationCardView(coordinate: coordinate, onBubble: message.mine)
                } else {
                    Label(
                        message.body.isEmpty ? (message.geoURI ?? String(localized: "Location")) : message.body,
                        systemImage: "mappin.and.ellipse"
                    )
                    .fixedSize(horizontal: false, vertical: true)
                }
            case .emote:
                Text(LinkedText.decorated(LinkedText.attributed("* \(message.senderName) \(message.body)", now: actions.now()),
                                          color: message.mine ? .white : .primary, arrowSize: 10))
                    .italic()
                    .fixedSize(horizontal: false, vertical: true)
            case .text, .notice:
                RichTextView(rich: message.rich, onBubble: message.mine, revealed: ui.revealedBinding(message.id),
                             italic: message.kind == .notice, now: actions.now(), trailingMeta: metaPlaceholder)
            case .poll:
                if let poll = message.poll {
                    PollView(poll: poll, onBubble: message.mine) { actions.vote(message.id, $0) }
                } else {
                    Label(message.body, systemImage: "chart.bar")
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }

    @ViewBuilder
    private var caption: some View {
        if !message.rich.text.isEmpty {
            RichTextView(rich: message.rich, onBubble: message.mine && !message.suppressesBubbleBackground, revealed: ui.revealedBinding(message.id),
                         now: actions.now())
                .padding(.horizontal, message.kind == .image || message.kind == .sticker || message.kind == .video ? 7 : 0)
                .padding(.bottom, message.kind == .image || message.kind == .sticker || message.kind == .video ? 3 : 0)
        }
    }

    private var fill: Color {
        if message.suppressesBubbleBackground { return .clear }
        if message.kind == .deleted || message.kind == .undecryptable { return Color.primary.opacity(0.06) }
        if let appearance = resolvedAppearance {
            let effective = appearance.effectiveTheme(for: message.roomID)
            let isDark = colorScheme == .dark
            if message.mine {
                return Color(hex: isDark ? effective.outgoingBubbleHexDark : effective.outgoingBubbleHexLight) ?? themeAccent
            }
            if appearance.perParticipantBubbleColors {
                return Color(hex: AppearancePreferences.participantBubbleColorHex(for: message.sender, isDark: isDark)) ?? Color.primary.opacity(0.09)
            }
            return Color(hex: isDark ? effective.incomingBubbleHexDark : effective.incomingBubbleHexLight) ?? neutralIncomingFill
        }
        return message.mine ? themeAccent : neutralIncomingFill
    }

    /// Incoming bubbles with no theme at all: neutral grey, clearly apart from the outgoing colour.
    private var neutralIncomingFill: Color {
        colorScheme == .dark ? Color(white: 0.17) : Color(white: 0.92)
    }

    private var foreground: Color {
        if message.suppressesBubbleBackground { return .primary }
        if message.kind == .deleted || message.kind == .undecryptable { return .secondary }
        return message.mine ? .white : .primary
    }

    private var reactions: some View {
        HStack(spacing: 4) {
            ForEach(message.reactions) { chip in
                Button {
                    // Mine again takes it back; anyone else's adds mine.
                    if chip.mine, let event = chip.myEventID {
                        actions.unreact(event)
                    } else {
                        actions.react(message.id, chip.key)
                    }
                } label: {
                    HStack(spacing: 4) {
                        ReactionKeyView(chip: chip, size: 13)
                        switch chip.pillDisplay(redacted: isRedacted) {
                        case let .avatars(items, overflowText):
                            ReactionAvatarStack(items: items, isRedacted: isRedacted)
                            if let overflowText {
                                Text(overflowText)
                                    .font(.caption.monospacedDigit())
                            }
                        case let .count(countText):
                            Text(countText)
                                .font(.caption.monospacedDigit())
                        }
                    }
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(chipFill(chip)))
                    .overlay(Capsule().strokeBorder(chip.mine ? themeAccent : .clear, lineWidth: 1))
                    .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .help(chip.tooltipText(redacted: isRedacted))
                .onHover { chipHovered(chip.key, $0) }
                .clickTargetProbe("chip/\(message.id)/\(chip.key)")
                .takesOwnClick()
                .anchorPreference(key: RowAnchorsKey.self, value: .bounds) {
                    RowAnchors(openChip: openCardKey == chip.key ? $0 : nil)
                }
                .accessibilityLabel(chip.summary(redacted: isRedacted))
            }
            if canAct { addReactionChip }
        }
        .padding(.horizontal, 4)
    }

    private func chipFill(_ chip: ReactionChip) -> Color {
        let hovered = hoveredChip == chip.key
        return chip.mine ? themeAccent.opacity(hovered ? 0.32 : 0.22) : Color.primary.opacity(hovered ? 0.14 : 0.08)
    }

    /// "Add Reaction…" at the end of the chips, while the message is selected. Always laid out, so the row keeps its
    /// height and width when it shows.
    private var addReactionChip: some View {
        Button {
            actions.perform(.action(.react), message.id)
        } label: {
            AddReactionGlyph()
                .padding(.horizontal, 7)
                .padding(.vertical, 2)
                .background(Capsule().fill(Color.primary.opacity(0.06)))
                .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .foregroundStyle(.secondary)
        .help(String(localized: "Add Reaction…"))
        .accessibilityLabel(String(localized: "Add Reaction…"))
        .clickTargetProbe("add/\(message.id)")
        .takesOwnClick()
        .opacity(isSelected ? 1 : 0)
        .allowsHitTesting(isSelected)
        .accessibilityHidden(!isSelected)
    }

    /// My newest edit was refused: the message reads as before it, and this offers to send the edit again or drop it.
    @ViewBuilder
    private var editNotSent: some View {
        if let edit = message.failedEditID {
            HStack(spacing: 8) {
                Label(String(localized: "Edit not sent"), systemImage: "exclamationmark.circle.fill")
                    .foregroundStyle(.red)
                    .help(editNotSentHelp)
                Button(String(localized: "Retry")) { actions.retry(edit) }
                Button(String(localized: "Discard")) { actions.discard(edit) }
            }
            .font(.caption)
            .buttonStyle(.link)
            .padding(.horizontal, 4)
        }
    }

    private var editNotSentHelp: String {
        if case let .failed(reason)? = message.editFailed, !reason.isEmpty { return reason }
        return String(localized: "The network didn’t take this edit. The message still reads as before.")
    }

    @ViewBuilder
    private var statusLine: some View {
        switch message.statusLine {
        case .queued:
            Text(StatusLine.queuedLabel)
                .font(.caption2)
                .foregroundStyle(.secondary)
                .padding(.horizontal, 4)
                .frame(height: StatusLineStability.compactLineHeight, alignment: .trailing)
        case let .notSent(cause):
            HStack(spacing: 8) {
                Label(String(localized: "Not sent"), systemImage: "exclamationmark.circle.fill")
                    .foregroundStyle(.red)
                    .help(StatusLine.notSentText(cause))
                Button(String(localized: "Retry")) { actions.retry(message.id) }
                Button(String(localized: "Delete")) { actions.discard(message.id) }
            }
            .font(.caption)
            .buttonStyle(.link)
            .padding(.horizontal, 4)
        case .sending:
            HStack(spacing: 4) {
                ProgressView()
                    .controlSize(.mini)
                    .scaleEffect(0.75)
                    .frame(width: 12, height: 12)
                Text(String(localized: "Sending…"))
            }
            .font(.caption2)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 4)
            .frame(height: StatusLineStability.compactLineHeight, alignment: .trailing)
        case .sent:
            if showsSent {
                Text(String(localized: "Sent"))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 4)
                    .frame(height: StatusLineStability.compactLineHeight, alignment: .trailing)
            }
        case .waiting:
            // Every waiting message has this line (Timeline.build): it goes when the chat's account is back.
            HStack(spacing: 8) {
                Label(StatusLine.waitingLabel, systemImage: "clock")
                    .foregroundStyle(.secondary)
                    .help(actions.waitingHelp())
                dontSendButton
            }
            .font(.caption)
            .buttonStyle(.link)
            .padding(.horizontal, 4)
        case .noAccount:
            HStack(spacing: 8) {
                Label(StatusLine.noAccountLabel, systemImage: "exclamationmark.circle.fill")
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
                dontSendButton
            }
            .font(.caption)
            .buttonStyle(.link)
            .padding(.horizontal, 4)
        case .delivered, .seen:
            // Only under my newest message that went (Timeline.build, and lastOutgoingID for the chat; the thread
            // pane shows none, as it shows no Sent).
            if showsSent {
                Text(message.statusLine.flatMap { line in
                    StatusLine.seenText(line, time: { actions.timeFormat.formatTime($0) }, now: actions.now())
                } ?? StatusLine.deliveredLabel)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 4)
                    .frame(minHeight: StatusLineStability.compactLineHeight, alignment: .trailing)
            }
        case let .failed(reason):
            HStack(spacing: 8) {
                Label(String(localized: "Not sent"), systemImage: "exclamationmark.circle.fill")
                    .foregroundStyle(.red)
                    .help(reason.isEmpty ? String(localized: "The network did not take this message.") : reason)
                Button(String(localized: "Retry")) { actions.retry(message.id) }
                Button(String(localized: "Delete")) { actions.discard(message.id) }
            }
            .font(.caption)
            .buttonStyle(.link)
            .padding(.horizontal, 4)
        case .mayHaveBeenSent:
            HStack(spacing: 8) {
                Label(StatusLine.mayHaveBeenSentLabel, systemImage: "questionmark.circle.fill")
                    .foregroundStyle(.orange)
                    .help(StatusLine.mayHaveBeenSentText)
                Button(String(localized: "Retry")) { actions.retry(message.id) }
                Button(String(localized: "Delete")) { actions.discard(message.id) }
            }
            .font(.caption)
            .buttonStyle(.link)
            .padding(.horizontal, 4)
        case nil:
            EmptyView()
        }
    }

    @ViewBuilder
    private var dontSendButton: some View {
        if let dontSend = actions.dontSend {
            Button(StatusLine.dontSendTitle) { dontSend(message.id) }
                .help(String(localized: "Takes the message back. It isn’t sent."))
        }
    }

    private var accessibilityText: String {
        let who = message.mine ? String(localized: "You") : message.senderName
        // A spoiler not yet shown reads as "Spoiler", not as what it hides.
        let words = RichTextLayout.spoken(message.rich, revealed: ui.revealed.contains(message.id))
        switch message.kind {
        case .deleted: return String(localized: "\(who): deleted message")
        case .undecryptable: return String(localized: "\(who): message waiting to be decrypted")
        case .image: return String(localized: "\(who): image \(words)")
        case .sticker: return String(localized: "\(who): sticker")
        case .video: return String(localized: "\(who): video \(words)")
        case .voiceNote: return String(localized: "\(who): voice note")
        case .file: return String(localized: "\(who): file \(message.fileName) \(words)")
        default: return "\(who): \(words)"
        }
    }
}

/// What a reply quotes, above its text.
private struct QuoteView: View {
    let reply: ReplyPreview
    let onBubble: Bool
    @Environment(\.themeAccentColor) private var themeAccent

    var body: some View {
        HStack(spacing: 6) {
            Rectangle()
                .fill(onBubble ? Color.white.opacity(0.7) : themeAccent)
                .frame(width: 3)
            VStack(alignment: .leading, spacing: 1) {
                switch reply {
                case let .quoted(quote):
                    Text(quote.mine ? String(localized: "You") : quote.senderName)
                        .font(.caption.weight(.semibold))
                    Text(preview(quote))
                        .font(.caption)
                        .lineLimit(2)
                        .opacity(0.85)
                case .notLoaded:
                    Text(String(localized: "Original message not loaded"))
                        .font(.caption.italic())
                        .opacity(0.85)
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .combine)
    }

    private func preview(_ quote: QuotedMessage) -> String {
        if !quote.text.isEmpty { return quote.text }
        switch quote.kind {
        case .image: return String(localized: "Image")
        case .video: return String(localized: "Video")
        case .voiceNote: return String(localized: "Voice note")
        case .file: return String(localized: "File")
        case .sticker: return String(localized: "Sticker")
        case .deleted: return String(localized: "This message was deleted")
        default: return ""
        }
    }
}

/// The compact hover pill on an unselected message: React, Reply, and More (…). More opens the message's right-click
/// menu (`MessageContextMenuBuilder.present`); `menuOpen` tells the row when that menu opens and closes.
struct MessageHoverPill: View {
    let message: TimelineMessage
    let actions: MessageActions
    let menuOpen: (Bool) -> Void
    @State private var moreAnchor: NSView?

    var body: some View {
        HStack(spacing: 1) {
            ActionBarButton(String(localized: "Add Reaction…")) {
                actions.perform(.action(.react), message.id)
            } label: {
                AddReactionGlyph()
            }
            ActionBarButton(String(localized: "Reply")) {
                actions.reply(message.id)
            } label: {
                Image(systemName: "arrowshape.turn.up.left")
            }
            ActionBarButton(String(localized: "More")) {
                MessageContextMenuBuilder.present(for: message, actions: actions, anchor: moreAnchor, isOpen: menuOpen)
            } label: {
                Image(systemName: "ellipsis")
            }
            .background(MenuAnchorProbe { moreAnchor = $0 })
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 3)
        .courierSurface(.actionBar)
    }
}

/// The selected message's bar: the quick reactions (the default first), Add Reaction…, Reply and More (the message's
/// menu).
private struct MessageActionBar: View {
    let message: TimelineMessage
    let actions: MessageActions
    let menuOpen: (Bool) -> Void
    @State private var moreAnchor: NSView?

    var body: some View {
        HStack(spacing: 1) {
            ForEach(ConversationModel.quickReactions, id: \.self) { key in
                ActionBarButton(String(localized: "React with \(key)")) {
                    actions.react(message.id, key)
                } label: {
                    Text(key)
                }
            }
            Divider().frame(height: 14).padding(.horizontal, 3)
            ActionBarButton(String(localized: "Add Reaction…")) {
                actions.perform(.action(.react), message.id)
            } label: {
                AddReactionGlyph()
            }
            ActionBarButton(String(localized: "Reply")) {
                actions.reply(message.id)
            } label: {
                Image(systemName: "arrowshape.turn.up.left")
            }
            ActionBarButton(String(localized: "More")) {
                MessageContextMenuBuilder.present(for: message, actions: actions, anchor: moreAnchor, isOpen: menuOpen)
            } label: {
                Image(systemName: "ellipsis")
            }
            .background(MenuAnchorProbe { moreAnchor = $0 })
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 3)
        .courierSurface(.actionBar)
    }
}

private struct MenuAnchorProbe: NSViewRepresentable {
    let onView: (NSView) -> Void

    func makeNSView(context _: Context) -> AnchorNSView {
        let view = AnchorNSView()
        view.onView = onView
        return view
    }

    func updateNSView(_ nsView: AnchorNSView, context _: Context) {
        nsView.onView = onView
        DispatchQueue.main.async { onView(nsView) }
    }

    final class AnchorNSView: NSView {
        var onView: ((NSView) -> Void)?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if window != nil { onView?(self) }
        }

        override func hitTest(_: NSPoint) -> NSView? { nil }
    }
}

/// One of the action bar's buttons: its name as help and for VoiceOver, and a faint tint under the pointer.
private struct ActionBarButton<Label: View>: View {
    let title: String
    let action: () -> Void
    let label: Label
    @State private var isHovering = false
    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion

    init(_ title: String, action: @escaping () -> Void, @ViewBuilder label: () -> Label) {
        self.title = title
        self.action = action
        self.label = label()
    }

    private var reduceMotionEnabled: Bool {
        accessibilityReduceMotion || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    }

    var body: some View {
        Button(action: action) {
            label
                .frame(minWidth: 22, minHeight: 22)
                .background(
                    RoundedRectangle(cornerRadius: 5)
                        .fill(isHovering ? Color.primary.opacity(0.08) : .clear)
                        .animation(
                            reduceMotionEnabled ? nil : .easeInOut(duration: HoverFillMotion.duration),
                            value: isHovering
                        )
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { isHovering = $0 }
        .courierTooltip(title, edge: .top)
        .accessibilityLabel(title)
        .clickTargetProbe("bar/\(title)")
    }
}

/// A smiling face with a small plus: add a reaction.
private struct AddReactionGlyph: View {
    var body: some View {
        Image(systemName: "face.smiling")
            .overlay(alignment: .bottomTrailing) {
                Image(systemName: "plus")
                    .font(.system(size: 7, weight: .heavy))
                    .padding(1)
                    .background(Circle().fill(.background))
                    .offset(x: 4, y: 3)
            }
            .padding(.trailing, 3)
            .accessibilityHidden(true)
    }
}

/// Overlapping 14pt circular reactor avatars shown inside a reaction pill.
private struct ReactionAvatarStack: View {
    let items: [ReactionAvatarItem]
    let isRedacted: Bool

    var body: some View {
        HStack(spacing: -4) {
            ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                ReactorAvatarCircle(item: item, isRedacted: isRedacted)
            }
        }
        .accessibilityHidden(true)
    }
}

private struct ReactorAvatarCircle: View {
    private struct LoadedImage {
        let path: String
        let image: NSImage
    }

    let item: ReactionAvatarItem
    let isRedacted: Bool
    @State private var loaded: LoadedImage?

    private var effectiveImage: NSImage? {
        guard !isRedacted, !item.avatarPath.isEmpty else { return nil }
        let matched = loaded?.path == item.avatarPath ? loaded?.image : nil
        return matched ?? AvatarCache.shared.cachedImage(atPath: item.avatarPath)
    }

    var body: some View {
        ZStack {
            if let effectiveImage {
                Image(nsImage: effectiveImage)
                    .resizable()
                    .scaledToFill()
            } else {
                Circle().fill(AvatarView.color(for: item.seed))
                if !isRedacted {
                    if !item.initials.isEmpty {
                        Text(verbatim: item.initials)
                            .font(.system(size: 6.5, weight: .bold))
                            .foregroundStyle(.white)
                    } else {
                        Image(systemName: "person.fill")
                            .font(.system(size: 7, weight: .bold))
                            .foregroundStyle(.white)
                    }
                }
            }
        }
        .frame(width: 14, height: 14)
        .blur(radius: isRedacted ? 6 : 0)
        .clipShape(Circle())
        .overlay(Circle().strokeBorder(Color(nsColor: .windowBackgroundColor), lineWidth: 1))
        .task(id: "\(isRedacted)|\(item.avatarPath)") {
            guard !isRedacted, !item.avatarPath.isEmpty else {
                if loaded != nil { loaded = nil }
                return
            }
            let path = item.avatarPath
            if let cached = AvatarCache.shared.cachedImage(atPath: path) {
                loaded = LoadedImage(path: path, image: cached)
            } else if let fetched = await AvatarCache.shared.image(atPath: path) {
                loaded = LoadedImage(path: path, image: fetched)
            }
        }
    }
}

/// The time on a bubble, at `MessageRowView.metaFont`.
struct MessageTimeLabel: View {
    let text: String

    var body: some View {
        Text(text).font(MessageRowView.metaFont)
    }
}

/// What a reaction is: the emoji as text, or, for a custom emoji (an `mxc://` address), its picture at the emoji's
/// height. The address itself is never shown, not even in a tooltip or to VoiceOver.
struct ReactionKeyView: View {
    private struct LoadedEmoji {
        let key: String
        let image: CGImage
    }

    let chip: ReactionChip
    let size: CGFloat
    @State private var loaded: LoadedEmoji?

    private var currentImage: CGImage? {
        if loaded?.key == chip.key, let image = loaded?.image {
            return image
        }
        guard chip.isCustomImage, let path = ThumbnailLoader.resolveMediaPath(chip.key) else { return nil }
        return ThumbnailLoader.shared.cachedThumbnail(atPath: path)?.image
    }

    var body: some View {
        if chip.isCustomImage {
            Group {
                if let image = currentImage {
                    Image(decorative: image, scale: 1)
                        .resizable()
                        .scaledToFit()
                } else {
                    RoundedRectangle(cornerRadius: 3).fill(Color.secondary.opacity(0.2))
                }
            }
            .frame(width: size * 1.2, height: size * 1.2)
            .accessibilityLabel(chip.spokenKey)
            .task(id: chip.key) {
                let key = chip.key
                guard let path = ThumbnailLoader.resolveMediaPath(key) else { return }
                if let thumb = await ThumbnailLoader.shared.thumbnail(atPath: path)?.image {
                    loaded = LoadedEmoji(key: key, image: thumb)
                }
            }
        } else {
            Text(chip.key).font(size > 14 ? .system(size: size) : nil)
        }
    }
}

/// Who reacted with one emoji: the emoji large, and the names under it (`ReactionChip.summary`).
private struct ReactionCard: View {
    let chip: ReactionChip
    var isRedacted: Bool = false

    var body: some View {
        CappedWidth(maxWidth: 220) {
            VStack(spacing: 4) {
                ReactionKeyView(chip: chip, size: 28)
                Text(chip.summary(redacted: isRedacted))
                    .font(.caption)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
        }
        .courierSurface(.reactionCard)
    }
}

/// Its content at the width it would like, but no wider than `maxWidth` (where text wraps), whatever it is offered.
private struct CappedWidth: Layout {
    let maxWidth: CGFloat

    func sizeThatFits(proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        guard let content = subviews.first else { return .zero }
        let width = min(content.sizeThatFits(.unspecified).width, maxWidth)
        return content.sizeThatFits(ProposedViewSize(width: width, height: nil))
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

/// Where the selected message's action bar goes, in its row (all in the row's coordinates; the result is the bar's
/// top-leading corner). Beside the bubble on its outer side (right of theirs, left of mine) when it fits there, so the
/// message above stays readable; over the bubble's top outer corner, mostly above it, when the bubble is too wide for
/// that.
enum MessageActionBarPlacement {
    /// Between the bubble and a bar beside it.
    static let gap: CGFloat = 6
    /// Kept between the bar and the row's sides.
    static let edgeMargin: CGFloat = 4
    /// Over the corner: how far the bar reaches in over it, and how far down over the bubble's top edge.
    static let cornerInset: CGFloat = 28
    static let cornerOverlap: CGFloat = 8
    /// From a bubble's bottom edge to the middle of its last line: the bubble's bottom padding (7) and half a line
    /// of 13 pt text.
    static let lastLineCentreInset: CGFloat = 15

    /// Where beside the bubble the bar sits up and down.
    enum Level {
        /// Level with the bubble's top (the selected message's wider bar).
        case top
        /// Centred on the bubble's last line (the compact hover pill on a text bubble). On a bubble taller than
        /// `tallBubble` it is centred on the bubble instead: a last line that far down is out of the eye's reach.
        case lastLine
        /// Centred on the bubble: a picture, video, link card, GIF or any other bubble that is not just text.
        case centre
    }

    /// A bubble taller than this takes the pill at its middle, whatever it holds.
    static let tallBubble: CGFloat = 120

    static func origin(bubble: CGRect, row: CGSize, bar: CGSize, mine: Bool, level: Level = .top) -> CGPoint {
        let beside = mine ? bubble.minX - gap - bar.width : bubble.maxX + gap
        let fits = mine ? beside >= edgeMargin : beside + bar.width <= row.width - edgeMargin
        if fits {
            let y: CGFloat
            switch level {
            case .top:
                // Level with the bubble's top, or centred on a bubble shorter than the bar; never above the row.
                y = bubble.height >= bar.height ? bubble.minY : bubble.midY - bar.height / 2
            case .lastLine where bubble.height <= tallBubble:
                // Centred on the last line; a bubble of one short line is centred as a whole.
                y = max(bubble.midY, bubble.maxY - lastLineCentreInset) - bar.height / 2
            case .lastLine, .centre:
                y = bubble.midY - bar.height / 2
            }
            return CGPoint(x: beside, y: max(0, y))
        }
        let inset = min(cornerInset, bubble.width / 2)
        let preferred = mine ? bubble.minX + inset - bar.width : bubble.maxX - inset
        let x = max(edgeMargin, min(preferred, row.width - bar.width - edgeMargin))
        return CGPoint(x: x, y: bubble.minY - bar.height + cornerOverlap)
    }
}

/// Where the reaction card goes, in its row (the row's coordinates; the result is the card's top-leading corner):
/// above its chip, centred on it and held inside the row's sides. When that would cover the selected message's action
/// bar (a chip under a short bubble, the bar beside it), below the chip instead.
enum ReactionCardPlacement {
    /// Between the card and its chip.
    static let gap: CGFloat = 6
    /// Kept between the card and the row's sides.
    static let edgeMargin: CGFloat = 4

    static func origin(chip: CGRect, row: CGSize, card: CGSize, avoiding bar: CGRect?) -> CGPoint {
        let centred = chip.midX - card.width / 2
        let x = max(edgeMargin, min(centred, row.width - card.width - edgeMargin))
        let above = CGRect(x: x, y: chip.minY - card.height - gap, width: card.width, height: card.height)
        if let bar, !bar.isEmpty, above.intersects(bar) {
            return CGPoint(x: x, y: chip.maxY + gap)
        }
        return above.origin
    }
}

/// Where a row's bubble is (for its action bar) and the reaction chip whose card is open (for the card).
struct RowAnchors {
    var bubble: Anchor<CGRect>?
    /// The bookmark mark beside the bubble, when it has one.
    var bubbleMark: Anchor<CGRect>?
    var openChip: Anchor<CGRect>?
}

struct RowAnchorsKey: PreferenceKey {
    static let defaultValue = RowAnchors()
    static func reduce(value: inout RowAnchors, nextValue: () -> RowAnchors) {
        let next = nextValue()
        value.bubble = value.bubble ?? next.bubble
        value.bubbleMark = value.bubbleMark ?? next.bubbleMark
        value.openChip = value.openChip ?? next.openChip
    }
}

extension View {
    /// A click on this timeline where no row takes it (the space around and below the messages, a day separator)
    /// runs `deselect`. A row's own click wins over this: SwiftUI gives a click to the innermost gesture.
    func deselectsOnEmptyClick(_ deselect: @escaping () -> Void) -> some View {
        contentShape(Rectangle()).onTapGesture(perform: deselect)
    }
}

/// For the click tests, which need to know where a row's buttons are (SwiftUI builds no accessibility tree for an
/// offscreen window): called with each probed button's name and its frame in the window. Nil (the default) in the app,
/// where the probes add nothing.
private struct ClickTargetProbeKey: EnvironmentKey {
    static let defaultValue: ((String, CGRect) -> Void)? = nil
}

extension EnvironmentValues {
    var clickTargetProbe: ((String, CGRect) -> Void)? {
        get { self[ClickTargetProbeKey.self] }
        set { self[ClickTargetProbeKey.self] = newValue }
    }
}

/// Where the table timeline learns an action bar that overhangs its row is, in the row's own space
/// (`TimelineRowSpace.name`): a click there is outside the row's view, so the table routes it by this frame. Nil (the
/// default) outside the table.
private struct ActionBarFrameProbeKey: EnvironmentKey {
    static let defaultValue: ((CGRect?) -> Void)? = nil
}

extension EnvironmentValues {
    var actionBarFrameProbe: ((CGRect?) -> Void)? {
        get { self[ActionBarFrameProbeKey.self] }
        set { self[ActionBarFrameProbeKey.self] = newValue }
    }
}

/// Room the table timeline gives a row above its top edge, for an action bar that overhangs it (0 elsewhere).
/// The table timeline's revision of what a row's cards read from memory (see `TimelineHostedRow.contentRevision`).
private struct TimelineContentRevisionKey: EnvironmentKey {
    static let defaultValue = 0
}

extension EnvironmentValues {
    var timelineContentRevision: Int {
        get { self[TimelineContentRevisionKey.self] }
        set { self[TimelineContentRevisionKey.self] = newValue }
    }
}

private struct TimelineTopExtensionKey: EnvironmentKey {
    static let defaultValue: CGFloat = 0
}

extension EnvironmentValues {
    var timelineTopExtension: CGFloat {
        get { self[TimelineTopExtensionKey.self] }
        set { self[TimelineTopExtensionKey.self] = newValue }
    }
}

enum TimelineRowSpace {
    static let name = "timeline.row.space"
}

private struct ActionBarFrameReport: ViewModifier {
    /// The `.offset` the bar is drawn with, which a view's reported frame leaves out.
    let offset: CGPoint
    @Environment(\.actionBarFrameProbe) private var probe

    func body(content: Content) -> some View {
        if let probe {
            content
                .onGeometryChange(for: CGRect.self) {
                    $0.frame(in: .named(TimelineRowSpace.name)).offsetBy(dx: offset.x, dy: offset.y)
                } action: { probe($0) }
                .onDisappear { probe(nil) }
        } else {
            content
        }
    }
}

private struct ClickTargetProbe: ViewModifier {
    let name: String
    @Environment(\.clickTargetProbe) private var probe

    func body(content: Content) -> some View {
        if let probe {
            content.onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { probe(name, $0) }
        } else {
            content
        }
    }
}

extension View {
    fileprivate func clickTargetProbe(_ name: String) -> some View {
        modifier(ClickTargetProbe(name: name))
    }

    /// This part of a message row acts on a click itself (a button, a chip, a picture, a poll): the row doesn't also
    /// take the click as selecting or deselecting the message.
    fileprivate func takesOwnClick() -> some View {
        background {
            GeometryReader { proxy in
                Color.clear.preference(key: OwnClickFramesKey.self,
                                       value: [proxy.frame(in: .named(OwnClickFramesKey.space))])
            }
        }
    }
}

/// Where a message row's parts that take their own clicks are, in the row's coordinate space.
private struct OwnClickFramesKey: PreferenceKey {
    static let space = "courier.messageRow"
    static let defaultValue: [CGRect] = []
    static func reduce(value: inout [CGRect], nextValue: () -> [CGRect]) { value += nextValue() }
}

/// For the snapshot tests, which can't rest a pointer on a reaction chip: draws one message's row with that
/// reaction's who-reacted card open. (Selection, which shows the action bar, is the row's `isSelected`.) Nil (the
/// default) in the app.
struct ReactionCardOverride: Equatable {
    var messageID: String
    var reactionKey: String
}

private struct ReactionCardOverrideKey: EnvironmentKey {
    static let defaultValue: ReactionCardOverride? = nil
}

extension EnvironmentValues {
    var reactionCardOverride: ReactionCardOverride? {
        get { self[ReactionCardOverrideKey.self] }
        set { self[ReactionCardOverrideKey.self] = newValue }
    }
}

/// True while a panel or a sheet covers the timeline (the ⌘K search panel, the command bar, a sheet, an alert): no
/// message shows its hover bar then (`ActionBarVisibility`). False (the default) in the snapshot tests.
private struct TimelineCoveredKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var timelineCovered: Bool {
        get { self[TimelineCoveredKey.self] }
        set { self[TimelineCoveredKey.self] = newValue }
    }
}

/// Links, flight numbers and future detected dates in a message's text. Only web and mail links, flight numbers and
/// future dates are marked.
enum LinkedText {
    private final class Box { let value: AttributedString; init(_ value: AttributedString) { self.value = value } }

    nonisolated(unsafe) private static let cache: NSCache<NSString, Box> = {
        let cache = NSCache<NSString, Box>()
        cache.countLimit = 2000
        return cache
    }()

    /// Web and mail links drawn underlined in `color` (the bubble's own text colour, never the system accent), each
    /// followed by a small "↗". Dates and everything else are left as they are.
    static func decorated(_ input: AttributedString, color: Color, arrowSize: CGFloat) -> AttributedString {
        let runs = Array(input.runs)
        var out = AttributedString()
        for (index, run) in runs.enumerated() {
            var piece = AttributedString(input[run.range])
            guard let url = run.link, isWebLink(url) else {
                out.append(piece)
                continue
            }
            piece.underlineStyle = .single
            piece.foregroundColor = color
            out.append(piece)
            if index + 1 < runs.count, runs[index + 1].link == url { continue }
            var arrow = AttributedString("\u{2009}\u{2197}\u{FE0E}")
            arrow.font = .system(size: arrowSize, weight: .semibold)
            arrow.foregroundColor = color
            arrow.baselineOffset = arrowSize * 0.25
            out.append(arrow)
        }
        return out
    }

    static func isWebLink(_ url: URL) -> Bool {
        ["http", "https", "mailto"].contains(url.scheme?.lowercased() ?? "")
    }

    static func attributed(_ text: String, now: Date = Date(), detectDates: Bool = true) -> AttributedString {
        let cacheKey = "\(detectDates ? 1 : 0):\(Int(now.timeIntervalSince1970 / 900)):\(text)" as NSString
        if let known = cache.object(forKey: cacheKey) { return known.value }
        var result = AttributedString(text)
        let whole = NSRange(text.startIndex..., in: text)
        var addressRanges: [NSRange] = []
        for match in SharedLinkDetector.matches(in: text, range: whole) {
            addressRanges.append(match.range)
            guard let url = match.url, ["http", "https", "mailto"].contains(url.scheme?.lowercased() ?? ""),
                  let range = Range(match.range, in: text), let target = Range(range, in: result) else { continue }
            result[target].link = url
        }
        if detectDates {
            for detected in CalendarBridge.detectDates(in: text, referenceDate: now) {
                guard let target = Range(detected.range, in: result),
                      result[target].link == nil else { continue }
                result[target].underlineStyle = Text.LineStyle(pattern: .dash)
                if let actionURL = CalendarBridge.dateActionURL(for: detected) {
                    result[target].link = actionURL
                }
            }
        }
        if detectDates {
            // Flight numbers ("UA 123") open the flight's live page.
            for flight in FlightNumbers.find(in: text, excluding: addressRanges) {
                guard let range = Range(flight.range, in: text), let target = Range(range, in: result),
                      result[target].link == nil else { continue }
                result[target].link = flight.trackURL
            }
        }
        cache.setObject(Box(result), forKey: cacheKey)
        return result
    }
}

/// AppKit `NSImageView` wrapper with transparent background and Reduce Motion-aware animation control.
struct BorderlessAnimatedNSImageView: NSViewRepresentable {
    let image: NSImage
    let animates: Bool
    let scaling: NSImageScaling

    func makeNSView(context _: Context) -> NSImageView {
        let view = NSImageView()
        view.imageFrameStyle = .none
        view.wantsLayer = true
        view.layer?.backgroundColor = NSColor.clear.cgColor
        view.imageScaling = scaling
        view.animates = animates
        view.canDrawSubviewsIntoLayer = true
        view.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        view.setContentCompressionResistancePriority(.defaultLow, for: .vertical)
        if !animates { image.showFirstFrame() }
        view.image = image
        return view
    }

    func updateNSView(_ nsView: NSImageView, context _: Context) {
        nsView.imageFrameStyle = .none
        nsView.layer?.backgroundColor = NSColor.clear.cgColor
        nsView.imageScaling = scaling
        nsView.image = image
        nsView.animates = animates
        // Holding still means the first frame, not wherever the animation stopped.
        if !animates {
            image.showFirstFrame()
            nsView.needsDisplay = true
        }
    }
}

/// Borderless sticker attachment view (`StickerAttachment.tsx`): renders up to `160×160 pt` preserving aspect ratio
/// on a transparent background with no message bubble, resolves local media via `ThumbnailLoader.resolveMediaPath`,
/// and pauses animated stickers when macOS Reduce Motion is enabled.
public struct StickerAttachmentView: View {
    public static let maxDimension: CGFloat = 160

    public let message: TimelineMessage
    public let sticker: StickerAttachment
    public var onOpenLightbox: (String) -> Void

    private var motion = CourierMotion()
    @State private var loadedNSImage: NSImage?
    @State private var asyncCGImage: CGImage?

    public init(
        message: TimelineMessage,
        sticker: StickerAttachment,
        onOpenLightbox: @escaping (String) -> Void = { _ in }
    ) {
        self.message = message
        self.sticker = sticker
        self.onOpenLightbox = onOpenLightbox
    }

    /// Computes a proportional sticker frame constrained to `160×160 pt`.
    public static func displaySize(width: Int?, height: Int?) -> CGSize {
        guard let width, let height, width > 0, height > 0 else {
            return CGSize(width: 128, height: 128)
        }
        let scale = min(1.0, maxDimension / CGFloat(max(width, height)))
        return CGSize(
            width: max(48, (CGFloat(width) * scale).rounded()),
            height: max(48, (CGFloat(height) * scale).rounded())
        )
    }

    /// Returns whether animated sticker frames should play given the macOS Reduce Motion setting.
    public static func shouldAnimate(reduceMotion: Bool) -> Bool {
        !reduceMotion
    }

    /// Resolves the local file path for a sticker attachment using `ThumbnailLoader.resolveMediaPath`.
    public static func resolveLocalPath(
        message: TimelineMessage,
        sticker: StickerAttachment,
        dataDirectory: URL = EngineLocation.dataDirectory()
    ) -> String? {
        for candidate in [message.mediaPath, sticker.mediaURL, message.thumbnailPath] {
            if let path = ThumbnailLoader.resolveMediaPath(candidate, dataDirectory: dataDirectory),
               !path.isEmpty {
                return path
            }
        }
        return nil
    }

    private var frameSize: CGSize {
        Self.displaySize(width: sticker.width ?? message.width, height: sticker.height ?? message.height)
    }

    private var resolvedPath: String? {
        Self.resolveLocalPath(message: message, sticker: sticker)
    }

    public var body: some View {
        if message.showsMediaRemovedPlaceholder {
            RemovedMediaPlaceholderView(message: message)
        } else {
            stickerContent
        }
    }

    @ViewBuilder
    private var stickerContent: some View {
        let size = frameSize
        // Settings ▸ Appearance ▸ Animate avatars and emoji (until chosen, Reduce motion decides).
        let animate = motion.animatesAvatarsAndEmoji
        ZStack {
            if let nsImage = loadedNSImage {
                BorderlessAnimatedNSImageView(
                    image: nsImage,
                    animates: animate,
                    scaling: .scaleProportionallyUpOrDown
                )
                .frame(width: size.width, height: size.height)
            } else if let cgImage = asyncCGImage {
                Image(decorative: cgImage, scale: 2.0, orientation: .up)
                    .resizable()
                    .interpolation(.high)
                    .scaledToFit()
                    .frame(width: size.width, height: size.height)
            } else {
                VStack(spacing: 4) {
                    if let emoji = sticker.emoji, !emoji.isEmpty {
                        Text(verbatim: emoji)
                            .font(.system(size: 52))
                    } else {
                        Image(systemName: "face.smiling")
                            .font(.system(size: 36, weight: .medium))
                            .foregroundStyle(.secondary)
                    }
                    if !sticker.name.isEmpty {
                        Text(sticker.name)
                            .font(.caption2.weight(.medium))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(Color.primary.opacity(0.08)))
                    }
                }
                .frame(width: size.width, height: size.height)
            }
        }
        .frame(width: size.width, height: size.height)
        .contentShape(Rectangle())
        .onTapGesture {
            guard resolvedPath != nil else { return }
            onOpenLightbox(message.id)
        }
        .task(id: resolvedPath) {
            guard loadedNSImage == nil,
                  asyncCGImage == nil,
                  let path = resolvedPath else { return }
            let decoded = await Task.detached(priority: .utility) { () -> NSImage? in
                guard FileManager.default.fileExists(atPath: path) else { return nil }
                return NSImage(contentsOfFile: path)
            }.value
            if let decoded {
                loadedNSImage = decoded
            } else {
                asyncCGImage = await ThumbnailLoader.shared.thumbnail(atPath: path)?.image
            }
        }
        .help(sticker.name.isEmpty ? String(localized: "Sticker") : sticker.name)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(sticker.name.isEmpty ? String(localized: "Sticker") : sticker.name)
        .accessibilityAddTraits(.isImage)
    }
}

/// Looping GIF attachment view (`GIFAttachment.tsx` / `GifVideo.tsx`): renders inside a rounded `12 pt` media frame
/// with a top-leading `"GIF"` pill badge, loops silently, resolves local media via `ThumbnailLoader.resolveMediaPath`,
/// and pauses when macOS Reduce Motion is enabled.
public struct GIFAttachmentView: View {
    public static let cornerRadius: CGFloat = 12

    public let message: TimelineMessage
    public let gif: GIFAttachment
    public var onPopOutPiP: () -> Void
    public var onOpenLightbox: (String) -> Void

    private var motion = CourierMotion()
    /// Pointed at or clicked: a GIF that does not autoplay plays while pointed at, and from a click.
    @State private var interaction = GIFInteraction()
    @State private var loadedNSImage: NSImage?
    @State private var asyncCGImage: CGImage?
    /// Set once the header size is read, so the view draws again at it.
    @State private var learnedSize: CGSize?
    @State private var loadFailed = false

    public init(
        message: TimelineMessage,
        gif: GIFAttachment,
        onPopOutPiP: @escaping () -> Void = {},
        onOpenLightbox: @escaping (String) -> Void = { _ in }
    ) {
        self.message = message
        self.gif = gif
        self.onPopOutPiP = onPopOutPiP
        self.onOpenLightbox = onOpenLightbox
    }

    /// Returns whether GIF playback should loop automatically given the macOS Reduce Motion setting.
    public static func shouldAnimate(reduceMotion: Bool) -> Bool {
        !reduceMotion
    }

    /// Resolves the local file path for a GIF attachment using `ThumbnailLoader.resolveMediaPath`.
    public static func resolveLocalPath(
        message: TimelineMessage,
        gif: GIFAttachment,
        dataDirectory: URL = EngineLocation.dataDirectory()
    ) -> String? {
        for candidate in [message.mediaPath, gif.mediaURL, message.thumbnailPath] {
            if let path = ThumbnailLoader.resolveMediaPath(candidate, dataDirectory: dataDirectory),
               !path.isEmpty {
                return path
            }
        }
        return nil
    }

    private var isVideoGIF: Bool {
        message.kind == .video || (gif.mimeType?.lowercased().hasPrefix("video/") == true)
    }

    private var resolvedPath: String? {
        Self.resolveLocalPath(message: message, gif: gif)
    }

    private func frameSize(for nsImage: NSImage?) -> CGSize {
        let imageWidth = nsImage.flatMap { $0.size.width > 0 ? Int($0.size.width.rounded()) : nil }
        let imageHeight = nsImage.flatMap { $0.size.height > 0 ? Int($0.size.height.rounded()) : nil }
        // A bridged GIF without a wire size: the header size read off the main thread (and announced to the timeline,
        // which re-measures the row), before the picture has decoded.
        let disk = ImagePixelSizeReader.cachedSize(ofFirstReadable: [message.mediaPath, message.thumbnailPath])
        return EnhancedImageView.proportionalSize(
            width: gif.width ?? message.width ?? imageWidth ?? disk.map { Int($0.width) },
            height: gif.height ?? message.height ?? imageHeight ?? disk.map { Int($0.height) },
            longestSide: EnhancedImageView.longestSide,
            fallback: CGSize(width: 260, height: 180)
        )
    }

    public var body: some View {
        if message.showsMediaRemovedPlaceholder {
            RemovedMediaPlaceholderView(message: message)
        } else {
            gifContent
        }
    }

    @ViewBuilder
    private var gifContent: some View {
        let size = frameSize(for: loadedNSImage)
        let autoplays = motion.autoplaysGIFs
        let animate = interaction.plays(autoplay: autoplays)
        ZStack(alignment: .topLeading) {
            if isVideoGIF {
                InlineVideoPlayer(
                    messageID: message.id,
                    roomID: message.roomID,
                    mediaPath: resolvedPath ?? message.mediaPath,
                    thumbnailPath: message.thumbnailPath,
                    blurhash: message.blurhash,
                    width: gif.width ?? message.width,
                    height: gif.height ?? message.height,
                    durationMS: message.durationMS,
                    isGIF: true,
                    autoplaysGIF: autoplays,
                    onPopOutPiP: onPopOutPiP,
                    onOpenLightbox: { onOpenLightbox(message.id) },
                    initialIsPlaying: animate,
                    initialIsMuted: true
                )
            } else if let nsImage = loadedNSImage {
                BorderlessAnimatedNSImageView(
                    image: nsImage,
                    animates: animate,
                    scaling: .scaleProportionallyUpOrDown
                )
                .frame(width: size.width, height: size.height)
                .contentShape(Rectangle())
                .onTapGesture {
                    // A GIF holding still plays on a click; one that is playing opens the viewer.
                    if interaction.click(autoplay: autoplays) { onOpenLightbox(message.id) }
                }
            } else if let cgImage = asyncCGImage {
                Image(decorative: cgImage, scale: 2.0, orientation: .up)
                    .resizable()
                    .scaledToFill()
                    .frame(width: size.width, height: size.height)
                    .clipped()
                    .contentShape(Rectangle())
                    .onTapGesture {
                        onOpenLightbox(message.id)
                    }
            } else {
                EnhancedImageView(
                    message: message,
                    forceBlurHashPlaceholder: !loadFailed,
                    forceErrorState: loadFailed,
                    onOpenLightbox: onOpenLightbox
                )
            }

            Text(verbatim: "GIF")
                .font(.caption2.weight(.bold))
                .foregroundStyle(.white)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(Capsule().fill(Color.black.opacity(0.68)))
                .padding(8)
                .allowsHitTesting(false)

            // A picture GIF holding still says it can be played (a video GIF draws its own badge).
            if !isVideoGIF, loadedNSImage != nil, GIFPlayback.showsPlayBadge(autoplay: autoplays, playing: animate) {
                GIFPlayBadge()
                    .frame(width: size.width, height: size.height)
            }
        }
        .frame(width: size.width, height: size.height)
        .clipShape(RoundedRectangle(cornerRadius: Self.cornerRadius, style: .continuous))
        .onHover { interaction.pointer(isInside: $0) }
        .task(id: resolvedPath) {
            guard !isVideoGIF,
                  loadedNSImage == nil,
                  asyncCGImage == nil else { return }
            guard let path = resolvedPath else {
                if !message.mediaPath.isEmpty { loadFailed = true }
                return
            }
            if (gif.width ?? message.width ?? 0) <= 0 || (gif.height ?? message.height ?? 0) <= 0 {
                // Posts didLearnSizeNotification, so a table timeline re-measures this row; this view redraws at the size.
                if let read = await ImagePixelSizeReader.shared.size(ofFirstReadable: [message.mediaPath, message.thumbnailPath]) {
                    learnedSize = read
                }
            }
            let decoded = await runDetachedCancellable { () -> NSImage? in
                guard !Task.isCancelled, FileManager.default.fileExists(atPath: path) else { return nil }
                return NSImage(contentsOfFile: path)
            }
            // Cancelled (the view went away or its path changed): nothing to set.
            guard !Task.isCancelled else { return }
            if let decoded {
                loadedNSImage = decoded
            } else if let cg = await ThumbnailLoader.shared.thumbnail(atPath: path)?.image {
                guard !Task.isCancelled else { return }
                asyncCGImage = cg
            } else {
                loadFailed = true
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(gif.caption ?? (message.fileName.isEmpty ? String(localized: "GIF") : message.fileName))
    }
}


/// The yellow tint behind the message a chat was opened at (a search result, a jump to a quoted message). It fades in
/// to 40% of the tint over the first 20% of `JumpHighlightMotion.totalDuration` (0.3 s, ease-out) and out over the
/// rest (1.2 s, ease-out). Under Reduce Motion it is at its peak at once and goes when the model clears the
/// highlight: no ramp. A row that is reused for another message starts over.
struct JumpHighlightTint: View {
    let isHighlighted: Bool
    /// The message the row shows now.
    let rowID: String
    /// Tests: stands in for the system's Reduce Motion setting.
    var reduceMotionOverride: Bool?
    /// How long the tint takes to come in (and how long it waits before going) and to go. `JumpHighlightMotion`'s
    /// unless a test shortens them.
    var fadeInDuration: TimeInterval
    var fadeOutDuration: TimeInterval

    @Environment(\.accessibilityReduceMotion) private var accessibilityReduceMotion
    /// The tint, relative to `JumpHighlightMotion.baseTintOpacity`.
    @State private var tint: Double = 0
    @State private var task: Task<Void, Never>?

    init(
        isHighlighted: Bool,
        rowID: String,
        reduceMotionOverride: Bool? = nil,
        fadeInDuration: TimeInterval = JumpHighlightMotion.fadeInDuration,
        fadeOutDuration: TimeInterval = JumpHighlightMotion.fadeOutDuration
    ) {
        self.isHighlighted = isHighlighted
        self.rowID = rowID
        self.reduceMotionOverride = reduceMotionOverride
        self.fadeInDuration = fadeInDuration
        self.fadeOutDuration = fadeOutDuration
    }

    private var reduceMotion: Bool {
        reduceMotionOverride ?? (accessibilityReduceMotion || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion)
    }

    var body: some View {
        RoundedRectangle(cornerRadius: 8)
            .fill(Color.yellow.opacity(JumpHighlightMotion.baseTintOpacity * tint))
            .onChange(of: isHighlighted, initial: true) { _, on in start(on) }
            .onChange(of: rowID) { _, _ in start(isHighlighted) }
            .onDisappear { stop() }
    }

    private func stop() {
        task?.cancel()
        task = nil
    }

    private func start(_ on: Bool) {
        stop()
        guard on else {
            tint = 0
            return
        }
        guard JumpHighlightMotion.rampsTint(reduceMotion: reduceMotion) else {
            tint = JumpHighlightMotion.peakTintFraction
            return
        }
        tint = 0
        task = Task { @MainActor in
            await Task.yield()
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: fadeInDuration)) {
                tint = JumpHighlightMotion.peakTintFraction
            }
            let fadeInMS = Int((fadeInDuration * 1000).rounded())
            try? await Task.sleep(for: .milliseconds(fadeInMS))
            guard !Task.isCancelled else { return }
            withAnimation(.easeOut(duration: fadeOutDuration)) {
                tint = 0
            }
            task = nil
        }
    }
}
