// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

// When a message makes a notification, what the notification says, and what the Dock badge counts. Plain values and
// pure functions, so the rules are tested here and the system's notification centre only carries them out.

/// Which set of buttons a notification carries.
public enum NotificationCategory: String, Equatable, Sendable, CaseIterable {
    /// A new message: Mark as Read, Reply and the remind-later buttons.
    case message
    /// A new message containing a one-time verification code when auto-copy is enabled: includes Copy Code.
    case messageOTP
    /// A reminder that came due: the same without Reply, because there is nothing new to answer.
    case reminder
    /// A scheduled message that didn't go (canceled, or missed): no buttons, since there is nothing to read or
    /// answer; a click opens the chat, whose strip offers Send Now, Reschedule and Delete.
    case scheduled
    /// Someone started typing: no buttons either, since nothing has come yet to read or answer; a click opens the
    /// chat.
    case typing

    /// The buttons, in the order they are shown. The remind-later ones are part of a plan, so they are left out
    /// when it doesn't include reminders (spec §3): a button that could only say no is not offered.
    public func actions(entitlement: any EntitlementProvider) -> [NotificationAction] {
        guard self != .scheduled, self != .typing else { return [] }
        var actions: [NotificationAction] = []
        if self == .messageOTP { actions.append(.copyCode) }
        actions.append(.markRead)
        if self == .message || self == .messageOTP { actions.append(.reply) }
        if entitlement.isEntitled(.reminders) { actions += [.remindOneHour, .remindEightHours] }
        return actions
    }
}

/// A button on a notification.
public enum NotificationAction: String, Equatable, Sendable, CaseIterable {
    case copyCode, markRead, reply, remindOneHour, remindEightHours
}

/// Sound effect playback trigger mode.
public enum SoundEffectsMode: String, CaseIterable, Codable, Sendable {
    case never, sentOnly, receivedOnly, always

    public func shouldPlay(for event: SoundEffectEvent) -> Bool {
        switch self {
        case .never: false
        case .sentOnly: event == .messageSent
        case .receivedOnly: event == .messageReceived
        case .always: true
        }
    }
}

/// Event that can trigger an in-app sound effect.
public enum SoundEffectEvent: String, Equatable, Sendable {
    case messageSent
    case messageReceived
}

/// Sound choice for message and group notifications.
public enum NotificationSoundChoice: String, CaseIterable, Codable, Sendable {
    case `default`, none, beeper, sounds, double, dreams, not, marimba, rain, harp, record, spirit
}

/// Per-account notification override.
public struct AccountNotificationOverride: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var showPreviews: Bool
    public var sound: NotificationSoundChoice?

    public init(enabled: Bool = true, showPreviews: Bool = true, sound: NotificationSoundChoice? = nil) {
        self.enabled = enabled
        self.showPreviews = showPreviews
        self.sound = sound
    }
}

/// Extracts a 4-8 digit OTP/2FA verification code when accompanied by an OTP keyword.
public enum OTPDetector {
    private static let keywordRegex = try! NSRegularExpression(
        pattern: #"(?i)\b(security\s+code|verification|passcode|code|otp|2fa|pin)\b"#
    )
    private static let codeRegex = try! NSRegularExpression(
        pattern: #"(?<![\d$+-])(?<!\d\.)\b(?:\d{3,4}-\d{3,4}|\d{4,8})\b(?![\d-]|\.\d)"#
    )

    /// Extracts a 4-8 digit OTP/2FA verification code when accompanied by an OTP keyword
    /// ("code", "verification", "OTP", "2FA", "passcode", "security code", "pin").
    public static func extractCode(from text: String) -> String? {
        let range = NSRange(text.startIndex..<text.endIndex, in: text)
        guard keywordRegex.firstMatch(in: text, options: [], range: range) != nil else {
            return nil
        }
        let matches = codeRegex.matches(in: text, options: [], range: range)
        for match in matches {
            guard let matchRange = Range(match.range, in: text) else { continue }
            let raw = String(text[matchRange])
            let digits = raw.replacingOccurrences(of: "-", with: "")
            guard (4...8).contains(digits.count), digits.allSatisfy(\.isNumber) else { continue }
            if digits.count == 4, let value = Int(digits), (1900...2099).contains(value) {
                continue
            }
            return digits
        }
        return nil
    }
}

/// Extended notification preferences backed by UserDefaults.
public final class NotificationPreferences: ObservableObject {
    public static let allowedDelaySeconds: [Int] = [0, 10, 30, 60, 120, 300]
    public static let allowedRepeatUnreadMinutes: [Int] = [0, 2, 5, 10]

    /// What Settings says under "Delay notifications for". Each claim is what the code does: a delayed notification is
    /// dropped when the chat is read before the wait is over (`NotificationCoordinator.scheduleDelayedDelivery`), and a
    /// message with a verification code skips the wait (`NotificationPolicy.evaluate`'s `effectiveDelay`). It does not
    /// say the wait joins several messages into one notification, because each message is held and sent by itself.
    public static var delayFootnote: String {
        String(localized: "Wait this long before alerting. If you read the chat in the meantime, no notification is sent. Messages with a verification code always notify right away.")
    }

