// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// A key a menu item shows, which the view turns into the system's shortcut.
public enum MenuKey: Equatable, Sendable, CaseIterable {
    case commandT, commandR, commandDown, commandC, commandShiftH, commandShiftF

    /// As the menu writes it.
    public var symbols: String {
        switch self {
        case .commandT: "⌘T"
        case .commandR: "⌘R"
        case .commandDown: "⌘↓"
        case .commandC: "⌘C"
        case .commandShiftH: "⌘⇧H"
        case .commandShiftF: "⌘⇧F"
        }
    }

    /// Corresponding `HotkeyRegistry` ID when the menu key maps to a customizable shortcut.
    public var hotkeyID: String? {
        switch self {
        case .commandT: "Message: Edit"
        case .commandR: "Message: Quote & Reply"
        case .commandDown: "Show Replies"
        case .commandC: nil
        case .commandShiftH: "Message: Open First Link"
        case .commandShiftF: "Message: Forward"
        }
    }
}

/// One line of a message's menu.
public struct MessageMenuItem: Equatable, Sendable, Identifiable {
    public enum Command: Equatable, Sendable {
        case action(MessageAction)
        /// Show Replies, on a thread's root: opens the thread pane.
        case showReplies
        /// Follow Thread (`follow`) or Unfollow Thread, on a thread's root. Kept on this Mac only.
        case followThread(follow: Bool)
        /// Copies a scrubbed JSON summary of the message's metadata to the clipboard.
        case copyMessageDetails
        /// Opens the Report a Problem sheet pre-filled with this message's room and event ID.
        case reportProblem
        /// Translates the message inline into the default response language (`MessageTranslations.tsx`).
        case translate
        /// Translates the message inline into a specific target language.
        case translateTo(String)
        /// Opens a flight number's live page ("Track Flight UA 123"). The address is the command's own.
        case trackFlight(URL)
        /// Summarizes the article behind the message's first link, in a panel under its card (`ArticleSummaryModel`).
        case summarizeLink
        /// Transcribes a voice note inline below its waveform (`VoiceNoteTranscriptStore`).
        case transcribeVoiceNote
        /// Speaks the message aloud via Vitruvian Speaker (`--say`) or this Mac's voice (`AVSpeechSynthesizer`).
        case readAloud
        /// Opens the "Edit with AI…" sheet for a photo (`PhotoEditSheet`). It never sends the result.
        case editPhoto
        /// Groups secondary message actions into a "More" submenu.
        case more
        /// A line that only says something ("Sent 14:02"), always greyed.
        case info
    }

    public let command: Command
    public let title: String
    public let key: MenuKey?
    public let isEnabled: Bool
    /// Why it is greyed, for an action the chat shows greyed; for Mark as Unread, what it does.
    public let help: String?
    public let children: [MessageMenuItem]

    public init(
        command: Command,
        title: String,
        key: MenuKey? = nil,
        isEnabled: Bool,
        help: String? = nil,
        children: [MessageMenuItem] = []
    ) {
        self.command = command
        self.title = title
        self.key = key
        self.isEnabled = isEnabled
        self.help = help
        self.children = children
    }

    public var id: String { "\(command)|\(title)" }
}

/// What a message's menu shows (02 §3.4.2, trimmed top level with secondary items in a "More" submenu), in at most
/// five sections a divider apart. Only what applies to the message is in it, and an empty section is left out:
///   1. Reply… (⌘R) or Reply in Thread…; Reply Privately… (others' messages in a group); Show Replies (⌘↓, on a
///      thread's root); React…; Edit… (⌘T)
///   2. Copy (⌘C); Forward… (⌘⇧F)
///   3. Bookmark / Remove Bookmark; Mark as Unread ("From this message. On this Mac only."); Mark as played;
///      More ▸ (Copy with Timestamp, Insert as Draft, Open Link, Track Flight UA 123, Summarize Link, Edit with AI… (on a photo, when AI
///      is on), Read Aloud, Transcribe, Translate, Translate Into…, Edit History, Report a Problem…, Copy Message Details)
///   4. Unsend; Delete for Me… (or "Delete from This Mac and Your Phone…")
///   5. greyed lines: "Sent …" or "Received …", and "Disappears in …"
/// An action the chat shows greyed is there, off, with why (`Unavailable.reason`).
public enum MessageMenu {
    /// The most "Track Flight" lines one message's menu has.
    public static let maximumFlightItems = 3

