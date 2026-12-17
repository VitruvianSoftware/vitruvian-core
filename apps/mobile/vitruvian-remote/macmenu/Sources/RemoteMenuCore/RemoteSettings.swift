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

/// Persisted configuration for `vitruvian-remote-agent` (`settings.json`).
public struct RemoteSettings: Codable, Equatable, Sendable {
    public static let minIntervalSeconds = 1
    public static let maxIntervalSeconds = 60
    public static let defaultIntervalSeconds = 2

    public static let minPermissionWaitSeconds = 5
    public static let maxPermissionWaitSeconds = 140
    public static let defaultPermissionWaitSeconds = 120

    /// How long an MCP form or link waits for a screen before the Mac (`--form-wait`).
    public static let minFormWaitSeconds = 10
    public static let maxFormWaitSeconds = 140
    public static let defaultFormWaitSeconds = 90

    public var tailscale: Bool
    public var allowLan: Bool
    public var intervalSeconds: Int
    public var permissionWaitSeconds: Int
    public var formWaitSeconds: Int
    public var kubeconfig: String
    public var kubeContext: String
    public var prometheusURL: String
    public var ntfyURL: String
    public var ntfyTopic: String
    public var ghExtraRepos: String
    public var execDir: String
    public var autoStartAgent: Bool
    public var clipboardSyncEnabled: Bool
    public var pauseOnCall: Bool
    public var kdeconnectLanEnabled: Bool
    /// Show mirrored phone notifications as macOS notifications that open in
    /// the phone mirror when clicked (docs/phone-mirror.md). On by default,
    /// as iPhone Mirroring does; the phone decides which apps are mirrored.
    public var phoneBanners: Bool

    public init(
        tailscale: Bool = true,
        allowLan: Bool = false,
        intervalSeconds: Int = Self.defaultIntervalSeconds,
        permissionWaitSeconds: Int = Self.defaultPermissionWaitSeconds,
        formWaitSeconds: Int = Self.defaultFormWaitSeconds,
        kubeconfig: String = "",
        kubeContext: String = "",
        prometheusURL: String = "",
        ntfyURL: String = "",
        ntfyTopic: String = "",
        ghExtraRepos: String = "",
        execDir: String = "",
        autoStartAgent: Bool = true,
        clipboardSyncEnabled: Bool = false,
        pauseOnCall: Bool = false,
        kdeconnectLanEnabled: Bool = false,
        phoneBanners: Bool = true
    ) {
        self.tailscale = tailscale
        self.allowLan = allowLan
        self.intervalSeconds = Self.clampInterval(intervalSeconds)
        self.permissionWaitSeconds = Self.clampPermissionWait(permissionWaitSeconds)
        self.formWaitSeconds = Self.clampFormWait(formWaitSeconds)
        self.kubeconfig = kubeconfig.trimmingCharacters(in: .whitespacesAndNewlines)
        self.kubeContext = kubeContext.trimmingCharacters(in: .whitespacesAndNewlines)
        self.prometheusURL = prometheusURL.trimmingCharacters(in: .whitespacesAndNewlines)
        self.ntfyURL = ntfyURL.trimmingCharacters(in: .whitespacesAndNewlines)
        self.ntfyTopic = ntfyTopic.trimmingCharacters(in: .whitespacesAndNewlines)
        self.ghExtraRepos = ghExtraRepos.trimmingCharacters(in: .whitespacesAndNewlines)
        self.execDir = execDir.trimmingCharacters(in: .whitespacesAndNewlines)
        self.autoStartAgent = autoStartAgent
        self.clipboardSyncEnabled = clipboardSyncEnabled
        self.pauseOnCall = pauseOnCall
        self.kdeconnectLanEnabled = kdeconnectLanEnabled
        self.phoneBanners = phoneBanners
    }

    public static func clampInterval(_ seconds: Int) -> Int {
        min(maxIntervalSeconds, max(minIntervalSeconds, seconds))
    }

    public static func clampPermissionWait(_ seconds: Int) -> Int {
        min(maxPermissionWaitSeconds, max(minPermissionWaitSeconds, seconds))
    }

    public var clampedIntervalSeconds: Int { Self.clampInterval(intervalSeconds) }
    public var clampedPermissionWaitSeconds: Int { Self.clampPermissionWait(permissionWaitSeconds) }

