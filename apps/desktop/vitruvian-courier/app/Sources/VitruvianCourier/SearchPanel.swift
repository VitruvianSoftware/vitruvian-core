// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import AppKit
import VitruvianCourierCore
import SwiftUI

/// ⌘K over the main window (01 §12): a light dim, and the panel centred near the top. Clicking the dim closes it.
struct SearchOverlay: View {
    @ObservedObject var search: SearchModel
    @ObservedObject var inbox: InboxModel
    @ObservedObject var composerPreferences: ComposerPreferences = ComposerPreferences()
    /// Where the chord for searching in the open chat is kept.
    @ObservedObject var hotkeys: HotkeyRegistry = HotkeyRegistry()
    var openChatRoomID: String? = nil
    var openChatDisplayTitle: String? = nil
    var onOpenCommandBar: ((String) -> Void)? = nil

    var body: some View {
        GeometryReader { proxy in
            ZStack(alignment: .top) {
                Color.black.opacity(0.18)
                    .contentShape(Rectangle())
                    .onTapGesture { search.close() }
                    .accessibilityHidden(true)
                SearchPanel(
                    search: search,
                    inbox: inbox,
                    composerPreferences: composerPreferences,
                    hotkeys: hotkeys,
                    maxHeight: proxy.size.height * 0.7,
                    openChatRoomID: openChatRoomID,
                    openChatDisplayTitle: openChatDisplayTitle,
                    onOpenCommandBar: onOpenCommandBar
                )
                    .padding(.top, max(16, proxy.size.height * 0.06))
            }
        }
    }
}

/// The search field, the filter bar and the sections, with what the panel says when it has no rows.
struct SearchPanel: View {
    @ObservedObject var search: SearchModel
    @ObservedObject var inbox: InboxModel
    @ObservedObject var composerPreferences: ComposerPreferences = ComposerPreferences()
    @ObservedObject var hotkeys: HotkeyRegistry = HotkeyRegistry()
    /// 70% of the window's height: the panel grows with its rows up to this.
    let maxHeight: CGFloat
    var openChatRoomID: String? = nil
    var openChatDisplayTitle: String? = nil
    var onOpenCommandBar: ((String) -> Void)? = nil
    @State private var rowsHeight: CGFloat = 0
    @Environment(\.redactNamesAndPictures) private var isRedacted

    static let width: CGFloat = 640

    /// Under the messages found. There is no way to ask a network for older messages from here: the engine searches
    /// what it has stored, and a chat's older pages are stored ones too. History a network sends later is stored and
    /// searched then.
    static var onThisMacFooter: String {
        String(localized: "Only messages on this Mac are searched. Older messages appear as each network sends them.",
               comment: "Under the Messages section of search: what search covers.")
    }
    /// What the field, the filter bar and the quiet line take above the rows, about.
    private static let chromeHeight: CGFloat = 112
    /// The "Press ⌘F to search in …" line.
    private static let offerHeight: CGFloat = 34

    private var resolvedScopeName: String? {
        guard let raw = SearchScopePresentation.displayName(
            scopeRoomID: search.scopeRoomID,
            scopeRow: search.scope,
            inbox: inbox,
            openChatRoomID: openChatRoomID,
            openChatDisplayTitle: openChatDisplayTitle
        ) else { return nil }
        return SearchRedaction.chatTitle(raw, redacted: isRedacted)
    }

    private var controls: SearchPanelControls {
        SearchPanelControls.resolve(
            isScopedToChat: search.isScoped,
            hasAccounts: !inbox.linkedNetworks.isEmpty,
            filters: search.filters,
            hasCommandBarAction: onOpenCommandBar != nil
        )
    }