    /// - Parameters:
    ///   - available: what the message offers (`ConversationModel.availableActions(for:)`).
    ///   - disappearsIn: the countdown line ("Disappears in 1 hour"), when its timer runs.
    ///   - time: how the sent or received line writes the message's time.
    public static func sections(for message: TimelineMessage,
                                available: (actions: [MessageAction], unavailable: [Unavailable]),
                                features: ChatFeatures, disappearsIn: String?,
                                time: (Date) -> String,
                                includeDiagnostics: Bool = false,
                                isAIAvailable: Bool = false,
                                responseLanguage: String = "English",
                                translationLanguages: [String] = [],
                                canReadAloud: Bool = false,
                                isReadingAloud: Bool = false,
                                hasSummarizableLink: Bool = false,
                                canEditPhoto: Bool = false,
                                followsThread: Bool? = nil,
                                flights: [FlightNumber] = []) -> [[MessageMenuItem]] {
        let offered = Set(available.actions)
        let greyed = Dictionary(available.unavailable.map { ($0.action, $0.reason) }, uniquingKeysWith: { a, _ in a })

        func item(_ action: MessageAction) -> MessageMenuItem? {
            if offered.contains(action) {
                return MessageMenuItem(command: .action(action), title: title(of: action, features: features),
                                       key: key(of: action), isEnabled: true, help: help(of: action))
            }
            if let reason = greyed[action] {
                return MessageMenuItem(command: .action(action), title: title(of: action, features: features),
                                       key: key(of: action), isEnabled: false, help: reason)
            }
            return nil
        }

        // 1. Replying.
        var replying = [item(.reply), item(.replyInThread), item(.replyPrivately)].compactMap { $0 }
        if message.thread != nil, message.kind != .deleted, !message.isNote {
            replying.append(MessageMenuItem(command: .showReplies, title: String(localized: "Show Replies"),
                                            key: .commandDown, isEnabled: true, help: nil))
            // `followsThread` is nil while follows aren't kept: then there is nothing to offer.
            if let followsThread {
                replying.append(MessageMenuItem(
                    command: .followThread(follow: !followsThread),
                    title: followsThread ? String(localized: "Unfollow Thread") : String(localized: "Follow Thread"),
                    key: nil, isEnabled: true,
                    help: followsThread ? String(localized: "Stops notifying you about new replies. On this Mac only.")
                        : String(localized: "Notifies you about new replies. On this Mac only.")))
            }
        }
        replying += [item(.react), item(.edit)].compactMap { $0 }

        // 2. Taking the message somewhere else.
        let sharing = [item(.copy), item(.forward)].compactMap { $0 }

        // 3. Doing something with the message (plus secondary actions tucked into "More").
        var using = [item(.bookmark), item(.removeBookmark), item(.markUnread), item(.markAsPlayed)].compactMap { $0 }
        var moreItems = [item(.copyWithTimestamp), item(.insertAsDraft), item(.openFirstLink)].compactMap { $0 }
        // Track Flight: one line for each flight number in the message (the first few), on FlightAware.
        for flight in FlightNumbers.distinct(flights).prefix(maximumFlightItems) {
            moreItems.append(
                MessageMenuItem(
                    command: .trackFlight(flight.trackURL),
                    title: String(localized: "Track Flight \(flight.title)"),
                    key: nil,
                    isEnabled: true,
                    help: nil
                )
            )
        }
        // Summarize Link: only for a message with a link to an article, and with "Show link previews" on (the caller
        // says both in `hasSummarizableLink`). Greyed, with why, until an AI service is set up, as Translate is.
        if hasSummarizableLink {
            moreItems.append(
                MessageMenuItem(
                    command: .summarizeLink,
                    title: String(localized: "Summarize Link"),
                    key: nil,
                    isEnabled: isAIAvailable,
                    help: isAIAvailable ? nil : String(localized: "Set up AI in Settings")
                )
            )
        }
        if canEditPhoto {
            moreItems.append(
                MessageMenuItem(
                    command: .editPhoto,
                    title: String(localized: "Edit with AI…"),
                    key: nil,
                    isEnabled: true,
                    help: nil
                )
            )
        }
        if canReadAloud {
            moreItems.append(
                MessageMenuItem(
                    command: .readAloud,
                    title: isReadingAloud ? String(localized: "Reading Aloud…") : String(localized: "Read Aloud"),
                    key: nil,
                    isEnabled: !isReadingAloud,
                    help: nil
                )
            )
        }
        if message.kind == .voiceNote,
           !message.isNote,
           !message.showsMediaRemovedPlaceholder,
           message.statusLine?.hasGone ?? true
        {
            moreItems.append(
                MessageMenuItem(
                    command: .transcribeVoiceNote,
                    title: String(localized: "Transcribe"),
                    key: nil,
                    isEnabled: true,
                    help: nil
                )
            )
        }
        let diagnosable = includeDiagnostics && !message.isNote && message.statusLine != .queued
            && !(message.statusLine?.isWaiting ?? false)
        if diagnosable,
           !message.rich.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, message.kind != .deleted
        {
            let translateHelp = isAIAvailable ? nil : String(localized: "Set up AI in Settings")
            moreItems.append(
                MessageMenuItem(
                    command: .translate,
                    title: String(localized: "Translate"),
                    key: nil,
                    isEnabled: isAIAvailable,
                    help: translateHelp
                )
            )
            let otherLanguages = translationLanguages.filter { $0 != responseLanguage }
            if !otherLanguages.isEmpty {
                let children = otherLanguages.map { language in
                    MessageMenuItem(
                        command: .translateTo(language),
                        title: language,
                        key: nil,
                        isEnabled: isAIAvailable,
                        help: translateHelp
                    )
                }
                moreItems.append(
                    MessageMenuItem(
                        command: .translate,
                        title: String(localized: "Translate Into…"),
                        key: nil,
                        isEnabled: isAIAvailable,
                        help: translateHelp,
                        children: children
                    )
                )
            }
        }
        moreItems += [item(.showHistory)].compactMap { $0 }
        if diagnosable {
            moreItems.append(MessageMenuItem(command: .reportProblem, title: String(localized: "Report a Problem…"),
                                             key: nil, isEnabled: true, help: nil))
            moreItems.append(MessageMenuItem(command: .copyMessageDetails,
                                             title: String(localized: "Copy Message Details"),
                                             key: nil, isEnabled: true, help: nil))
        }
        if !moreItems.isEmpty {
            using.append(
                MessageMenuItem(
                    command: .more,
                    title: String(localized: "More"),
                    key: nil,
                    isEnabled: true,
                    help: nil,
                    children: moreItems
                )
            )
        }

        // 4. Removing it.
        let removing = [item(.unsend), item(.deleteForMe)].compactMap { $0 }

        // 5. Lines that only say something.
        var info: [MessageMenuItem] = []
        // A message not yet sent has no time it was sent at.
        if message.statusLine?.hasGone ?? true {
            let when = time(Date(timeIntervalSince1970: Double(message.ts) / 1000))
            let line = message.mine ? String(localized: "Sent \(when)") : String(localized: "Received \(when)")
            info.append(MessageMenuItem(command: .info, title: line, key: nil, isEnabled: false, help: nil))
        }
        if let disappearsIn {
            info.append(MessageMenuItem(command: .info, title: disappearsIn, key: nil, isEnabled: false, help: nil))
        }
        return [replying, sharing, using, removing, info].filter { !$0.isEmpty }
    }