    @Published public var soundEffectsMode: SoundEffectsMode {
        didSet {
            guard canMutate({ soundEffectsMode = oldValue }) else { return }
            set(soundEffectsMode.rawValue, "soundEffectsMode")
        }
    }
    @Published public var soundEffectsVolume: Double {
        didSet {
            guard canMutate({ soundEffectsVolume = oldValue }) else { return }
            let clamped = min(1.0, max(0.0, soundEffectsVolume))
            if soundEffectsVolume != clamped {
                soundEffectsVolume = clamped
                return
            }
            set(soundEffectsVolume, "soundEffectsVolume")
        }
    }
    @Published public var messageNotificationsEnabled: Bool {
        didSet {
            guard canMutate({ messageNotificationsEnabled = oldValue }) else { return }
            set(messageNotificationsEnabled, "messageNotificationsEnabled")
        }
    }
    @Published public var messageSound: NotificationSoundChoice {
        didSet {
            guard canMutate({ messageSound = oldValue }) else { return }
            set(messageSound.rawValue, "messageSound")
        }
    }
    @Published public var groupNotificationsEnabled: Bool {
        didSet {
            guard canMutate({ groupNotificationsEnabled = oldValue }) else { return }
            set(groupNotificationsEnabled, "groupNotificationsEnabled")
        }
    }
    @Published public var groupSound: NotificationSoundChoice {
        didSet {
            guard canMutate({ groupSound = oldValue }) else { return }
            set(groupSound.rawValue, "groupSound")
        }
    }
    @Published public var requestNotificationsEnabled: Bool {
        didSet {
            guard canMutate({ requestNotificationsEnabled = oldValue }) else { return }
            set(requestNotificationsEnabled, "requestNotificationsEnabled")
            defaults.set(requestNotificationsEnabled, forKey: InboxPreferences.key("requestNotifications"))
            onRequestNotificationsChanged?(requestNotificationsEnabled)
        }
    }
    @Published public var notifyWhenInFocus: Bool {
        didSet {
            guard canMutate({ notifyWhenInFocus = oldValue }) else { return }
            set(notifyWhenInFocus, "notifyWhenInFocus")
        }
    }
    @Published public var notifyOnReaction: Bool {
        didSet {
            guard canMutate({ notifyOnReaction = oldValue }) else { return }
            set(notifyOnReaction, "notifyOnReaction")
        }
    }
    @Published public var typingNotificationsEnabled: Bool {
        didSet {
            guard canMutate({ typingNotificationsEnabled = oldValue }) else { return }
            set(typingNotificationsEnabled, "typingNotificationsEnabled")
            defaults.set(typingNotificationsEnabled, forKey: InboxPreferences.key("typingNotifications"))
            onTypingNotificationsChanged?(typingNotificationsEnabled)
        }
    }
    @Published public var delaySeconds: Int {
        didSet {
            guard canMutate({ delaySeconds = oldValue }) else { return }
            guard Self.allowedDelaySeconds.contains(delaySeconds) else {
                delaySeconds = oldValue
                return
            }
            set(delaySeconds, "delaySeconds")
        }
    }
    @Published public var repeatUnreadMinutes: Int {
        didSet {
            guard canMutate({ repeatUnreadMinutes = oldValue }) else { return }
            guard Self.allowedRepeatUnreadMinutes.contains(repeatUnreadMinutes) else {
                repeatUnreadMinutes = oldValue
                return
            }
            set(repeatUnreadMinutes, "repeatUnreadMinutes")
        }
    }
    @Published public var autoCopyOTP: Bool {
        didSet {
            guard canMutate({ autoCopyOTP = oldValue }) else { return }
            set(autoCopyOTP, "autoCopyOTP")
        }
    }
    @Published public var accountOverrides: [String: AccountNotificationOverride] {
        didSet {
            guard canMutate({ accountOverrides = oldValue }) else { return }
            if let data = try? JSONEncoder().encode(accountOverrides) {
                defaults.set(data, forKey: Self.key("accountOverrides"))
            }
        }
    }

    /// A sound chosen for one chat in Chat Info, by room ID. A chat with no entry uses the account's sound, else the
    /// direct or group sound. A muted chat stays silent whatever its sound is.
    @Published public var chatSounds: [String: NotificationSoundChoice] {
        didSet {
            guard canMutate({ chatSounds = oldValue }) else { return }
            if let data = try? JSONEncoder().encode(chatSounds) {
                defaults.set(data, forKey: Self.key("chatSounds"))
            }
        }
    }

    public static func key(_ name: String) -> String { "courier.notifications." + name }

    private let defaults: UserDefaults
    private var isInitializing = true
    private var isRevertingLockedSetting = false
    var onRequestNotificationsChanged: ((Bool) -> Void)?
    var onTypingNotificationsChanged: ((Bool) -> Void)?

