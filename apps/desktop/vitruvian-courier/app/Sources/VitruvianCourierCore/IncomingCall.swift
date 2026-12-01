// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

// The banner for a call that is ringing. A bridge tells us a call rang with a notice in the chat (see Calls.swift); we
// can't answer it from here (the bridges carry no audio), so the banner says who is calling and sends the person
// to the network's own app, where the call is.

/// The network's own app, where a ringing call is answered: its name for the button and the address that opens it.
/// Only the networks whose bridge sends a ringing notice are here; a network with no known app gets "Open chat"
/// instead, and one whose app isn't installed is sent to its website where it has one.
public struct CallAnswerApp: Equatable, Sendable {
    public let network: String
    public let name: String
    /// The app's own address, which opens it when it is installed.
    public let url: URL
    /// The network's website, where the call can be answered when the app isn't installed; nil when it has none (Signal).
    public let webURL: URL?

    public static let all: [CallAnswerApp] = [
        CallAnswerApp(network: "whatsapp", name: "WhatsApp", url: URL(string: "whatsapp://")!,
                      webURL: URL(string: "https://web.whatsapp.com")),
        CallAnswerApp(network: "signal", name: "Signal", url: URL(string: "sgnl://")!, webURL: nil),
        CallAnswerApp(network: "telegram", name: "Telegram", url: URL(string: "tg://")!,
                      webURL: URL(string: "https://web.telegram.org")),
        CallAnswerApp(network: "facebook", name: "Messenger", url: URL(string: "fb-messenger://")!,
                      webURL: URL(string: "https://www.messenger.com")),
    ]

    public static func of(network: String) -> CallAnswerApp? {
        all.first { $0.network == network }
    }
}

/// One call that is ringing, as the banner shows it.
public struct IncomingCall: Identifiable, Equatable, Sendable {
    /// The notice's event id: the same notice never makes two banners.
    public let id: String
    public let roomID: String
    public let network: String
    /// Who is calling: the person in a one-to-one chat; in a group, the one who started the call.
    public let caller: String
    public let avatarPath: String
    public let initials: String
    public let identity: String
    public let media: CallMedia

    public init(id: String, roomID: String, network: String, caller: String, avatarPath: String, initials: String,
                identity: String, media: CallMedia) {
        self.id = id
        self.roomID = roomID
        self.network = network
        self.caller = caller
        self.avatarPath = avatarPath
        self.initials = initials
        self.identity = identity
        self.media = media
    }

    /// The network's own app, when the banner knows how to open it.
    public var answerApp: CallAnswerApp? { CallAnswerApp.of(network: network) }

    /// "Ana is calling on WhatsApp"; "Ana is calling" for a network this app has no name for.
    public var title: String {
        if let name = NetworkNames.displayName(of: network) {
            return String(localized: "\(caller) is calling on \(name)")
        }
        return String(localized: "\(caller) is calling")
    }

    /// "Open WhatsApp to answer", or "Open chat" when the network has no app to send the person to.
    public var answerTitle: String {
        if let app = answerApp { return String(localized: "Open \(app.name) to answer") }
        return String(localized: "Open chat")
    }
}

/// Which banner is up. The coordinator shows one for each new call notice it reads that is ringing, and takes it down
/// when the call's chat gets a notice that it is over (missed, ended, declined or dropped), after 30 seconds, or when
/// the person dismisses it. A newer ringing call replaces it.
///
/// Only a call that rang just now makes a banner: a notice older than the banner would stay up (a chat read again
/// after the Mac slept, or history that came in with the first sync) and one from before the app started, give or take
/// a minute, is history.
@MainActor
public final class IncomingCallModel: ObservableObject {
    /// How long the banner stays up.
    public static let displayDuration: TimeInterval = 30
    /// A notice older than this before the app started is history, in milliseconds.
    public static let startGraceMillis: Int64 = 60_000

    @Published public private(set) var current: IncomingCall?

    private let launchedAt: Int64
    private let clock: @Sendable () -> Date
    private let scheduler: any NotificationTimerScheduling
    private var timer: UUID?
    private var shown: Set<String> = []

    /// - Parameters:
    ///   - launchedAt: when the app started.
    ///   - clock: the time now; tests give one they move.
    ///   - scheduler: takes the banner down after `displayDuration`; tests give a manual one.
    public init(launchedAt: Date = Date(), clock: @escaping @Sendable () -> Date = { Date() },
                scheduler: (any NotificationTimerScheduling)? = nil) {
        self.launchedAt = Self.millis(launchedAt)
        self.clock = clock
        self.scheduler = scheduler ?? TaskNotificationTimerScheduler(sleep: { seconds in
            try? await Task.sleep(for: .seconds(seconds))
        })
    }

    /// Looks at one event of `room` as the coordinator reads it. Anything that isn't a call notice does nothing. `notifies` is what
    /// `NotificationPolicy` decided for this event (the settings, the chat's and account's mute, whether the person is
    /// looking at the chat...): a call that wouldn't notify makes no banner, but its end still takes one down.
    public func observe(_ event: Event, in room: InboxRow, me: String = Timeline.meUserID, notifies: Bool = true) {
        guard event.type == "m.room.message", let call = CallNote.of(event.content) else { return }
        // The state is an open value: only these end a call, and a state this app doesn't know is left alone.
        if call.state == .ringing {
            if notifies { ring(event, call: call, in: room, me: me) }
        } else if [.missed, .ended, .declined, .dropped].contains(call.state), current?.roomID == event.roomID {
            dismiss() // a group's call that began (.started) rings no one, and is no reason to take a banner down
        }
    }

    private func ring(_ event: Event, call: CallNote, in room: InboxRow, me: String) {
        guard !event.mine, event.sender != me, event.status != .failed else { return }
        guard event.ts >= launchedAt - Self.startGraceMillis else { return }
        let age = max(0, Self.millis(clock()) - event.ts)
        let remaining = Self.displayDuration - Double(age) / 1000
        guard remaining > 0, shown.insert(event.eventID).inserted else { return }
        let caller = Self.caller(of: event, in: room)
        let avatar = room.isDirect || event.senderAvatarPath.isEmpty ? room.avatarPath : event.senderAvatarPath
        let shownCall = IncomingCall(
            id: event.eventID, roomID: event.roomID, network: room.network, caller: caller, avatarPath: avatar,
            initials: InboxRow.initials(of: caller), identity: room.isDirect ? room.avatarIdentity : event.sender,
            media: call.media)
        cancelTimer()
        current = shownCall
        timer = scheduler.schedule(after: remaining) { [weak self] in
            guard let self, self.current?.id == shownCall.id else { return }
            self.timer = nil
            self.current = nil
        }
    }

    /// Takes the banner down (Dismiss, or the call is over).
    public func dismiss() {
        cancelTimer()
        current = nil
    }

    private func cancelTimer() {
        if let timer { scheduler.cancel(timer) }
        timer = nil
    }

    /// Who is calling: the chat's name in a one-to-one chat, the sender's name in a group (the chat's when the bridge
    /// gave none).
    static func caller(of event: Event, in room: InboxRow) -> String {
        let chat = room.name.trimmingCharacters(in: .whitespacesAndNewlines)
        if room.isDirect { return chat }
        let sender = event.senderName.trimmingCharacters(in: .whitespacesAndNewlines)
        return sender.isEmpty ? chat : sender
    }

    private static func millis(_ date: Date) -> Int64 {
        Int64((date.timeIntervalSince1970 * 1000).rounded())
    }
}
