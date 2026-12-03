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

import Foundation

// The chat monitor runs inside Vitruvian Speaker.app. Other processes -- the
// Vitruvian tool above all -- could only guess at it from the settings file:
// "a source is on" said nothing about whether anything was polling, when it
// last did, or what went wrong. So the app writes what it is doing to a file
// of its own, and takes start and stop requests over a distributed
// notification, the way the sign-out and credentials notices already work.

/// What the running monitor is doing, as the app last wrote it.
public struct ChatMonitorStatus: Codable, Equatable, Sendable {
    public var isRunning: Bool
    /// When the last poll finished.
    public var lastPollDate: Date?
    /// What went wrong while running: a poll or an announcement that failed.
    /// Never the setup problems (no token, no Chat permission): every reader
    /// works those out from the settings and credentials it can see.
    public var lastError: String?
    /// The Slack user the token belongs to, once Slack has said.
    public var slackIdentity: String?
    /// How Google Chat is being read: "api" or "gws"; nil when it is not.
    public var activeGoogleChatBackend: String?
    /// The Beeper networks being read ("WhatsApp", "Signal"), and the ones
    /// skipped because Vitruvian Speaker reads them itself ("Slack (acme)"); nil
    /// while Beeper is not read or has not listed its accounts yet. Absent
    /// from a file an older Vitruvian Speaker wrote.
    public var beeperNetworks: [String]?
    public var beeperSkippedNetworks: [String]?
    /// Every Beeper network once, by its key, and whether it is read,
    /// skipped (Vitruvian Speaker reads it itself) or muted; nil as the lists
    /// above are. Absent from a file an older Vitruvian Speaker wrote.
    public var beeperNetworkStates: [BeeperNetworkState]?
    /// The same three for Courier, read the same way; absent from a file
    /// an older Vitruvian Speaker wrote.
    public var courierNetworks: [String]?
    public var courierSkippedNetworks: [String]?
    public var courierNetworkStates: [BeeperNetworkState]?
    /// The app process that wrote it.
    public var pid: Int32

    public init(isRunning: Bool = false, lastPollDate: Date? = nil, lastError: String? = nil, slackIdentity: String? = nil,
                activeGoogleChatBackend: String? = nil, beeperNetworks: [String]? = nil, beeperSkippedNetworks: [String]? = nil,
                beeperNetworkStates: [BeeperNetworkState]? = nil, courierNetworks: [String]? = nil,
                courierSkippedNetworks: [String]? = nil, courierNetworkStates: [BeeperNetworkState]? = nil,
                pid: Int32 = ProcessInfo.processInfo.processIdentifier) {
        self.isRunning = isRunning
        self.lastPollDate = lastPollDate
        self.lastError = lastError
        self.slackIdentity = slackIdentity
        self.activeGoogleChatBackend = activeGoogleChatBackend
        self.beeperNetworks = beeperNetworks
        self.beeperSkippedNetworks = beeperSkippedNetworks
        self.beeperNetworkStates = beeperNetworkStates
        self.courierNetworks = courierNetworks
        self.courierSkippedNetworks = courierSkippedNetworks
        self.courierNetworkStates = courierNetworkStates
        self.pid = pid
    }

    /// snake_case, as the other files in `~/.gemini` are.
    enum CodingKeys: String, CodingKey {
        case isRunning = "is_running"
        case lastPollDate = "last_poll_date"
        case lastError = "last_error"
        case slackIdentity = "slack_identity"
        case activeGoogleChatBackend = "active_google_chat_backend"
        case beeperNetworks = "beeper_networks"
        case beeperSkippedNetworks = "beeper_skipped_networks"
        case beeperNetworkStates = "beeper_network_states"
        case courierNetworks = "courier_networks"
        case courierSkippedNetworks = "courier_skipped_networks"
        case courierNetworkStates = "courier_network_states"
        case pid
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        isRunning = try c.decode(Bool.self, forKey: .isRunning)
        lastPollDate = try c.decodeIfPresent(Date.self, forKey: .lastPollDate)
        lastError = try c.decodeIfPresent(String.self, forKey: .lastError)
        slackIdentity = try c.decodeIfPresent(String.self, forKey: .slackIdentity)
        activeGoogleChatBackend = try c.decodeIfPresent(String.self, forKey: .activeGoogleChatBackend)
        beeperNetworks = try c.decodeIfPresent([String].self, forKey: .beeperNetworks)
        beeperSkippedNetworks = try c.decodeIfPresent([String].self, forKey: .beeperSkippedNetworks)
        beeperNetworkStates = Self.states(c, .beeperNetworkStates)
        courierNetworks = try c.decodeIfPresent([String].self, forKey: .courierNetworks)
        courierSkippedNetworks = try c.decodeIfPresent([String].self, forKey: .courierSkippedNetworks)
        courierNetworkStates = Self.states(c, .courierNetworkStates)
        pid = try c.decode(Int32.self, forKey: .pid)
    }