    public static func clampFormWait(_ seconds: Int) -> Int {
        min(maxFormWaitSeconds, max(minFormWaitSeconds, seconds))
    }

    public var clampedFormWaitSeconds: Int { Self.clampFormWait(formWaitSeconds) }

    /// Whether both `ntfyURL` and `ntfyTopic` are configured so push notifications can work.
    public var notificationsConfigured: Bool {
        !ntfyURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && !ntfyTopic.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    /// Whether this settings struct has any non-default values configured.
    public var hasCustomConfiguration: Bool {
        self != RemoteSettings()
    }

    enum CodingKeys: String, CodingKey {
        case tailscale
        case allowLan = "allow_lan"
        case intervalSeconds = "interval_seconds"
        case permissionWaitSeconds = "permission_wait_seconds"
        case formWaitSeconds = "form_wait_seconds"
        case kubeconfig
        case kubeContext = "kube_context"
        case prometheusURL = "prometheus_url"
        case ntfyURL = "ntfy_url"
        case ntfyTopic = "ntfy_topic"
        case ghExtraRepos = "gh_extra_repos"
        case execDir = "exec_dir"
        case autoStartAgent = "auto_start_agent"
        case clipboardSyncEnabled = "clipboard_sync_enabled"
        case pauseOnCall = "pause_on_call"
        case kdeconnectLanEnabled = "kdeconnect_lan_enabled"
        case phoneBanners = "phone_banners"
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let tailscale = try c.decodeIfPresent(Bool.self, forKey: .tailscale) ?? true
        let allowLan = try c.decodeIfPresent(Bool.self, forKey: .allowLan) ?? false
        let interval = try c.decodeIfPresent(Int.self, forKey: .intervalSeconds) ?? Self.defaultIntervalSeconds
        let permWait = try c.decodeIfPresent(Int.self, forKey: .permissionWaitSeconds) ?? Self.defaultPermissionWaitSeconds
        let formWait = try c.decodeIfPresent(Int.self, forKey: .formWaitSeconds) ?? Self.defaultFormWaitSeconds
        let kubeconfig = try c.decodeIfPresent(String.self, forKey: .kubeconfig) ?? ""
        let kubeContext = try c.decodeIfPresent(String.self, forKey: .kubeContext) ?? ""
        let prometheusURL = try c.decodeIfPresent(String.self, forKey: .prometheusURL) ?? ""
        let ntfyURL = try c.decodeIfPresent(String.self, forKey: .ntfyURL) ?? ""
        let ntfyTopic = try c.decodeIfPresent(String.self, forKey: .ntfyTopic) ?? ""
        let ghExtraRepos = try c.decodeIfPresent(String.self, forKey: .ghExtraRepos) ?? ""
        let execDir = try c.decodeIfPresent(String.self, forKey: .execDir) ?? ""
        let autoStartAgent = try c.decodeIfPresent(Bool.self, forKey: .autoStartAgent) ?? true
        let clipboardSyncEnabled = try c.decodeIfPresent(Bool.self, forKey: .clipboardSyncEnabled) ?? false
        let pauseOnCall = try c.decodeIfPresent(Bool.self, forKey: .pauseOnCall) ?? false
        let kdeconnectLanEnabled = try c.decodeIfPresent(Bool.self, forKey: .kdeconnectLanEnabled) ?? false
        let phoneBanners = try c.decodeIfPresent(Bool.self, forKey: .phoneBanners) ?? true
        self.init(
            tailscale: tailscale,
            allowLan: allowLan,
            intervalSeconds: interval,
            permissionWaitSeconds: permWait,
            formWaitSeconds: formWait,
            kubeconfig: kubeconfig,
            kubeContext: kubeContext,
            prometheusURL: prometheusURL,
            ntfyURL: ntfyURL,
            ntfyTopic: ntfyTopic,
            ghExtraRepos: ghExtraRepos,
            execDir: execDir,
            autoStartAgent: autoStartAgent,
            clipboardSyncEnabled: clipboardSyncEnabled,
            pauseOnCall: pauseOnCall,
            kdeconnectLanEnabled: kdeconnectLanEnabled,
            phoneBanners: phoneBanners
        )
    }

    /// Builds the command-line flags for `vitruvian-remote-agent` from these settings
    /// and `profile`. Never emits `--ntfy-url` without `--ntfy-topic`, never emits
    /// `--ntfy-token-file` or `--prometheus-token-file` unless the file exists and is
    /// non-empty, and never emits `--exec-dir` unless the directory exists on disk,
    /// because `vitruvian-remote-agent` treats any of those mismatches as fatal at startup.
    public func agentArguments(
        for profile: RemoteProfile,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        nonEmptyFileExists: (URL) -> Bool = RemoteSettings.defaultNonEmptyFileExists,
        directoryExists: (String) -> Bool = RemoteSettings.defaultDirectoryExists
    ) -> [String] {
        var args: [String] = []
        let defaultConfigDir = home
            .appendingPathComponent(".config", isDirectory: true)
            .appendingPathComponent("vitruvian-remote-agent", isDirectory: true)
            .standardizedFileURL.path
        let profileConfigDir = profile.configDirURL.standardizedFileURL.path
        if profile.door == .extension || profileConfigDir != defaultConfigDir {
            args += ["--config-dir", profileConfigDir]
        }
        if !tailscale {
            args.append("--tailscale=false")
        }
        if allowLan {
            args.append("--lan")
        }
        if pauseOnCall {
            args.append("--pause-on-call")
        }
        if kdeconnectLanEnabled {
            args.append("--kdeconnect-lan")
        }
        let interval = clampedIntervalSeconds
        if interval != Self.defaultIntervalSeconds {
            args += ["--interval", "\(interval)s"]
        }
        let wait = clampedPermissionWaitSeconds
        if wait != Self.defaultPermissionWaitSeconds {
            args += ["--permission-wait", "\(wait)s"]
        }
        let formWait = clampedFormWaitSeconds
        if formWait != Self.defaultFormWaitSeconds {
            args += ["--form-wait", "\(formWait)s"]
        }
        let kcfg = kubeconfig.trimmingCharacters(in: .whitespacesAndNewlines)
        if !kcfg.isEmpty {
            args += ["--kubeconfig", kcfg]
        }
        let kctx = kubeContext.trimmingCharacters(in: .whitespacesAndNewlines)
        if !kctx.isEmpty {
            args += ["--kube-context", kctx]
        }
        let prom = prometheusURL.trimmingCharacters(in: .whitespacesAndNewlines)
        if !prom.isEmpty {
            args += ["--prometheus-url", prom]
            if nonEmptyFileExists(profile.prometheusTokenURL) {
                args += ["--prometheus-token-file", profile.prometheusTokenURL.path]
            }
        }
        let nurl = ntfyURL.trimmingCharacters(in: .whitespacesAndNewlines)
        let ntopic = ntfyTopic.trimmingCharacters(in: .whitespacesAndNewlines)
        if !nurl.isEmpty, !ntopic.isEmpty {
            args += ["--ntfy-url", nurl, "--ntfy-topic", ntopic]
            if nonEmptyFileExists(profile.ntfyTokenURL) {
                args += ["--ntfy-token-file", profile.ntfyTokenURL.path]
            }
        }
        let repos = ghExtraRepos.trimmingCharacters(in: .whitespacesAndNewlines)
        if !repos.isEmpty {
            args += ["--gh-extra-repos", repos]
        }
        let dir = execDir.trimmingCharacters(in: .whitespacesAndNewlines)
        if !dir.isEmpty {
            let expanded = Self.expandTilde(dir, home: home)
            if directoryExists(expanded) {
                args += ["--exec-dir", expanded]
            }
        }
        return args
    }

    public static func defaultNonEmptyFileExists(_ url: URL) -> Bool {
        guard let data = try? Data(contentsOf: url) else { return false }
        return !String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    public static func defaultDirectoryExists(_ path: String) -> Bool {
        var isDir: ObjCBool = false
        return FileManager.default.fileExists(atPath: path, isDirectory: &isDir) && isDir.boolValue
    }

    public static func expandTilde(
        _ path: String,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> String {
        if path == "~" { return home.path }
        if path.hasPrefix("~/") {
            return home.path + String(path.dropFirst(1))
        }
        return path
    }

    // MARK: - Importing from ~/Library/LaunchAgents/com.vitruvian.remote-agent.plist

    public struct ImportedPlistConfiguration: Equatable, Sendable {
        public var settings: RemoteSettings
        public var prometheusTokenFile: String?
        public var ntfyTokenFile: String?

        public init(
            settings: RemoteSettings,
            prometheusTokenFile: String? = nil,
            ntfyTokenFile: String? = nil
        ) {
            self.settings = settings
            self.prometheusTokenFile = prometheusTokenFile
            self.ntfyTokenFile = ntfyTokenFile
        }
    }

    /// Reads `ProgramArguments` from a LaunchAgent plist (`com.vitruvian.remote-agent.plist`)
    /// and turns its flags into a `RemoteSettings` struct plus any external token file paths.
    public static func importFromLaunchAgentPlist(at plistURL: URL) -> ImportedPlistConfiguration? {
        guard let data = try? Data(contentsOf: plistURL),
              let plist = try? PropertyListSerialization.propertyList(from: data, options: [], format: nil) as? [String: Any],
              let programArgs = plist["ProgramArguments"] as? [String],
              !programArgs.isEmpty
        else {
            return nil
        }
        return parseProgramArguments(programArgs)
    }

    /// Parses `ProgramArguments` from `vitruvian-remote-agent` (supports both `--flag value`
    /// and `--flag=value` syntax).
    public static func parseProgramArguments(_ programArgs: [String]) -> ImportedPlistConfiguration {
        var settings = RemoteSettings()
        var promTokFile: String?
        var ntfyTokFile: String?

        let flags = Array(programArgs.dropFirst())
        var idx = 0
        while idx < flags.count {
            let arg = flags[idx]
            let key: String
            let inlineValue: String?
            if let eq = arg.firstIndex(of: "=") {
                key = String(arg[..<eq])
                inlineValue = String(arg[arg.index(after: eq)...])
            } else {
                key = arg
                inlineValue = nil
            }
            func nextValue() -> String? {
                if let inlineValue { return inlineValue }
                guard idx + 1 < flags.count else { return nil }
                idx += 1
                return flags[idx]
            }
            switch key {
            case "--tailscale", "-tailscale":
                if let inlineValue {
                    settings.tailscale = (inlineValue.lowercased() != "false" && inlineValue != "0")
                } else if idx + 1 < flags.count, !flags[idx + 1].hasPrefix("-") {
                    idx += 1
                    let v = flags[idx].lowercased()
                    settings.tailscale = (v != "false" && v != "0")
                } else {
                    settings.tailscale = true
                }
            case "--lan", "-lan":
                if let inlineValue {
                    settings.allowLan = (inlineValue.lowercased() != "false" && inlineValue != "0")
                } else if idx + 1 < flags.count, !flags[idx + 1].hasPrefix("-") {
                    idx += 1
                    let v = flags[idx].lowercased()
                    settings.allowLan = (v != "false" && v != "0")
                } else {
                    settings.allowLan = true
                }
            case "--pause-on-call", "-pause-on-call":
                if let inlineValue {
                    settings.pauseOnCall = (inlineValue.lowercased() != "false" && inlineValue != "0")
                } else if idx + 1 < flags.count, !flags[idx + 1].hasPrefix("-") {
                    idx += 1
                    let v = flags[idx].lowercased()
                    settings.pauseOnCall = (v != "false" && v != "0")
                } else {
                    settings.pauseOnCall = true
                }
            case "--kdeconnect-lan", "-kdeconnect-lan":
                if let inlineValue {
                    settings.kdeconnectLanEnabled = (inlineValue.lowercased() != "false" && inlineValue != "0")
                } else if idx + 1 < flags.count, !flags[idx + 1].hasPrefix("-") {
                    idx += 1
                    let v = flags[idx].lowercased()
                    settings.kdeconnectLanEnabled = (v != "false" && v != "0")
                } else {
                    settings.kdeconnectLanEnabled = true
                }
            case "--interval", "-interval":
                if let v = nextValue(), let secs = parseDurationSeconds(v) {
                    settings.intervalSeconds = clampInterval(secs)
                }
            case "--permission-wait", "-permission-wait":
                if let v = nextValue(), let secs = parseDurationSeconds(v) {
                    settings.permissionWaitSeconds = clampPermissionWait(secs)
                }
            case "--form-wait", "-form-wait":
                if let v = nextValue(), let secs = parseDurationSeconds(v) {
                    settings.formWaitSeconds = clampFormWait(secs)
                }
            case "--kubeconfig", "-kubeconfig":
                if let v = nextValue() { settings.kubeconfig = v }
            case "--kube-context", "-kube-context":
                if let v = nextValue() { settings.kubeContext = v }
            case "--prometheus-url", "-prometheus-url":
                if let v = nextValue() { settings.prometheusURL = v }
            case "--prometheus-token-file", "-prometheus-token-file":
                if let v = nextValue(), !v.isEmpty { promTokFile = v }
            case "--ntfy-url", "-ntfy-url":
                if let v = nextValue() { settings.ntfyURL = v }
            case "--ntfy-topic", "-ntfy-topic":
                if let v = nextValue() { settings.ntfyTopic = v }
            case "--ntfy-token-file", "-ntfy-token-file":
                if let v = nextValue(), !v.isEmpty { ntfyTokFile = v }
            case "--gh-extra-repos", "-gh-extra-repos":
                if let v = nextValue() { settings.ghExtraRepos = v }
            case "--exec-dir", "-exec-dir":
                if let v = nextValue() { settings.execDir = v }
            default:
                break
            }
            idx += 1
        }
        return ImportedPlistConfiguration(
            settings: settings,
            prometheusTokenFile: promTokFile,
            ntfyTokenFile: ntfyTokFile
        )
    }

    /// Parses Go `time.Duration` strings like `"2s"`, `"2m"`, `"120s"`, or plain integer seconds.
    public static func parseDurationSeconds(_ text: String) -> Int? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if let plain = Int(trimmed) { return plain }
        if trimmed.hasSuffix("ms") {
            guard let ms = Double(trimmed.dropLast(2)) else { return nil }
            return Int((ms / 1000.0).rounded())
        }
        if trimmed.hasSuffix("s") {
            guard let secs = Double(trimmed.dropLast(1)) else { return nil }
            return Int(secs.rounded())
        }
        if trimmed.hasSuffix("m") {
            guard let mins = Double(trimmed.dropLast(1)) else { return nil }
            return Int((mins * 60.0).rounded())
        }
        return nil
    }
}

/// Manages reading and writing `RemoteSettings` (`settings.json`) and the `0600`
/// token/state files inside a `RemoteProfile`'s `configDirURL`.
public final class RemoteSettingsStore: @unchecked Sendable {
    public let profile: RemoteProfile
    private let lock = NSLock()

    public init(profile: RemoteProfile) {
        self.profile = profile
    }

    /// Reads `settings.json` for this profile. For `.app`, if `settings.json` does not
    /// exist yet, falls back to importing the flags from `com.vitruvian.remote-agent.plist`
    /// so an existing LaunchAgent installation's flags show up automatically.
    public func load() -> RemoteSettings {
        lock.lock()
        defer { lock.unlock() }
        if let data = try? Data(contentsOf: profile.settingsURL),
           let decoded = try? JSONDecoder().decode(RemoteSettings.self, from: data)
        {
            return decoded
        }
        if profile.door == .app,
           let plistURL = profile.launchAgentPlistURL,
           let imported = RemoteSettings.importFromLaunchAgentPlist(at: plistURL)
        {
            return imported.settings
        }
        return RemoteSettings()
    }

    /// Saves `settings` atomically under `FileLock` with `0600` permissions.
    public func save(_ settings: RemoteSettings) throws {
        lock.lock()
        defer { lock.unlock() }
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(settings)
        try FileLock.withExclusiveLock(for: profile.settingsURL) {
            try FileLock.writeAtomically(data, to: profile.settingsURL, permissions: 0o600)
        }
    }

    /// Mutates the stored settings atomically and returns the updated value.
    @discardableResult
    public func update(_ transform: (inout RemoteSettings) -> Void) throws -> RemoteSettings {
        var current = load()
        transform(&current)
        try save(current)
        return current
    }

    // MARK: - 0600 Token & State Files

    public var hasNtfyToken: Bool {
        RemoteSettings.defaultNonEmptyFileExists(profile.ntfyTokenURL)
    }

    public var hasPrometheusToken: Bool {
        RemoteSettings.defaultNonEmptyFileExists(profile.prometheusTokenURL)
    }

    public var isPairedOnDisk: Bool {
        RemoteSettings.defaultNonEmptyFileExists(profile.pairedURL)
    }

    public var pairedTimestampString: String? {
        guard let data = try? Data(contentsOf: profile.pairedURL) else { return nil }
        let text = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        return text.isEmpty ? nil : text
    }

    /// Reads `notify-enabled` from `configDirURL`. Matches `Store.NotifyEnabled()` in `macagent`:
    /// `"0"` means muted (`false`); anything else (including missing file) means enabled (`true`).
    public var notifyEnabledOnDisk: Bool {
        guard let data = try? Data(contentsOf: profile.notifyEnabledURL) else { return true }
        let text = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
        return text != "0"
    }

    public func setNotifyEnabledOnDisk(_ enabled: Bool) throws {
        let value = enabled ? "1\n" : "0\n"
        try FileLock.writeAtomically(Data(value.utf8), to: profile.notifyEnabledURL, permissions: 0o600)
    }

    /// The switch for each kind of push, from `notify-kinds` (a JSON object of kind to true or
    /// false). Matches `Store::notify_kinds()` in `macagent`: kinds the file doesn't name, and a
    /// missing or unreadable file, take ``NotifyKind/defaultOn``.
    public var notifyKindsOnDisk: [String: Bool] {
        var out = Dictionary(uniqueKeysWithValues: NotifyKind.all.map { ($0.id, $0.defaultOn) })
        guard let data = try? Data(contentsOf: profile.notifyKindsURL),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return out }
        for kind in NotifyKind.all {
            if let on = obj[kind.id] as? Bool, CFGetTypeID(obj[kind.id] as CFTypeRef) == CFBooleanGetTypeID() {
                out[kind.id] = on
            }
        }
        return out
    }

    /// Switches one kind of push on or off, writing every kind to `notify-kinds`. The helper reads
    /// the file when it starts, so restart it afterwards.
    public func setNotifyKindOnDisk(_ kind: String, _ on: Bool) throws {
        guard NotifyKind.all.contains(where: { $0.id == kind }) else {
            throw CocoaError(.featureUnsupported, userInfo: [NSLocalizedDescriptionKey: "unknown push kind \(kind)"])
        }
        var kinds = notifyKindsOnDisk
        kinds[kind] = on
        let data = try JSONSerialization.data(withJSONObject: kinds, options: [.sortedKeys])
        try FileLock.writeAtomically(data + Data("\n".utf8), to: profile.notifyKindsURL, permissions: 0o600)
    }

    public func saveNtfyToken(_ token: String) throws {
        let trimmed = token.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            try clearNtfyToken()
            return
        }
        try FileLock.writeAtomically(Data((trimmed + "\n").utf8), to: profile.ntfyTokenURL, permissions: 0o600)
    }