    private func canMutate(_ revert: () -> Void) -> Bool {
        guard !isInitializing, !isRevertingLockedSetting else { return false }
        guard AppLockGate.isCurrentActionAllowedForSettings else {
            isRevertingLockedSetting = true
            revert()
            isRevertingLockedSetting = false
            return false
        }
        return true
    }

    public init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        func bool(_ name: String, _ fallback: Bool) -> Bool {
            defaults.object(forKey: Self.key(name)) as? Bool ?? fallback
        }
        func value<T: RawRepresentable>(_ name: String, _ fallback: T) -> T where T.RawValue == String {
            defaults.string(forKey: Self.key(name)).flatMap(T.init(rawValue:)) ?? fallback
        }

        soundEffectsMode = value("soundEffectsMode", SoundEffectsMode.never)
        let rawVolume = defaults.object(forKey: Self.key("soundEffectsVolume")) as? Double ?? 0.7
        soundEffectsVolume = min(1.0, max(0.0, rawVolume))
        messageNotificationsEnabled = bool("messageNotificationsEnabled", true)
        messageSound = value("messageSound", NotificationSoundChoice.default)
        groupNotificationsEnabled = bool("groupNotificationsEnabled", true)
        groupSound = value("groupSound", NotificationSoundChoice.default)
        let reqFallback = defaults.object(forKey: InboxPreferences.key("requestNotifications")) as? Bool ?? true
        requestNotificationsEnabled = bool("requestNotificationsEnabled", reqFallback)
        notifyWhenInFocus = bool("notifyWhenInFocus", false)
        notifyOnReaction = bool("notifyOnReaction", true)
        let typingFallback = defaults.object(forKey: InboxPreferences.key("typingNotifications")) as? Bool ?? false
        typingNotificationsEnabled = bool("typingNotificationsEnabled", typingFallback)

        let rawDelay = defaults.object(forKey: Self.key("delaySeconds")) as? Int ?? 0
        delaySeconds = Self.allowedDelaySeconds.contains(rawDelay) ? rawDelay : 0

        let rawRepeat = defaults.object(forKey: Self.key("repeatUnreadMinutes")) as? Int ?? 0
        repeatUnreadMinutes = Self.allowedRepeatUnreadMinutes.contains(rawRepeat) ? rawRepeat : 0

        autoCopyOTP = bool("autoCopyOTP", false)
        if let data = defaults.data(forKey: Self.key("accountOverrides")),
           let decoded = try? JSONDecoder().decode([String: AccountNotificationOverride].self, from: data) {
            accountOverrides = decoded
        } else {
            accountOverrides = [:]
        }
        if let data = defaults.data(forKey: Self.key("chatSounds")),
           let decoded = try? JSONDecoder().decode([String: NotificationSoundChoice].self, from: data) {
            chatSounds = decoded
        } else {
            chatSounds = [:]
        }
        isInitializing = false
    }

    /// The sound chosen for `roomID`, or nil when the chat uses the default.
    public func chatSound(for roomID: String) -> NotificationSoundChoice? {
        chatSounds[roomID]
    }

    /// Sets the sound for one chat; nil (or `.default`) goes back to the default.
    public func setChatSound(_ sound: NotificationSoundChoice?, for roomID: String) {
        guard !roomID.isEmpty else { return }
        if let sound, sound != .default {
            chatSounds[roomID] = sound
        } else if chatSounds[roomID] != nil {
            chatSounds.removeValue(forKey: roomID)
        }
    }

    public func setAccountOverride(key: String, enabled: Bool) {
        var current = accountOverrides[key] ?? AccountNotificationOverride()
        current.enabled = enabled
        accountOverrides[key] = current
    }

    public func isAccountNotificationEnabled(network: String, accountID: String) -> Bool {
        let key = AccountsAndBridgesModel.accountKey(network: network, accountID: accountID)
        return accountOverrides[key]?.enabled ?? true
    }

    private func set(_ value: Any?, _ name: String) {
        if let value {
            defaults.set(value, forKey: Self.key(name))
        } else {
            defaults.removeObject(forKey: Self.key(name))
        }
    }
}

/// Decision returned by `NotificationPolicy.evaluate`.
public struct NotificationDecision: Equatable, Sendable {
    public let shouldNotify: Bool
    public let content: NotificationContent?
    public let sound: NotificationSoundChoice
    public let delaySeconds: Int
    public let repeatUnreadMinutes: Int
    public let otpCode: String?
    public let shouldAutoCopyOTP: Bool

    public init(
        shouldNotify: Bool,
        content: NotificationContent? = nil,
        sound: NotificationSoundChoice = .default,
        delaySeconds: Int = 0,
        repeatUnreadMinutes: Int = 0,
        otpCode: String? = nil,
        shouldAutoCopyOTP: Bool = false
    ) {
        self.shouldNotify = shouldNotify
        self.content = content
        self.sound = sound
        self.delaySeconds = delaySeconds
        self.repeatUnreadMinutes = repeatUnreadMinutes
        self.otpCode = otpCode
        self.shouldAutoCopyOTP = shouldAutoCopyOTP
    }
}