    /// Read entry by entry: one a newer Vitruvian Speaker writes, with a state
    /// this one does not know, is skipped, and the rest are kept. A list
    /// none of whose entries reads (or that is not a list) is as if it
    /// were not there; it never costs the file.
    private static func states(_ c: KeyedDecodingContainer<CodingKeys>, _ key: CodingKeys) -> [BeeperNetworkState]? {
        guard let entries = (try? c.decodeIfPresent([Lenient<BeeperNetworkState>].self, forKey: key)) ?? nil else {
            return nil
        }
        let states = entries.compactMap(\.value)
        return states.isEmpty && !entries.isEmpty ? nil : states
    }

    /// `app`'s networks: read, skipped and every one with its state.
    public func networks(for app: ChatApp) -> (reading: [String]?, skipped: [String]?, states: [BeeperNetworkState]?) {
        switch app {
        case .beeper: return (beeperNetworks, beeperSkippedNetworks, beeperNetworkStates)
        case .courier: return (courierNetworks, courierSkippedNetworks, courierNetworkStates)
        }
    }

    /// What a reader should believe: a status that says "running" from an
    /// owner (the app, or the extension's process) that is not running is a
    /// crash or a kill, never a monitor.
    public func believed(ownerRunning: Bool) -> ChatMonitorStatus {
        guard !ownerRunning else { return self }
        var status = self
        status.isRunning = false
        status.lastError = nil
        return status
    }
}

/// A value read if it can be, nil if not, without failing the list it
/// is in.
private struct Lenient<Value: Decodable>: Decodable {
    let value: Value?

    init(from decoder: Decoder) throws {
        value = try? Value(from: decoder)
    }
}

/// One Beeper (or Courier) network as the monitor sees it: its key (what a
/// mute is saved under), its name for people, and what is done with it.
public struct BeeperNetworkState: Codable, Equatable, Sendable {
    public enum State: String, Codable, Sendable {
        /// Read, and spoken by the Announce rules.
        case reading
        /// Left to Vitruvian Speaker's own Slack or Google Chat reader.
        case skipped
        /// Switched off by the person (`ChatMonitorConfig.beeperMutedNetworks`).
        case muted
    }

    public var key: String
    public var name: String
    public var state: State

    public init(key: String, name: String, state: State) {
        self.key = key
        self.name = name
        self.state = state
    }
}

/// The Beeper networks a settings page shows a switch for, shared by the
/// extension's pages and the app's Settings window so the two never drift.
public struct BeeperNetworkList: Equatable, Sendable {
    /// Under the networks while the monitor has not read Beeper: only the
    /// muted ones are known.
    public static let othersLater = "Other networks show here once Beeper is being read."

    /// The same, for either app.
    public static func othersLater(_ app: ChatApp) -> String {
        "Other networks show here once \(app.name) is being read."
    }

    /// The ones the running monitor listed, then the saved mutes it did
    /// not list (named by their key), sorted by name. On or off follows
    /// what is saved, not the last poll, so a switch just flipped stays
    /// where it was put; a network Vitruvian Speaker reads itself stays skipped.
    public let rows: [BeeperNetworkState]
    /// The running monitor has listed Beeper's networks. Until it has,
    /// the page says where the others will show (`othersLater`).
    public let isListed: Bool

    /// `listed` is what the running monitor last reported, nil while it is
    /// not running or has not read Beeper; `muted` is what is saved.
    public init(listed: [BeeperNetworkState]?, muted: [String]) {
        var rows = (listed ?? []).map { network -> BeeperNetworkState in
            var row = network
            if row.state != .skipped { row.state = muted.contains(row.key) ? .muted : .reading }
            return row
        }
        for key in muted where !rows.contains(where: { $0.key == key }) {
            rows.append(BeeperNetworkState(key: key, name: key, state: .muted))
        }
        self.rows = rows.sorted {
            let order = $0.name.localizedCaseInsensitiveCompare($1.name)
            return order == .orderedSame ? $0.key < $1.key : order == .orderedAscending
        }
        self.isListed = listed != nil
    }