    var body: some View {
        VStack(spacing: 0) {
            fieldRow
            SearchFilterBar(search: search, accounts: inbox.linkedNetworks)
                .padding(.horizontal, 14)
                .padding(.bottom, 10)
            Divider()
            if let offer = inChatOffer {
                InChatOfferRow(offer: offer, isSelected: search.selection == SearchModel.inChatItemID) {
                    search.searchInOpenChat()
                }
            }
            if !search.complete, search.phase == .results {
                Text(String(localized: "Still adding older messages to search. Some results may be missing."))
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 16)
                    .padding(.top, 8)
            }
            if let notice = search.notice {
                SearchNoticeView(notice: notice, clearFilters: search.clearFilters, retry: search.retry,
                                 scopeName: resolvedScopeName)
                if notice == .welcomeInChat {
                    RecentChatsList(
                        rows: recentChats,
                        displayTitle: { inbox.displayTitle(for: $0) }
                    ) { row in
                        search.close()
                        inbox.select(row.id)
                    }
                }
            } else {
                results
            }
        }
        .frame(width: Self.width)
        .courierSurface(.searchPanel(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.quaternary))
        .shadow(color: .black.opacity(0.25), radius: 18, y: 6)
        // A click on the panel itself isn't a click on the dim.
        .contentShape(RoundedRectangle(cornerRadius: 12))
        // Esc while a filter's menu or a button has the keyboard, as in the field.
        .onExitCommand { _ = search.escape() }
        // A chat renamed while the panel is open: its cached row gives way to the inbox's newer one.
        .onChange(of: inbox.rows) { _, _ in search.refreshHitRows(from: inbox.row(of:)) }
        .onChange(of: search.text) { _, newValue in
            if newValue.hasPrefix(">") {
                let forwarded = String(newValue.dropFirst()).trimmingCharacters(in: .whitespaces)
                search.text = ""
                search.close()
                onOpenCommandBar?(forwarded)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(String(localized: "Search"))
    }

    /// "Press ⌘F to search in <chat>", while a chat is open and the panel searches every chat.
    private var inChatOffer: SearchInChatOffer? {
        guard let roomID = search.inChatOfferRoomID else { return nil }
        // The list's row, else the one read for the panel: an archived or old chat may not be in the list.
        let raw = inbox.chatTitle(forRoomID: roomID, fetchedRow: search.hitRows[roomID]) ?? ""
        let title = raw.isEmpty ? "" : SearchRedaction.chatTitle(raw, redacted: isRedacted)
        return SearchInChatOffer.make(roomID: roomID, title: title, hotkeys: hotkeys)
    }

    /// The chats most recently active, for the empty in-chat search (not the chat searched in).
    private var recentChats: [InboxRow] {
        Array(inbox.rows.filter { $0.roomID != search.scope?.roomID }.prefix(5))
    }

    // MARK: The field

    private var fieldRow: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.title3)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            if let scopeName = resolvedScopeName {
                ScopeChip(name: scopeName, remove: search.removeScope)
            }
            SearchField(text: $search.text, placeholder: placeholder, command: command)
                .frame(height: 24)
            if controls.showsCommandsChip, let onOpenCommandBar {
                Button {
                    let current = search.text
                    search.close()
                    onOpenCommandBar(current)
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "command")
                            .font(.system(size: 10, weight: .semibold))
                        Text(String(localized: "Commands ⌘J"))
                            .font(.system(size: 11, weight: .medium))
                    }
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(
                        Capsule()
                            .fill(Color.primary.opacity(0.07))
                    )
                }
                .buttonStyle(.plain)
                .help(String(localized: "Switch to Command Bar (⌘J)"))
                .accessibilityIdentifier("search.switchToCommandBar")
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    private var placeholder: String {
        search.scope == nil ? String(localized: "Search chats, people and messages")
            : String(localized: "Search this chat")
    }

    /// The panel's keys, as the field reads them: typing always goes to the field.
    private func command(_ command: SearchFieldCommand) -> Bool {
        switch command {
        case .up: search.moveSelection(-1)
        case .down: search.moveSelection(1)
        case .nextSection: search.moveSection(1)
        case .previousSection: search.moveSection(-1)
        case .open: search.activate()
        case .escape: _ = search.escape()
        case .deleteOnEmpty:
            guard search.scope != nil else { return false }
            search.removeScope()
        case .clear: search.text = ""
        }
        return true
    }

    // MARK: The sections

    private var results: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(search.sections) { section in
                        SearchSectionView(search: search, section: section, inbox: inbox,
                                          composerPreferences: composerPreferences,
                                          linesAfter: linesAfter(section))
                    }
                }
                .padding(.vertical, 8)
                .background {
                    GeometryReader { geometry in
                        Color.clear.preference(key: RowsHeightKey.self, value: geometry.size.height)
                    }
                }
            }
            .frame(height: min(rowsHeight, max(120, maxHeight - Self.chromeHeight
                                                     - (inChatOffer == nil ? 0 : Self.offerHeight))))
            .onPreferenceChange(RowsHeightKey.self) { rowsHeight = $0 }
            .onChange(of: search.selection) { _, id in
                guard let id else { return }
                proxy.scrollTo(id)
            }
        }
    }

    /// The lines under a section: "Type one more letter…" under the people found, and the 100-chats limit.
    private func linesAfter(_ section: SearchSection) -> [String] {
        var lines: [String] = []
        if section.kind == .chats, section.items.count >= SearchModel.moreChats {
            lines.append(String(localized: "Showing the first \(SearchModel.moreChats) chats. Type more to narrow it down."))
        }
        if search.needsMoreLettersUnderChats,
           section.kind == search.sections.last(where: { [.chats, .inGroups].contains($0.kind) })?.kind {
            lines.append(String(localized: "Type one more letter to search messages."))
        }
        return lines
    }
}