    /// An action's title in the menu.
    public static func title(of action: MessageAction, features: ChatFeatures) -> String {
        switch action {
        case .edit: String(localized: "Edit…")
        case .reply: String(localized: "Reply…")
        case .replyInThread: String(localized: "Reply in Thread…")
        case .react: String(localized: "React…")
        case .bookmark: String(localized: "Bookmark")
        case .removeBookmark: String(localized: "Remove Bookmark")
        case .unsend: String(localized: "Unsend")
        case .deleteForMe: MessageActions.deleteForMeTitle(in: features)
        case .copy: String(localized: "Copy")
        case .copyWithTimestamp: String(localized: "Copy with Timestamp")
        case .insertAsDraft: String(localized: "Insert as Draft")
        case .openFirstLink: String(localized: "Open Link")
        case .forward: String(localized: "Forward…")
        case .showHistory: String(localized: "Edit History")
        case .replyPrivately: String(localized: "Reply Privately…")
        case .markUnread: String(localized: "Mark as Unread")
        case .markAsPlayed: String(localized: "Mark as played")
        }
    }

    /// The line an offered item says what it does with, when its title alone doesn't.
    static func help(of action: MessageAction) -> String? {
        action == .markUnread ? String(localized: "From this message. On this Mac only.") : nil
    }

