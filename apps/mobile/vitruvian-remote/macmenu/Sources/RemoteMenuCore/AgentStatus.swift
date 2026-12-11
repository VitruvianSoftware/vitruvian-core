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

/// What `GET /healthz` returns. Only the fields the menu shows; unknown keys
/// are ignored so a newer agent never breaks an older menu.
public struct AgentHealth: Decodable, Equatable, Sendable {
    public struct Notify: Decodable, Equatable, Sendable {
        public var configured: Bool
        public var enabled: Bool

        public init(configured: Bool, enabled: Bool) {
            self.configured = configured
            self.enabled = enabled
        }
    }

    public var ok: Bool
    public var agentVersion: String?
    public var paired: Bool
    public var lanEnabled: Bool?
    public var sampleAgeMs: Int?
    public var notify: Notify?

    public init(
        ok: Bool,
        agentVersion: String? = nil,
        paired: Bool,
        lanEnabled: Bool? = nil,
        sampleAgeMs: Int? = nil,
        notify: Notify? = nil
    ) {
        self.ok = ok
        self.agentVersion = agentVersion
        self.paired = paired
        self.lanEnabled = lanEnabled
        self.sampleAgeMs = sampleAgeMs
        self.notify = notify
    }

    enum CodingKeys: String, CodingKey {
        case ok, paired, notify
        case agentVersion = "agent_version"
        case lanEnabled = "lan_enabled"
        case sampleAgeMs = "sample_age_ms"
    }
}

/// Live phone battery telemetry reported via `POST /v1/phone/telemetry`.
public struct PhoneBattery: Decodable, Equatable, Sendable {
    public var percent: Int?
    public var charging: Bool?
    public var temperatureC: Double?

    public init(percent: Int? = nil, charging: Bool? = nil, temperatureC: Double? = nil) {
        self.percent = percent
        self.charging = charging
        self.temperatureC = temperatureC
    }

    enum CodingKeys: String, CodingKey {
        case percent, charging
        case temperatureC = "temperature_c"
    }
}

/// Live phone connectivity telemetry reported via `POST /v1/phone/telemetry`.
public struct PhoneConnectivity: Decodable, Equatable, Sendable {
    public var type: String?
    public var name: String?
    public var signalLevel: Int?
    public var metered: Bool?

    public init(type: String? = nil, name: String? = nil, signalLevel: Int? = nil, metered: Bool? = nil) {
        self.type = type
        self.name = name
        self.signalLevel = signalLevel
        self.metered = metered
    }

    enum CodingKeys: String, CodingKey {
        case type, name, metered
        case signalLevel = "signal_level"
    }
}

/// Live phone call state reported via `POST /v1/phone/events` (`telephony.state`).
public struct PhoneCallState: Decodable, Equatable, Sendable {
    public var state: String
    public var number: String?
    public var name: String?

    public init(state: String, number: String? = nil, name: String? = nil) {
        self.state = state
        self.number = number
        self.name = name
    }

    public var isActive: Bool {
        let s = state.lowercased()
        return s == "ringing" || s == "offhook"
    }

    public var displayCaller: String {
        if let name, !name.isEmpty { return name }
        if let number, !number.isEmpty { return number }
        return "Incoming call"
    }
}

/// Status of the opt-in `pausemusic` auto-pause controller from `GET /v1/pausemusic`.
public struct PauseMusicStatus: Decodable, Equatable, Sendable {
    public var enabled: Bool
    public var resumeAfterCall: Bool
    public var pausedByCall: Bool
    public var pausedPlayers: [String]

    public init(
        enabled: Bool = false,
        resumeAfterCall: Bool = true,
        pausedByCall: Bool = false,
        pausedPlayers: [String] = []
    ) {
        self.enabled = enabled
        self.resumeAfterCall = resumeAfterCall
        self.pausedByCall = pausedByCall
        self.pausedPlayers = pausedPlayers
    }

    enum CodingKeys: String, CodingKey {
        case enabled
        case resumeAfterCall = "resume_after_call"
        case pausedByCall = "paused_by_call"
        case pausedPlayers = "paused_players"
    }
}

/// Active Find This Mac alert state from `GET /v1/find-mac`.
public struct FindMacStatus: Decodable, Equatable, Sendable {
    public var ringing: Bool
    public var message: String?

    public init(ringing: Bool = false, message: String? = nil) {
        self.ringing = ringing
        self.message = message
    }
}

/// Active Keep Mac Awake assertion state from `GET /v1/inhibit`.
public struct InhibitStatus: Decodable, Equatable, Sendable {
    public var active: Bool
    public var reasons: [String]
    public var expiresAt: String?

    public init(active: Bool = false, reasons: [String] = [], expiresAt: String? = nil) {
        self.active = active
        self.reasons = reasons
        self.expiresAt = expiresAt
    }

    enum CodingKeys: String, CodingKey {
        case active, reasons
        case expiresAt = "expires_at"
    }
}