private struct RowsHeightKey: PreferenceKey {
    static let defaultValue: CGFloat = 0
    static func reduce(value: inout CGFloat, nextValue: () -> CGFloat) { value = max(value, nextValue()) }
}

/// "Press ⌘F to search in <chat>": the line above the rows. Return on it, or a click, searches that chat.
private struct InChatOfferRow: View {
    let offer: SearchInChatOffer
    let isSelected: Bool
    let action: () -> Void
    @Environment(\.themeAccentColor) private var themeAccent

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: "text.magnifyingglass")
                    .foregroundStyle(.secondary)
                    .frame(width: 20)
                    .accessibilityHidden(true)
                Text(verbatim: offer.text)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 7).fill(isSelected ? themeAccent.opacity(0.18) : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 6)
        .padding(.top, 6)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        .accessibilityIdentifier("search.inChatOffer")
    }
}

/// "In: <chat> ×": the chat searched in. × (or ⌫ in an empty field) searches every chat again.
private struct ScopeChip: View {
    let name: String
    let remove: () -> Void
    @Environment(\.themeAccentColor) private var themeAccent

    var body: some View {
        HStack(spacing: 4) {
            Text(String(localized: "In: \(name)"))
                .lineLimit(1)
                .truncationMode(.tail)
            Button(action: remove) {
                Image(systemName: "xmark")
                    .font(.caption2.weight(.bold))
            }
            .buttonStyle(.borderless)
            .help(String(localized: "Search every chat"))
            .accessibilityLabel(String(localized: "Search every chat"))
        }
        .font(.callout.weight(.medium))
        .foregroundStyle(Color.white)
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(Capsule().fill(themeAccent))
        .frame(maxWidth: 220, alignment: .leading)
        .fixedSize()
    }
}

/// One section: its title row, its rows (media in a grid of four), Show more, and the lines under it.
private struct SearchSectionView: View {
    @ObservedObject var search: SearchModel
    let section: SearchSection
    let inbox: InboxModel
    @ObservedObject var composerPreferences: ComposerPreferences = ComposerPreferences()
    let linesAfter: [String]

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            titleRow
            if section.kind == .media {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 4), spacing: 6) {
                    ForEach(section.items) { item in
                        if case let .message(hit) = item {
                            MediaCell(
                                hit: hit,
                                chatTitle: inbox.chatTitle(for: hit, fetchedRow: search.hitRows[hit.roomID]),
                                isSelected: search.selection == item.id,
                                scopedToSingleChat: search.isScopedToSingleChat,
                                composerPreferences: composerPreferences
                            )
                                .id(item.id)
                                .onTapGesture { open(item) }
                        }
                    }
                }
                .padding(.horizontal, 10)
            } else {
                ForEach(Array(section.items.enumerated()), id: \.element.id) { index, item in
                    if index == section.partialMatchesStart {
                        PartialMatchesDivider()
                    }
                    SearchRowView(item: item, isSelected: search.selection == item.id,
                                  networkName: inbox.networkName,
                                  chatTitle: { inbox.chatTitle(for: $0, fetchedRow: search.hitRows[$0.roomID]) },
                                  isBookmark: section.kind == .bookmarks,
                                  scopedToSingleChat: search.isScopedToSingleChat,
                                  isSnoozed: { inbox.preferences.snooze.isSnoozed($0) },
                                  composerPreferences: composerPreferences)
                        .id(item.id)
                        .contentShape(Rectangle())
                        .onTapGesture { open(item) }
                }
            }
            if section.canShowMore {
                Button(String(localized: "Show more")) { Task { await search.showMore(section.kind) } }
                    .buttonStyle(.borderless)
                    .font(.callout)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 4)
            }
            ForEach(linesAfter, id: \.self) { line in
                quietLine(line)
            }
            if section.kind == .messages {
                // The counterpart of 01 §12's limit line, in Vitruvian Courier's words.
                quietLine(SearchPanel.onThisMacFooter)
            }
        }
        .padding(.bottom, 6)
    }

    private var titleRow: some View {
        HStack {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 8)
            switch section.kind {
            case .recentSearches:
                Button(String(localized: "Clear Recent Searches"), action: search.clearRecentSearches)
                    .buttonStyle(.borderless)
                    .font(.caption)
            case .messages:
                Button(search.filters.partial ? String(localized: "Hide partial matches")
                    : String(localized: "Show partial matches")) {
                    search.filters.partial.toggle()
                }
                .buttonStyle(.routineLink)
                .font(.caption)
                .help(String(localized: "Also list messages that have some of the words, after those with all of them."))
            default:
                EmptyView()
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .padding(.bottom, 2)
    }

    private var title: String {
        switch section.kind {
        case .recent: String(localized: "Recent")
        case .lastArchived: String(localized: "Last archived")
        case .recentSearches: String(localized: "Recent searches")
        case .chats: String(localized: "Chats")
        case .inGroups: String(localized: "In groups")
        case .bookmarks: String(localized: "Bookmarks")
        case .media: String(localized: "Media")
        case .messages: String(localized: "Messages")
        }
    }

    private func quietLine(_ text: String) -> some View {
        Text(text)
            .font(.caption)
            .foregroundStyle(.tertiary)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 16)
            .padding(.top, 4)
    }

    /// A click opens the row, as Return does.
    private func open(_ item: SearchItem) {
        search.select(item.id)
        search.activate()
    }
}