    /// Whether the Networks list shows at all: when there is a row, or,
    /// with Beeper on and its networks not read yet, to say where they
    /// will show. Not once the running monitor has listed none.
    public func shows(beeperEnabled: Bool) -> Bool {
        !rows.isEmpty || (!isListed && beeperEnabled)
    }
}

/// `~/.gemini/speaker_monitor_status.json`, beside the settings file.
/// Written under an exclusive `FileLock` on its own `.lock` file, replaced
/// atomically, so a reader takes no lock and never sees half a file.
public struct ChatMonitorStatusFile: Sendable {
    public static let fileName = "speaker_monitor_status.json"

    public let url: URL
    public var lockURL: URL { url.appendingPathExtension("lock") }

    public init(url: URL) {
        self.url = url
    }

    /// The status file in the folder `settingsURL` is in.
    public static func url(beside settingsURL: URL) -> URL {
        settingsURL.deletingLastPathComponent().appendingPathComponent(fileName)
    }

    public static func defaultURL() -> URL {
        url(beside: ConfigManager.defaultConfigURL())
    }

    /// Nil when there is no file, or none that reads.
    public func read() -> ChatMonitorStatus? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        return try? Self.decoder.decode(ChatMonitorStatus.self, from: data)
    }

    public func write(_ status: ChatMonitorStatus) throws {
        let data = try Self.encoder.encode(status)
        try FileLock.withExclusiveLock(at: lockURL) {
            try data.write(to: url, options: .atomic)
        }
    }

    static var encoder: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        return encoder
    }

    static var decoder: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }
}

/// Start or stop the monitor in a running Vitruvian Speaker.
public enum ChatMonitorAction: String, CaseIterable, Sendable {
    case start, stop
}

/// The request, over a distributed notification: from the Vitruvian tool,
/// or from `VitruvianSpeaker --chat-monitor start|stop`.
public enum ChatMonitorControlNotice {
    /// The name the request travels under for `profile`.
    public static func notificationName(for profile: VitruvianSpeakerProfile) -> Notification.Name {
        profile.messageName(.chatMonitorControl)
    }

    public static let flag = "--chat-monitor"

    /// The other process's side. `name` is the process's profile's unless
    /// given; tests give their own, so they never reach a real running app.
    public static func post(_ action: ChatMonitorAction, name: Notification.Name = notificationName(for: .current)) {
        DistributedNotificationCenter.default().postNotificationName(
            name, object: nil, userInfo: ["action": action.rawValue], deliverImmediately: true)
    }

    /// The app's side: run `handle` on the main actor for each request
    /// that names an action. Anything else is ignored.
    @MainActor public static func listen(
        name: Notification.Name = notificationName(for: .current),
        handle: @escaping @MainActor @Sendable (ChatMonitorAction) -> Void
    ) -> NSObjectProtocol {
        DistributedNotificationCenter.default().addObserver(forName: name, object: nil, queue: .main) { note in
            guard let action = (note.userInfo?["action"] as? String).flatMap(ChatMonitorAction.init(rawValue:)) else { return }
            Task { @MainActor in
                handle(action)
                HandledNotices.handled(name)
            }
        }
    }

    /// The app's side, wired to the chat monitor.
    @MainActor public static func listen(
        name: Notification.Name = notificationName(for: .current), monitor: any ChatMonitorControlling
    ) -> NSObjectProtocol {
        listen(name: name) { [weak monitor] action in
            guard let monitor else { return }
            apply(action, monitor: monitor)
        }
    }

    /// What a request does: exactly what the Settings buttons do.
    @MainActor public static func apply(_ action: ChatMonitorAction, monitor: any ChatMonitorControlling) {
        switch action {
        case .start: monitor.start()
        case .stop: monitor.stop()
        }
    }

    /// `--chat-monitor start|stop`, which must come first. Nil when the
    /// arguments do not start with it.
    public static func parse(_ arguments: [String]) -> Result<ChatMonitorAction, UsageError>? {
        guard arguments.first == flag else { return nil }
        let rest = arguments.dropFirst()
        let valid = ChatMonitorAction.allCases.map(\.rawValue).joined(separator: " or ")
        guard rest.count == 1, let word = rest.first else {
            return .failure(UsageError("\(flag) takes one of \(valid)"))
        }
        guard let action = ChatMonitorAction(rawValue: word) else {
            return .failure(UsageError("\(flag) takes one of \(valid), not \"\(word)\""))
        }
        return .success(action)
    }

    /// What the CLI prints once it has asked.
    public static func askedLine(_ action: ChatMonitorAction) -> String {
        "asked a running Vitruvian Speaker to \(action.rawValue) the chat monitor"
    }
}