/// A notification, before the system draws it.
public struct NotificationContent: Equatable, Sendable {
    public let eventID: String
    public let roomID: String
    /// The chat's name.
    public let title: String
    /// For a group, who wrote it. Nil in a direct chat.
    public let subtitle: String?
    /// The text, or what kind of file it is.
    public let body: String
    /// Which buttons it carries.
    public let category: NotificationCategory
    /// Local path of a thumbnail or image/video/sticker attachment to show on the notification; nil for view-once media.
    public let attachmentPath: String?
    /// Which notification sound to play.
    public let sound: NotificationSoundChoice
    /// For a reply that stays in its thread, the thread's root: a click opens the thread pane at the reply, and an
    /// inline reply goes in the thread. Nil for anything else.
    public let threadRootID: String?

    public init(eventID: String, roomID: String, title: String, subtitle: String?, body: String,
                category: NotificationCategory = .message, attachmentPath: String? = nil,
                sound: NotificationSoundChoice = .default, threadRootID: String? = nil) {
        self.eventID = eventID
        self.roomID = roomID
        self.title = title
        self.subtitle = subtitle
        self.body = body
        self.category = category
        self.attachmentPath = attachmentPath
        self.sound = sound
        self.threadRootID = threadRootID
    }

    /// Notifications of one chat are stacked together.
    public var threadIdentifier: String { roomID }

    /// All a notification carries to say where a click goes: the chat, and for a thread reply its root and the
    /// reply itself (`NotificationTarget`). IDs only: no text, no names.
    public var userInfo: [String: String] {
        guard let threadRootID else { return [NotificationTarget.roomKey: roomID] }
        return [NotificationTarget.roomKey: roomID, NotificationTarget.threadRootKey: threadRootID,
                NotificationTarget.eventKey: eventID]
    }
}

/// Where a click on a notification goes, read back from its `userInfo`: a chat, or a reply in one of its threads.
public struct NotificationTarget: Equatable, Sendable {
    static let roomKey = "room_id"
    static let threadRootKey = "thread_root"
    static let eventKey = "event_id"

    public let roomID: String
    /// The thread's root and the reply, for a thread reply; both nil otherwise.
    public let threadRootID: String?
    public let eventID: String?

    public init(roomID: String, threadRootID: String? = nil, eventID: String? = nil) {
        self.roomID = roomID
        self.threadRootID = threadRootID
        self.eventID = eventID
    }

    /// The target a notification's `userInfo` names; nil without a chat. A root without its reply is no thread.
    public init?(userInfo: [AnyHashable: Any]) {
        guard let room = userInfo[Self.roomKey] as? String else { return nil }
        let root = userInfo[Self.threadRootKey] as? String
        let event = userInfo[Self.eventKey] as? String
        if let root, let event {
            self.init(roomID: room, threadRootID: root, eventID: event)
        } else {
            self.init(roomID: room)
        }
    }
}

public enum NotificationPolicy {
    /// A message counts as live for this long after it was sent: a bridge that catches up later than this is
    /// bringing history, not news.
    public static let liveWindowMillis: Int64 = 120_000
    /// A longer text is cut to this many characters and an ellipsis.
    public static let maxBodyLength = 200

    /// What the decision depends on besides the event and its chat.
    public struct Context: Equatable, Sendable {
        /// Who I am in every chat (`Timeline.meUserID`).
        public var me: String
        /// When the app connected to the engine, in ms since 1970.
        public var connectedAt: Int64
        /// The time now, in ms since 1970.
        public var now: Int64
        /// The chat that is open.
        public var openRoomID: String?
        /// When the open chat is a merged chat, its member room IDs.
        public var openMemberRoomIDs: Set<String>
        /// The person is looking at the open chat (`Attention`): the window is key, the screen unlocked and awake,
        /// and they are not idle.
        public var isLooking: Bool
        /// The setting "notify for message requests" (`InboxPreferences.requestNotifications`).
        public var requestNotifications: Bool
        /// Whether to show notifications even for the open chat when the window is in focus.
        public var notifyWhenInFocus: Bool
        /// Whether reaction events (`m.reaction`) should notify.
        public var notifyOnReaction: Bool
        /// Whether the app lock screen is currently active (redacts all previews and hides reply actions).
        public var isAppLocked: Bool

        public init(me: String, connectedAt: Int64, now: Int64, openRoomID: String?,
                    openMemberRoomIDs: Set<String> = [], isLooking: Bool,
                    requestNotifications: Bool = true,
                    notifyWhenInFocus: Bool = false,
                    notifyOnReaction: Bool = false,
                    isAppLocked: Bool = false) {
            self.me = me
            self.connectedAt = connectedAt
            self.now = now
            self.openRoomID = openRoomID
            self.openMemberRoomIDs = openMemberRoomIDs
            self.isLooking = isLooking
            self.requestNotifications = requestNotifications
            self.notifyWhenInFocus = notifyWhenInFocus
            self.notifyOnReaction = notifyOnReaction
            self.isAppLocked = isAppLocked
        }