/// Where the messages with only some of the words begin.
private struct PartialMatchesDivider: View {
    var body: some View {
        HStack(spacing: 8) {
            Rectangle().fill(.quaternary).frame(height: 1)
            Text(String(localized: "Partial matches"))
                .font(.caption2.weight(.medium))
                .foregroundStyle(.secondary)
            Rectangle().fill(.quaternary).frame(height: 1)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}

/// What the panel says in place of its rows, in Vitruvian Courier's words.
struct SearchNoticeView: View {
    let notice: SearchNotice
    let clearFilters: () -> Void
    let retry: () -> Void
    /// The chat a ⌘F search is in, when it has a name to say.
    var scopeName: String? = nil

    var body: some View {
        VStack(spacing: 8) {
            switch notice {
            case .welcome:
                line(String(localized: "Find any chat, person or message on this Mac."))
            case .welcomeInChat:
                if let scopeName, !scopeName.isEmpty {
                    line(String(localized: "Press ⌘F to search your conversation in \(scopeName)",
                                comment: "Search panel inside one chat (⌘F), before typing, with no recent searches."))
                } else {
                    line(String(localized: "Search this chat’s messages.",
                                comment: "Search panel inside one chat (⌘F), before typing, with no recent searches."))
                }
            case .searching:
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    line(String(localized: "Searching…"))
                }
            case let .noMatches(text):
                Text(String(localized: "No matches for “\(text)”"))
                    .font(.headline)
                    .lineLimit(2)
                    .multilineTextAlignment(.center)
                line(String(localized: "Check the spelling, or try fewer words."))
            case .nothingMatchesFilters:
                Text(String(localized: "Nothing matches these filters."))
                    .font(.headline)
                Button(String(localized: "Clear Filters"), action: clearFilters)
            case .emojiOnly:
                line(String(localized: "Search for a word or a name. Emoji and punctuation aren’t searched."))
            case .needMoreLetters:
                line(String(localized: "Type one more letter to search messages."))
            case .failed:
                Text(String(localized: "Search isn’t working right now."))
                    .font(.headline)
                Button(String(localized: "Try Again"), action: retry)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 24)
        .padding(.vertical, 28)
        .accessibilityElement(children: .contain)
    }

    private func line(_ text: String) -> some View {
        Text(text)
            .foregroundStyle(Color.primary.opacity(0.7))
            .multilineTextAlignment(.center)
    }
}

/// "Recent chats" under the empty in-chat search: a click opens the chat.
struct RecentChatsList: View {
    let rows: [InboxRow]
    var displayTitle: (InboxRow) -> String = { $0.displayTitle }
    let open: (InboxRow) -> Void

    var body: some View {
        if !rows.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                Text(String(localized: "Recent chats"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 16)
                    .padding(.bottom, 4)
                ForEach(rows, id: \.id) { row in
                    Button { open(row) } label: {
                        let resolved = PhoneNumberFormat.display(displayTitle(row))
                        HStack(spacing: 10) {
                            ChatAvatar(row: row, size: 28).frame(width: 28, height: 28)
                            Text(resolved.isEmpty ? String(localized: "Unnamed chat") : resolved)
                                .lineLimit(1)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 3)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.bottom, 12)
        }
    }
}

// MARK: - The field

/// What a key in the search field asks the panel for.
enum SearchFieldCommand {
    /// ↑ and ⌃P; ↓ and ⌃N.
    case up, down
    /// Tab, ⇧Tab.
    case nextSection, previousSection
    /// Return.
    case open
    /// Esc.
    case escape
    /// ⌫ with nothing typed.
    case deleteOnEmpty
    /// ⌘⌫.
    case clear
}

/// A one-line field that keeps the keyboard while the panel is up, and hands the panel's keys to it. The field
/// editor turns the keys into commands (⌃P and ⌃N are moveUp: and moveDown: there, ⌘⌫ deleteToBeginningOfLine:),
/// so each key is read once, as the system's key bindings name it.
struct SearchField: NSViewRepresentable {
    @Binding var text: String
    let placeholder: String
    /// True when the panel took the key.
    let command: (SearchFieldCommand) -> Bool

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSTextField {
        let field = FocusedTextField()
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = .systemFont(ofSize: 17)
        field.usesSingleLineMode = true
        field.cell?.lineBreakMode = .byTruncatingTail
        field.cell?.isScrollable = true
        field.placeholderString = placeholder
        field.setAccessibilityLabel(placeholder)
        field.delegate = context.coordinator
        field.stringValue = text
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.parent = self
        // Only when it differs: setting it moves the caret, and would end a character being composed.
        if field.stringValue != text, (field.currentEditor() as? NSTextView)?.hasMarkedText() != true {
            field.stringValue = text
        }
        if field.placeholderString != placeholder {
            field.placeholderString = placeholder
            field.setAccessibilityLabel(placeholder)
        }
    }

    @MainActor
    final class Coordinator: NSObject, NSTextFieldDelegate {
        var parent: SearchField

        init(_ parent: SearchField) {
            self.parent = parent
        }

        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSTextField else { return }
            if parent.text != field.stringValue { parent.text = field.stringValue }
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            // While a character is still being composed, the keys belong to the input method.
            guard !textView.hasMarkedText() else { return false }
            switch selector {
            case #selector(NSResponder.moveUp(_:)): return parent.command(.up)
            case #selector(NSResponder.moveDown(_:)): return parent.command(.down)
            case #selector(NSResponder.insertTab(_:)): return parent.command(.nextSection)
            case #selector(NSResponder.insertBacktab(_:)): return parent.command(.previousSection)
            case #selector(NSResponder.insertNewline(_:)): return parent.command(.open)
            // Esc; left to the field editor it would open the word-completion list.
            case #selector(NSResponder.cancelOperation(_:)), #selector(NSResponder.complete(_:)):
                return parent.command(.escape)
            case #selector(NSResponder.deleteBackward(_:)):
                return textView.string.isEmpty ? parent.command(.deleteOnEmpty) : false
            case #selector(NSResponder.deleteToBeginningOfLine(_:)):
                return parent.command(.clear)
            default:
                return false
            }
        }
    }
}

/// Takes the keyboard as soon as it is in a window, so the panel opens ready to type, and gives it back when the
/// panel closes: to what had it before (the composer, the chat list), else the composer when a chat is open, else
/// the chat list. Without that, the window itself keeps the keyboard: typing beeps and the list's keys do nothing.
private final class FocusedTextField: NSTextField {
    private weak var previousResponder: NSResponder?

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        guard let window else { return }
        previousResponder = window.firstResponder
        DispatchQueue.main.async { [weak self] in
            guard let self, self.window === window else { return }
            window.makeFirstResponder(self)
        }
    }

    override func viewWillMove(toWindow newWindow: NSWindow?) {
        if newWindow == nil, let window { giveKeyboardBack(in: window) }
        super.viewWillMove(toWindow: newWindow)
    }

    private func giveKeyboardBack(in window: NSWindow) {
        // Only while the keyboard is still the panel's: something else may have taken it (a chat opened, say).
        let current = window.firstResponder
        let isOurs = current === self || current === window
            || (current as? NSTextView).map { $0.isFieldEditor && $0.delegate === self } == true
        guard isOurs else { return }
        if let previous = previousResponder, previous !== window, previous !== self,
           (previous as? NSView)?.window === window, window.makeFirstResponder(previous) {
            return
        }
        guard let content = window.contentView else { return }
        if let composer = Self.first(PlainTextView.self, in: content), window.makeFirstResponder(composer) { return }
        if let list = Self.first(NSTableView.self, in: content) { window.makeFirstResponder(list) }
    }

    /// The first view of a type under `view`, depth first.
    private static func first<T: NSView>(_ type: T.Type, in view: NSView) -> T? {
        for subview in view.subviews {
            if let match = subview as? T { return match }
            if let match = first(type, in: subview) { return match }
        }
        return nil
    }
}