/// What `GET /v1/phone` returns: whether a phone holds its link open now.
public struct PhoneLink: Decodable, Equatable, Sendable {
    public struct Device: Decodable, Equatable, Sendable {
        public var id: String?
        public var name: String?
        public var model: String?
        public var android: String?
        /// The Vitruvian Remote version on the phone; older phones leave it out.
        public var appVersion: String?
        public var battery: PhoneBattery?
        public var connectivity: PhoneConnectivity?
        public var callState: PhoneCallState?

        public init(
            id: String? = nil,
            name: String? = nil,
            model: String? = nil,
            android: String? = nil,
            appVersion: String? = nil,
            battery: PhoneBattery? = nil,
            connectivity: PhoneConnectivity? = nil,
            callState: PhoneCallState? = nil
        ) {
            self.id = id
            self.name = name
            self.model = model
            self.android = android
            self.appVersion = appVersion
            self.battery = battery
            self.connectivity = connectivity
            self.callState = callState
        }

        enum CodingKeys: String, CodingKey {
            case id, name, model, android, battery, connectivity
            case appVersion = "app_version"
            case callState = "call_state"
        }
    }

    public var connected: Bool
    public var device: Device?
    public var since: String?
    public var tools: [String]?
    public var battery: PhoneBattery?
    public var connectivity: PhoneConnectivity?
    public var callState: PhoneCallState?
    public var devices: [Device]?

    public init(
        connected: Bool,
        device: Device? = nil,
        since: String? = nil,
        tools: [String]? = nil,
        battery: PhoneBattery? = nil,
        connectivity: PhoneConnectivity? = nil,
        callState: PhoneCallState? = nil,
        devices: [Device]? = nil
    ) {
        self.connected = connected
        self.device = device
        self.since = since
        self.tools = tools
        self.battery = battery
        self.connectivity = connectivity
        self.callState = callState
        self.devices = devices
    }

    enum CodingKeys: String, CodingKey {
        case connected, device, since, tools, battery, connectivity, devices
        case callState = "call_state"
    }

    /// Concise one-line summary of phone battery and network telemetry, or nil when unreported.
    public var telemetrySummary: String? {
        var parts: [String] = []
        if let pct = battery?.percent {
            if battery?.charging == true {
                parts.append("\(pct)% charging")
            } else {
                parts.append("\(pct)%")
            }
        }
        if let conn = connectivity, let rawType = conn.type, !rawType.isEmpty {
            let label: String
            switch rawType.lowercased() {
            case "wifi":
                if let name = conn.name, !name.isEmpty {
                    label = "Wi-Fi (\(name))"
                } else {
                    label = "Wi-Fi"
                }
            case "cellular":
                label = "Cellular"
            case "vpn":
                label = "VPN"
            case "ethernet":
                label = "Ethernet"
            case "none":
                label = "Offline"
            default:
                label = rawType.capitalized
            }
            if let sig = conn.signalLevel, rawType.lowercased() == "wifi" || rawType.lowercased() == "cellular" {
                parts.append("\(label) \(sig)/4")
            } else {
                parts.append(label)
            }
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }
}

/// The agent as the menu sees it. `stale` is the agent answering while its
/// readings are old (it replies 503 then): alive, but not healthy.
public enum AgentState: Equatable, Sendable {
    case notInstalled
    case down
    case stale(version: String?)
    case running(version: String?)

    public var isHealthy: Bool {
        if case .running = self { return true }
        return false
    }
}

/// One poll's worth of facts, and the lines the menu prints for them. Kept
/// free of AppKit so every wording and every state is unit-tested.
public struct StatusSnapshot: Equatable, Sendable {
    public var state: AgentState
    public var health: AgentHealth?
    public var phone: PhoneLink?
    /// Whether the agent answers on this Mac's Tailscale address, the one the
    /// phone uses. Nil when not checked (agent down, or no Tailscale here).
    public var tailnetReachable: Bool?
    /// The newest phone app version from the signed update feed; nil when the
    /// feed is absent or did not verify.
    public var latestPhoneApp: String?
    /// Active Find This Mac alert state (`GET /v1/find-mac`).
    public var findMac: FindMacStatus?
    /// PauseMusic state (`GET /v1/pausemusic`).
    public var pauseMusic: PauseMusicStatus?
    /// Keep Mac Awake state (`GET /v1/inhibit`).
    public var inhibit: InhibitStatus?

    public init(
        state: AgentState,
        health: AgentHealth? = nil,
        phone: PhoneLink? = nil,
        tailnetReachable: Bool? = nil,
        latestPhoneApp: String? = nil,
        findMac: FindMacStatus? = nil,
        pauseMusic: PauseMusicStatus? = nil,
        inhibit: InhibitStatus? = nil
    ) {
        self.state = state
        self.health = health
        self.phone = phone
        self.tailnetReachable = tailnetReachable
        self.latestPhoneApp = latestPhoneApp
        self.findMac = findMac
        self.pauseMusic = pauseMusic
        self.inhibit = inhibit
    }