        /// True when `roomID` is the open chat or one of the open merged chat's member rooms.
        public func isOpen(roomID: String) -> Bool {
            openRoomID == roomID || openMemberRoomIDs.contains(roomID)
        }
    }

    /// Whether `event`, new in `room`, makes a notification.
    ///
    /// Yes for a message, a sticker or a poll that is not from me, in a chat that is not muted (by itself, its account or
    /// a label), is not low priority or hidden, and is not a request while requests are turned off, that is live (sent
    /// after the app connected and not more than two minutes ago: the first sync's history must not notify), and that
    /// is not in the chat the person is looking at. An archived chat is none of these: its new message brings it back
    /// to the inbox, and it notifies. Reactions, edits, deletions, timer-change notes, call records (a call that
    /// ended, was declined or dropped: `CallNote.isNews`) and anything the app cannot read do not.
    /// A notification for another chat does come while the window is in front, and one for the open chat does
    /// while nobody is looking at it (the screen locked or asleep, or the person away).
    public static func shouldNotify(event: Event, room: InboxRow, context: Context) -> Bool {
        // Ruling 17: someone starting a poll is a message (its votes and its end are not).
        let isReaction = event.type == "m.reaction" && context.notifyOnReaction && reactionEmoji(of: event) != nil
        guard event.type == "m.room.message" || event.type == "m.sticker" || event.type == Timeline.pollStartType || isReaction
        else { return false }
        guard !Timeline.isEdit(event) else { return false }
        // A note that the disappearing timer changed is a system line, not news (Ruling 40), and the engine doesn't
        // count it unread.
        guard TimerChange.of(event.content) == nil else { return false }
        // Nor is the record that a call ended, was declined or dropped: only a call that rang or was missed is news.
        guard CallNote.isNews(event) else { return false }
        guard !event.mine, event.sender != context.me else { return false }
        guard !isMuted(room) else { return false }
        // Inferred (inventory 01 §18): Low Priority hides a chat "for good" and Hide removes it from the inbox, so a
        // new message in one is not news.
        guard !room.lowPriority, !room.hidden else { return false }
        guard !room.request || context.requestNotifications else { return false }
        guard event.ts >= context.connectedAt, context.now - event.ts <= liveWindowMillis else { return false }
        if !context.notifyWhenInFocus, context.isLooking, context.isOpen(roomID: event.roomID) { return false }
        return true
    }