    static func key(of action: MessageAction) -> MenuKey? {
        switch action {
        case .edit: .commandT
        case .reply: .commandR
        case .copy: .commandC
        case .openFirstLink: .commandShiftH
        case .forward: .commandShiftF
        default: nil
        }
    }
}

// MARK: - The formatting bar

/// One button of the composer's formatting bar.
public struct FormattingItem: Equatable, Sendable, Identifiable {
    public let kind: TextEntity.Kind
    public let title: String
    /// The key, as the menu writes it.
    public let keys: String
    public let isEnabled: Bool
    /// The tooltip: its name and key, or why it is off ("Spoiler (Unavailable for WhatsApp)").
    public let help: String

    public var id: TextEntity.Kind { kind }
}

/// The composer's formatting bar (01 §6): Bold, Italic, Strikethrough, Code, Code Block, Quote, Bulleted List,
/// Numbered List, Link, Spoiler. A kind the chat doesn't keep is off, saying so with the network's name.
public enum FormattingBar {
    public static let order: [TextEntity.Kind] = [
        .bold, .italic, .strikethrough, .code, .pre, .blockquote, .bulletList, .orderedList, .link, .spoiler,
    ]

    public static func items(features: ChatFeatures, network: String) -> [FormattingItem] {
        order.map { kind in
            let name = title(of: kind)
            let keys = self.keys(of: kind)
            if features.keeps(kind) {
                return FormattingItem(kind: kind, title: name, keys: keys, isEnabled: true,
                                      help: keys.isEmpty ? name : "\(name) (\(keys))")
            }
            return FormattingItem(kind: kind, title: name, keys: keys, isEnabled: false,
                                  help: unavailable(name, features: features, network: network))
        }
    }

    /// "Bold (Unavailable for WhatsApp)"; for a chat whose features aren't known yet, why.
    public static func unavailable(_ name: String, features: ChatFeatures, network: String) -> String {
        guard features.source != .none else {
            return MessageActions.Reason.unknown(MessageActions.Reason.Name(network))
        }
        guard let network = NetworkNames.displayName(of: network) else {
            return String(localized: "\(name) (Unavailable for this network)")
        }
        return String(localized: "\(name) (Unavailable for \(network))")
    }

    public static func title(of kind: TextEntity.Kind) -> String {
        switch kind {
        case .bold: String(localized: "Bold")
        case .italic: String(localized: "Italic")
        case .strikethrough: String(localized: "Strikethrough")
        case .code: String(localized: "Code")
        case .pre: String(localized: "Code Block")
        case .blockquote: String(localized: "Quote")
        case .bulletList: String(localized: "Bulleted List")
        case .orderedList: String(localized: "Numbered List")
        case .link: String(localized: "Link")
        case .spoiler: String(localized: "Spoiler")
        case .mention: String(localized: "Mention")
        }
    }

    /// The keys (Task 12's table). None take ⌘K or ⌘F, which are search's.
    public static func keys(of kind: TextEntity.Kind) -> String {
        switch kind {
        case .bold: "⌘B"
        case .italic: "⌘I"
        case .strikethrough: "⌘⇧X"
        case .code: "`"
        case .pre: "⌘⌥C"
        case .blockquote: "⌘⇧9"
        case .bulletList: "⌘⇧8"
        case .orderedList: "⌘⇧7"
        case .link: "⌘⇧K"
        case .spoiler, .mention: ""
        }
    }
}

// MARK: - Lines under a message