    public func clearNtfyToken() throws {
        if FileManager.default.fileExists(atPath: profile.ntfyTokenURL.path) {
            try FileManager.default.removeItem(at: profile.ntfyTokenURL)
        }
    }

    public func savePrometheusToken(_ token: String) throws {
        let trimmed = token.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            try clearPrometheusToken()
            return
        }
        try FileLock.writeAtomically(Data((trimmed + "\n").utf8), to: profile.prometheusTokenURL, permissions: 0o600)
    }

    public func clearPrometheusToken() throws {
        if FileManager.default.fileExists(atPath: profile.prometheusTokenURL.path) {
            try FileManager.default.removeItem(at: profile.prometheusTokenURL)
        }
    }
}

/// One kind of push the Mac helper sends (`notify.rs` `KINDS`, API v1.27).
public struct NotifyKind: Equatable, Sendable {
    public let id: String
    public let title: String
    public let defaultOn: Bool

    /// In the order settings show them. Only what waits for an answer is on by default.
    public static let all: [NotifyKind] = [
        NotifyKind(id: "questions", title: "Claude questions and screen pairing", defaultOn: true),
        NotifyKind(id: "waiting", title: "A session may be stuck waiting", defaultOn: false),
        NotifyKind(id: "turns", title: "A session finished a turn", defaultOn: false),
        NotifyKind(id: "prs", title: "Pull request checks passed or failed", defaultOn: false),
        NotifyKind(id: "antigravity", title: "Antigravity runs from the phone finished", defaultOn: false),
        NotifyKind(id: "mac", title: "Mac events (helper online, file received)", defaultOn: false),
    ]
}