    public static func evaluate(
        event: Event,
        room: InboxRow,
        context: Context,
        preferences: NotificationPreferences? = nil,
        accountKey: String? = nil,
        followedThread: Bool? = nil
    ) -> NotificationDecision {
        let noNotify = NotificationDecision(shouldNotify: false)
        guard !event.mine, event.sender != context.me else { return noNotify }
        guard event.ts >= context.connectedAt, context.now - event.ts <= liveWindowMillis else { return noNotify }
        guard !Timeline.isEdit(event) else { return noNotify }
        guard TimerChange.of(event.content) == nil else { return noNotify }
        guard CallNote.isNews(event) else { return noNotify }

        let allowReaction = preferences?.notifyOnReaction ?? context.notifyOnReaction
        let reactionKey = event.type == "m.reaction" ? reactionEmoji(of: event) : nil
        let isReaction = event.type == "m.reaction" && allowReaction && reactionKey != nil
        let isMessage = event.type == "m.room.message" || event.type == "m.sticker" || event.type == Timeline.pollStartType
        guard isMessage || isReaction else { return noNotify }
        // A reply in a thread the person doesn't follow is quiet, unless it mentions them. `followedThread` is nil
        // while follows aren't kept (every thread reply notifies), else whether this event's thread is followed.
        if followedThread == false, Timeline.threadRoot(of: event) != nil,
           !ThreadFollowing.mentionsMe(event, me: context.me) {
            return noNotify
        }

        let rawText = event.type == "m.room.message" ? (event.content["body"]?.stringValue ?? "") : ""
        let otpCode = rawText.isEmpty ? nil : OTPDetector.extractCode(from: rawText)
        // Two questions, kept apart. Does the message hold a verification code? Then it is what a person is waiting
        // for, and it notifies through the mute and Low Priority guards. Is the code copied? Only when auto-copy is on:
        // that setting decides copying and nothing else.
        let holdsCode = otpCode != nil
        let autoCopiesCode = holdsCode && (preferences?.autoCopyOTP ?? false)
        // Which codes get through a quiet chat: one sent to me alone (codes come from a sender, one to one), or any
        // when auto-copy is on, as before. A "code" in a muted group is more likely a "pin 1234" in conversation.
        let codeGetsThrough = holdsCode && (room.isDirect || autoCopiesCode)

        // Short-code senders are filed under Low Priority by default (`ShortCodeSenders`), and their codes must still
        // notify, so a code passes this guard as it passes the mute guard below. A hidden chat stays silent.
        guard !room.hidden, !room.lowPriority || codeGetsThrough else { return noNotify }
        let allowRequests = preferences?.requestNotificationsEnabled ?? context.requestNotifications
        guard !room.request || allowRequests else { return noNotify }

        let override = resolveAccountOverride(for: room, preferences: preferences, explicitKey: accountKey)

        // A code gets through a chat's mute (as through Low Priority above): that chat is quiet, but this is what the
        // person asked for. The switches that turn notifications off for all messages, all groups or a whole account
        // still hold for a code, unless auto-copy is on, which has always meant "always tell me about codes".
        if !codeGetsThrough {
            guard !isMuted(room) else { return noNotify }
        }
        if !autoCopiesCode {
            if room.isDirect {
                guard preferences?.messageNotificationsEnabled ?? true else { return noNotify }
            } else {
                guard preferences?.groupNotificationsEnabled ?? true else { return noNotify }
            }
            if let override, !override.enabled {
                return noNotify
            }
        }

        let notifyInFocus = preferences?.notifyWhenInFocus ?? context.notifyWhenInFocus
        if !notifyInFocus, context.isLooking, context.isOpen(roomID: event.roomID) {
            return noNotify
        }

        let baseSound = room.isDirect
            ? (preferences?.messageSound ?? .default)
            : (preferences?.groupSound ?? .default)
        // The chat's own sound (Chat Info) wins over the account's, which wins over the direct or group sound.
        let chatSound = preferences?.chatSounds[event.roomID] ?? preferences?.chatSounds[room.roomID]
        let sound = chatSound ?? override?.sound ?? baseSound

        var title = room.name.isEmpty ? NetworkTag.stripped(event.senderName) : NetworkTag.stripped(room.name)
        if title.isEmpty { title = String(localized: "Vitruvian Courier") }
        let sender = NetworkTag.stripped(event.senderName.trimmingCharacters(in: .whitespaces))
        var subtitle: String? = room.isDirect || sender.isEmpty ? nil : sender
        var textBody: String
        var attachment: String?
        if let reactionKey {
            textBody = String(localized: "Reacted \(reactionKey)")
            attachment = nil
        } else {
            textBody = body(of: event)
            attachment = attachmentPath(of: event)
        }
        let category: NotificationCategory = autoCopiesCode ? .messageOTP : .message

        if override?.showPreviews == false {
            subtitle = nil
            textBody = String(localized: "New message")
            attachment = nil
        }

        let rawContent = NotificationContent(
            eventID: event.eventID,
            roomID: event.roomID,
            title: title,
            subtitle: subtitle,
            body: textBody,
            category: category,
            attachmentPath: attachment,
            sound: sound,
            threadRootID: Timeline.threadRoot(of: event)
        )
        let content = redactIfLocked(rawContent, isLocked: context.isAppLocked)
        let effectiveDelay = otpCode != nil ? 0 : (preferences?.delaySeconds ?? 0)
        let effectiveRepeat = preferences?.repeatUnreadMinutes ?? 0

        return NotificationDecision(
            shouldNotify: true,
            content: content,
            sound: sound,
            delaySeconds: effectiveDelay,
            repeatUnreadMinutes: effectiveRepeat,
            otpCode: context.isAppLocked ? nil : otpCode,
            shouldAutoCopyOTP: autoCopiesCode && !context.isAppLocked
        )
    }