public enum MessageLines {
    /// Under a thread's root: "1 Reply", "3 Replies".
    public static func replies(_ summary: ThreadSummary) -> String {
        summary.replies == 1 ? String(localized: "\(summary.replies) Reply")
            : String(localized: "\(summary.replies) Replies")
    }

    /// Beside the replies, while some aren't read in the thread: "2 new". Nil when every reply is read.
    public static func newReplies(_ summary: ThreadSummary) -> String? {
        summary.unread > 0 ? String(localized: "\(summary.unread) new") : nil
    }

    /// What VoiceOver says for a thread's summary line: "3 Replies, 2 new, mentions you, show replies".
    public static func summaryAccessibilityLabel(_ summary: ThreadSummary) -> String {
        var parts = [replies(summary)]
        if let new = newReplies(summary) { parts.append(new) }
        if summary.unread > 0, summary.unreadMentionsMe { parts.append(String(localized: "mentions you")) }
        parts.append(String(localized: "show replies"))
        return parts.joined(separator: ", ")
    }

    /// Who wrote the newest replies: "Ann", or "Ann & 2 others" (the engine names at most three, newest first).
    public static func repliers(_ summary: ThreadSummary) -> String? {
        let names = summary.lastSenders.filter { !$0.isEmpty }
        guard let first = names.first else { return nil }
        let others = names.count - 1
        if others == 0 { return first }
        return others == 1 ? String(localized: "\(first) & \(others) other")
            : String(localized: "\(first) & \(others) others")
    }

    /// Under a poll: "1 vote", "12 votes" (how many people voted).
    public static func votes(_ count: Int) -> String {
        count == 1 ? String(localized: "\(count) vote") : String(localized: "\(count) votes")
    }

    /// What a poll asks for, or that it ended.
    public static func pollHint(_ poll: PollTally) -> String {
        if poll.ended { return String(localized: "Poll ended") }
        return poll.maxSelections > 1 ? String(localized: "Select one or more options")
            : String(localized: "Select one option")
    }

    /// An option's share of the votes, 0 to 1, for its bar. With nobody voted, 0.
    public static func share(of option: PollOption, in poll: PollTally) -> Double {
        let total = poll.options.reduce(0) { $0 + $1.votes }
        guard total > 0 else { return 0 }
        return Double(option.votes) / Double(total)
    }
}

// MARK: - The link dialog

/// What the link dialog takes as an address.
public enum LinkAddress {
    /// The address as sent: with a scheme, as typed; without one, https. Nil for one the engine wouldn't send (not
    /// http, https or mailto, or with a space).
    public static func url(from typed: String) -> URL? {
        let trimmed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let candidate = hasScheme(trimmed) ? trimmed : "https://" + trimmed
        guard RichTextHTML.isSafeURL(candidate), let url = URL(string: candidate) else { return nil }
        return url
    }

    /// "https:", "mailto:", "javascript:": letters (then letters, digits, +, - or .) and a colon not followed by a
    /// digit. "example.test:8080/x" is a host and port, with no scheme.
    static func hasScheme(_ text: String) -> Bool {
        guard let colon = text.firstIndex(of: ":") else { return false }
        let scheme = text[..<colon]
        guard let first = scheme.first, first.isASCII, first.isLetter,
              scheme.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || "+-.".contains($0)) }) else { return false }
        // The schemes Vitruvian Courier sends are schemes whatever follows them ("mailto:2fast@example.test").
        if ["http", "https", "mailto"].contains(scheme.lowercased()) { return true }
        let after = text[text.index(after: colon)...]
        return !(after.first?.isNumber ?? false)
    }
}

// MARK: - Send later

/// What Send Later and Reschedule take: a time at least a minute from now, and at most five years ahead (the
/// engine's rule). Anything else is said, never moved: the person picks again.
public enum ScheduleTime {
    public static func problem(with due: Date, now: Date, calendar: Calendar = .current) -> String? {
        if due < now {
            return String(localized: "That time has passed. Choose a later one.")
        }
        if due < now.addingTimeInterval(60) {
            return String(localized: "Pick a time at least a minute from now.")
        }
        if let last = calendar.date(byAdding: .year, value: 5, to: now), due > last {
            return String(localized: "Choose a time within 5 years.")
        }
        return nil
    }
}