    /// Said only when the linked phone runs an older Vitruvian Remote than the
    /// signed feed names. Nothing when they match, the phone did not say its
    /// version, or there is no verified feed.
    public var phoneUpdateLine: String? {
        guard let phone, phone.connected,
              let installed = phone.device?.appVersion,
              let latest = latestPhoneApp,
              PhoneAppVersion.isBehind(phone: installed, latest: latest)
        else { return nil }
        return "Phone app \(installed) · update \(latest) available — open Settings → About on the phone"
    }

    /// Said only when it is a problem: the agent runs, but the phone can't
    /// reach it, so pairing and every phone feature are dead.
    public var tailnetLine: String? {
        tailnetReachable == false ? "Phone can't reach it over Tailscale" : nil
    }

    /// Decide the state from what the probe saw. `status` is the HTTP code, or
    /// nil when nothing answered on the port at all.
    public static func classify(installed: Bool, status: Int?, health: AgentHealth?) -> AgentState {
        guard let status else { return installed ? .down : .notInstalled }
        if status == 200, health?.ok == true { return .running(version: health?.agentVersion) }
        return .stale(version: health?.agentVersion)
    }

    public var agentLine: String {
        switch state {
        case .notInstalled: return "Mac helper not installed"
        case .down: return "Mac helper not responding"
        case .stale(let v): return "Mac helper running, readings stale" + versionSuffix(v)
        case .running(let v): return "Mac helper running" + versionSuffix(v)
        }
    }

    /// Nil while the agent is down: the menu must not claim anything about a
    /// phone it cannot ask about.
    public func phoneLine(now: Date = Date()) -> String? {
        switch state {
        case .notInstalled, .down: return nil
        default: break
        }
        if let phone, phone.connected {
            let name = phone.device?.model.flatMap { $0.isEmpty ? nil : $0 } ?? "Phone"
            if let since = phone.since.flatMap(Self.parseDate) {
                return "\(name) connected since \(Self.clock(since))"
            }
            return "\(name) connected"
        }
        if health?.paired == true { return "Phone paired, not connected" }
        return "No phone paired"
    }

    public var notificationsLine: String? {
        guard let notify = health?.notify else { return nil }
        if !notify.configured { return "Push notifications not set up" }
        return notify.enabled ? "Push notifications on" : "Push notifications off"
    }

    private func versionSuffix(_ v: String?) -> String {
        guard let v, !v.isEmpty else { return "" }
        return " · v\(v)"
    }

    static func parseDate(_ s: String) -> Date? {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let d = f.date(from: s) { return d }
        f.formatOptions = [.withInternetDateTime]
        return f.date(from: s)
    }

    static func clock(_ d: Date) -> String {
        let f = DateFormatter()
        f.timeStyle = .short
        f.dateStyle = Calendar.current.isDateInToday(d) ? .none : .short
        return f.string(from: d)
    }
}

/// The phone shows a six-digit code; people type it with spaces or a dash.
public enum PairCode {
    public static func normalize(_ raw: String) -> String? {
        let digits = raw.filter { !$0.isWhitespace && $0 != "-" }
        guard digits.count == 6, digits.allSatisfy({ $0.isASCII && $0.isNumber }) else { return nil }
        return digits
    }
}

/// Where the agent's installer (`macagent:install`) puts things. Fixed paths,
/// mirrored from macagent/scripts/src/lib.rs; paths_match_installer_test fails
/// if the two drift.
public struct AgentPaths: Sendable {
    public static let label = "com.vitruvian.remote-agent"
    public static let baseURL = URL(string: "http://127.0.0.1:7411")!
    public static let installCommand = "bazel run //apps/mobile/vitruvian-remote/macagent:install"
    /// The app bundle the installer wraps the agent in, under the home folder.
    public static let agentAppRelativePath =
        "Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app"
    /// The agent binary inside that bundle; launchd starts this one.
    public static let agentAppBinaryRelativePath = "Contents/MacOS/vitruvian-remote-agent"

    public var home: URL

    public init(home: URL = FileManager.default.homeDirectoryForCurrentUser) {
        self.home = home
    }

    /// A link to `agentAppBinary` since the agent became an app; a copy of
    /// the binary on installs from before that.
    public var binary: URL { home.appendingPathComponent(".local/bin/vitruvian-remote-agent") }
    public var agentApp: URL { home.appendingPathComponent(Self.agentAppRelativePath, isDirectory: true) }
    public var agentAppBinary: URL { agentApp.appendingPathComponent(Self.agentAppBinaryRelativePath) }
    public var log: URL { home.appendingPathComponent("Library/Logs/vitruvian-remote-agent.log") }

    /// `launchctl kickstart -k` restarts the job in place, keeping its plist
    /// and flags, which is what "Restart" should mean.
    public static func restartArguments(uid: uid_t) -> [String] {
        ["kickstart", "-k", "gui/\(uid)/\(label)"]
    }
}