    private static func reactionEmoji(of event: Event) -> String? {
        guard event.type == "m.reaction", event.status != .failed else { return nil }
        guard let rel = event.content["m.relates_to"],
              rel["rel_type"]?.stringValue == "m.annotation",
              let key = rel["key"]?.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines),
              !key.isEmpty
        else { return nil }
        return key
    }

    public static func resolveAccountOverride(
        for room: InboxRow,
        preferences: NotificationPreferences?,
        explicitKey: String? = nil
    ) -> AccountNotificationOverride? {
        guard let map = preferences?.accountOverrides, !map.isEmpty else { return nil }
        if let explicitKey = explicitKey?.trimmingCharacters(in: .whitespacesAndNewlines), !explicitKey.isEmpty {
            if let found = map[explicitKey] { return found }
            if !room.network.isEmpty, let found = map["\(room.network):\(explicitKey)"] { return found }
            if let found = map["account:\(explicitKey)"] { return found }
        }
        let loginName = room.loginName.trimmingCharacters(in: .whitespacesAndNewlines)
        if !loginName.isEmpty {
            if !room.network.isEmpty {
                if let found = map["\(room.network):\(loginName)"] { return found }
                if let found = map["account:\(room.network):\(loginName)"] { return found }
            }
            if let found = map["account:\(loginName)"] { return found }
            if let found = map[loginName] { return found }
        }
        if !room.network.isEmpty {
            if let found = map["account:\(room.network)"] { return found }
            if let found = map[room.network] { return found }
            if explicitKey == nil, loginName.isEmpty {
                let prefix = room.network + ":"
                let accountPrefix = "account:" + room.network + ":"
                let matches = map.filter { $0.key.hasPrefix(prefix) || $0.key.hasPrefix(accountPrefix) }
                if matches.count == 1, let only = matches.first?.value {
                    return only
                }
            }
        }
        return nil
    }

    /// Whether the chat is muted: by itself, or by its account or one of its labels.
    public static func isMuted(_ room: InboxRow) -> Bool {
        room.muted || room.mutedBy != .none
    }

    /// Redacts notification content when Vitruvian Courier is locked (`isLocked == true`), hiding sender name,
    /// chat title, message preview, media attachments, and interactive reply/copy actions across all paths.
    public static func redactIfLocked(_ content: NotificationContent, isLocked: Bool) -> NotificationContent {
        guard isLocked else { return content }
        let redactedBody: String = switch content.category {
        case .typing:
            String(localized: "Someone is typing…")
        case .reminder:
            String(localized: "Reminder due")
        case .message, .messageOTP, .scheduled:
            String(localized: "New message")
        }
        return NotificationContent(
            eventID: content.eventID,
            roomID: content.roomID,
            title: String(localized: "Vitruvian Courier"),
            subtitle: nil,
            body: redactedBody,
            category: .scheduled,
            attachmentPath: nil,
            sound: content.sound,
            threadRootID: content.threadRootID
        )
    }

    // MARK: - Someone starts typing

    /// Whether someone typing in `room` makes a notification: "Notify when someone starts typing" is `on`, someone
    /// is typing, and the chat would notify for a message from them: not muted (by itself, its account or a label),
    /// not Low Priority or Hidden, not a request while requests don't notify, and not the chat the person is looking
    /// at. Inferred (inventory 02 §1.5, which names the setting but not its rules): the rules a message follows. The
    /// coordinator tells one per burst (`NotificationCoordinator`).
    public static func shouldNotifyTyping(room: InboxRow, context: Context, on: Bool) -> Bool {
        guard on, !room.typing.isEmpty else { return false }
        guard !isMuted(room), !room.lowPriority, !room.hidden else { return false }
        guard !room.request || context.requestNotifications else { return false }
        if context.isLooking, context.isOpen(roomID: room.roomID) { return false }
        return true
    }

    /// The id of a chat's typing notification: one per chat, so the next burst replaces it and the message that
    /// follows can take it down (C42: a typing notification has no event of its own).
    public static func typingID(roomID: String) -> String { "typing:" + roomID }

    /// What a typing notification says: the chat's name as its title, and who is typing as the chat's row words it
    /// ("Ana is typing…", "3 people are typing…").
    public static func typingContent(room: InboxRow) -> NotificationContent {
        NotificationContent(
            eventID: typingID(roomID: room.roomID), roomID: room.roomID,
            title: room.name.isEmpty ? String(localized: "Vitruvian Courier") : NetworkTag.stripped(room.name), subtitle: nil,
            body: room.typingLine ?? "", category: .typing)
    }

    /// What the notification for a reminder that came due says. The title is the chat's name; there is no message
    /// text, and nothing else about the chat. Each reminder has an id of its own, so one never replaces another.
    ///
    /// Inferred (inventory 01 §18): a reminder notifies even when the chat is muted, low priority or hidden. The
    /// inventory describes the remind-later buttons (§18, §19) but not how a muted chat treats a reminder; the person
    /// asked for this one, and a mute is about messages, so it is not held back.
    public static func reminderContent(room: InboxRow) -> NotificationContent {
        NotificationContent(
            eventID: "reminder-" + room.roomID + "-" + UUID().uuidString, roomID: room.roomID,
            title: room.name.isEmpty ? String(localized: "Vitruvian Courier") : NetworkTag.stripped(room.name), subtitle: nil,
            body: String(localized: "You asked to be reminded about this chat."), category: .reminder)
    }

    /// What the notification for a snooze that ended says: the chat's name and "Back from snooze". Like a reminder's, it
    /// has an id of its own and comes whatever the chat's mute says: the person asked for it.
    public static func snoozeEndedContent(room: InboxRow) -> NotificationContent {
        NotificationContent(
            eventID: "snooze-" + room.roomID + "-" + UUID().uuidString, roomID: room.roomID,
            title: room.name.isEmpty ? String(localized: "Vitruvian Courier") : NetworkTag.stripped(room.name), subtitle: nil,
            body: String(localized: "Back from snooze"), category: .reminder)
    }

    /// A scheduled message that won't go by itself: canceled because they wrote first, or missed while Vitruvian Courier was
    /// closed. The chat's name comes from its row; without one, "the chat".
    public static func scheduledContent(_ message: ScheduledMessage, room: InboxRow?) -> NotificationContent {
        let name = room?.name.isEmpty == false ? NetworkTag.stripped(room!.name) : String(localized: "the chat")
        let body = message.state == .canceled
            ? String(localized: "A scheduled message to \(name) wasn’t sent: they wrote first.")
            : String(localized: "A scheduled message to \(name) missed its time while Vitruvian Courier was closed.")
        return NotificationContent(
            eventID: "scheduled-\(message.outboxID)-\(message.state.rawValue)-\(message.setAt)",
            roomID: message.roomID, title: String(localized: "Vitruvian Courier"), subtitle: nil, body: body,
            category: .scheduled)
    }

    /// What the notification for `event` says.
    public static func content(for event: Event, room: InboxRow) -> NotificationContent {
        var name = room.name.isEmpty ? NetworkTag.stripped(event.senderName) : NetworkTag.stripped(room.name)
        if name.isEmpty { name = String(localized: "Vitruvian Courier") }
        let sender = NetworkTag.stripped(event.senderName.trimmingCharacters(in: .whitespaces))
        return NotificationContent(
            eventID: event.eventID, roomID: event.roomID, title: name,
            subtitle: room.isDirect || sender.isEmpty ? nil : sender, body: body(of: event),
            attachmentPath: attachmentPath(of: event), threadRootID: Timeline.threadRoot(of: event))
    }

    /// What a chat says when a reply typed in a notification could not be sent: the text is waiting in the chat.
    /// `mayHaveGone`: the engine did not answer, so the reply may have been sent after all.
    public static func replyNotSent(roomID: String, title: String, mayHaveGone: Bool = false) -> NotificationContent {
        NotificationContent(
            eventID: "reply-not-sent-" + UUID().uuidString, roomID: roomID,
            title: title.isEmpty ? String(localized: "Vitruvian Courier") : title, subtitle: nil,
            body: mayHaveGone
                ? String(localized: "Your reply may not have been sent — check the chat before sending again.")
                : String(localized: "Your reply wasn’t sent — it’s waiting in the chat."))
    }

    /// A reply typed in a notification that is waiting for its network: it goes once the network is back.
    public static func replyWaiting(roomID: String, title: String) -> NotificationContent {
        NotificationContent(
            eventID: "reply-waiting-" + UUID().uuidString, roomID: roomID,
            title: title.isEmpty ? String(localized: "Vitruvian Courier") : title, subtitle: nil,
            body: String(localized: "Your reply will be sent when the network is back."))
    }

    /// The events a page says were deleted (by a redaction in the page that was not itself refused).
    public static func redactedEventIDs(in events: [Event]) -> Set<String> {
        Set(events.compactMap { event in
            guard event.type == "m.room.redaction", event.status != .failed else { return nil }
            return event.content["redacts"]?.stringValue
        })
    }

    private static func body(of event: Event) -> String {
        let shown = Timeline.summary(of: event)
        let text = shown.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let label = label(of: shown.kind) else { return truncated(text) }
        return text.isEmpty ? label.title : label.title + " " + truncated(text)
    }

    private static func attachmentPath(of event: Event) -> String? {
        guard event.viewOnce != true else { return nil }
        let shown = Timeline.summary(of: event)
        guard shown.kind == .image || shown.kind == .video || shown.kind == .sticker else { return nil }
        if let thumb = event.thumbnailPath, !thumb.isEmpty { return thumb }
        if !event.mediaPath.isEmpty { return event.mediaPath }
        return nil
    }

    private static func label(of kind: MessageKind) -> PreviewLabel? {
        switch kind {
        case .image: .image
        case .video: .video
        case .voiceNote: .voiceNote
        case .file: .file
        case .sticker: .sticker
        case .poll: .poll
        default: nil
        }
    }

    private static func truncated(_ text: String) -> String {
        guard text.count > maxBodyLength else { return text }
        let cut = String(text.prefix(maxBodyLength)).trimmingCharacters(in: .whitespacesAndNewlines)
        return cut + "…"
    }

    // MARK: - The Dock badge

    /// The Dock tile's text for a count of chats (SpacesModel.badgeCount, which the engine counts: the inbox's
    /// unread chats that nothing mutes; chats, not messages); nil at zero, which clears it.
    public static func badgeLabel(count: Int) -> String? {
        count > 0 ? String(count) : nil
    }
}

/// The events already looked at, so a message is announced once however many times its chat is read. Bounded: when
/// full, the oldest is forgotten.
public struct SeenEvents: Sendable {
    private var order: [String] = []
    private var members = Set<String>()
    private let capacity: Int

    public init(capacity: Int = 1000) {
        self.capacity = max(1, capacity)
    }

    public var count: Int { members.count }

    /// Notes the event; false if it was noted already.
    @discardableResult
    public mutating func insert(_ eventID: String) -> Bool {
        guard members.insert(eventID).inserted else { return false }
        order.append(eventID)
        if order.count > capacity {
            let overflow = order.count - capacity
            for forgotten in order.prefix(overflow) { members.remove(forgotten) }
            order.removeFirst(overflow)
        }
        return true
    }
}
