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

@MainActor
public class ConfigManager: ObservableObject {
    /// The app's settings, on the app's history and secrets: the parts of
    /// `VitruvianSpeakerEngine.app`.
    public static let shared = ConfigManager(
        configPath: ConfigManager.defaultConfigURL(), history: .shared, secrets: .shared, snoozeQueue: .shared,
        phoneLink: PhoneLinkStatusFile(url: VitruvianSpeakerProfile.app().phoneLinkStatusURL))

    @Published public var config: SpeakerConfig
    @Published public var recentBroadcasts: [BroadcastLogItem] = []
    @Published public private(set) var queuedCount: Int = 0
    /// What `phoneLink` last said: read again when the settings folder
    /// changes. Nil with no file, or no `phoneLink`.
    @Published public private(set) var phoneLinkStatus: PhoneLinkStatus?
    @Published public var isConnectedToGoogle: Bool = false
    @Published public var googleEmail: String?
    /// Set when the config file exists but does not read as a config (bad
    /// JSON, a wrong type, no permission). While set, nothing is saved: the
    /// in-memory settings are built-in defaults, and writing them would wipe
    /// whatever the phone, the CLI or the person put in the file. Cleared
    /// as soon as the file reads again.
    @Published public private(set) var configProblem: String?

    /// Whether a Gemini API key is saved (a blank one counts as none), as
    /// `checkConnection` last read it.
    @Published public private(set) var hasGeminiKey = false

    /// Told when an edit from outside (the phone, the CLI) changes the
    /// chat monitor's settings, so the running poller follows. Weak: the
    /// service holds this manager, not the other way round.
    public weak var chatMonitor: (any ChatMonitorControlling)?
    /// Told after settings load externally or save locally, and when a
    /// local snooze expiry timer fires.
    public var onConfigChange: (@MainActor () -> Void)?

    private let fileManager = FileManager.default
    private let configPath: URL
    /// The settings file this manager reads and writes.
    public var settingsURL: URL { configPath }
    private let file: SpeakerConfigFile
    /// The history list this manager adds to and shows.
    public let history: BroadcastHistory
    /// The snooze queue paired with this profile.
    public let snoozeQueue: SnoozeQueue
    /// The secrets the Google connection is read from.
    public let secrets: SecretStore
    /// Whether the phone's link was last seen down, beside the settings.
    public let phoneLink: PhoneLinkStatusFile?

    /// The bytes this process last wrote to the config file, so a change
    /// notification for our own save is not mistaken for someone else's edit.
    private var lastWritten: Data?
    private var watcher: DispatchSourceFileSystemObject?
    private var snoozeExpiryTimer: Timer?

    /// The config lives at ~/.gemini/speaker_broadcast.json because the
    /// `speaker-broadcast` CLI and the Gemini/Antigravity skills read the same
    /// file; moving it would silently split the two. Only non-secret settings
    /// are stored here (see SecretStore for tokens).
    nonisolated public static func defaultConfigURL() -> URL {
        FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".gemini/speaker_broadcast.json")
    }

    nonisolated public static func defaultHistoryURL() -> URL {
        BroadcastHistory.defaultURL()
    }

    public convenience init(
        configPath: URL = ConfigManager.defaultConfigURL(),
        historyPath: URL = ConfigManager.defaultHistoryURL(),
        secrets: SecretStore = .shared,
        snoozeQueue: SnoozeQueue? = nil,
        fileSystem: ConfigFileSystem = LocalConfigFileSystem()
    ) {
        let queue = snoozeQueue ?? SnoozeQueue(
            fileURL: configPath.deletingLastPathComponent().appendingPathComponent("speaker_snooze_queue.json"))
        self.init(
            configPath: configPath, history: BroadcastHistory(fileURL: historyPath),
            secrets: secrets, snoozeQueue: queue, fileSystem: fileSystem)
    }

    /// The settings at `configPath`, adding to `history` and reading the
    /// Google connection from `secrets`: the objects an engine shares.
    public init(
        configPath: URL,
        history: BroadcastHistory,
        secrets: SecretStore,
        snoozeQueue: SnoozeQueue = .shared,
        phoneLink: PhoneLinkStatusFile? = nil,
        fileSystem: ConfigFileSystem = LocalConfigFileSystem()
    ) {
        self.phoneLink = phoneLink
        self.configPath = configPath
        self.file = SpeakerConfigFile(url: configPath, fileSystem: fileSystem)
        self.history = history
        self.secrets = secrets
        self.snoozeQueue = snoozeQueue
        self.config = SpeakerConfig()
        loadConfig()
        reloadHistory()
        refreshQueuedCount()
        refreshPhoneLink()
        checkConnection()
    }

    /// Reads the file. No file: the defaults are written, so the CLI and
    /// the phone find one. A file that does not read: the defaults stay in
    /// memory, `configProblem` says why, and nothing is written.
    public func loadConfig() {
        switch file.read() {
        case .missing:
            configProblem = nil
            saveConfig()
        case .loaded(let loaded):
            configProblem = nil
            config = loaded
            scheduleSnoozeExpiryRefresh()
        case .unreadable(let why):
            configProblem = why.localizedDescription
            print("Error loading speaker config: \(why.localizedDescription)")
        }
        refreshQueuedCount()
    }

    /// Saves, or logs why not. False when nothing was written.
    @discardableResult
    public func saveConfig() -> Bool {
        do {
            try trySaveConfig()
            return true
        } catch {
            print("Error saving speaker config: \(error.localizedDescription)")
            return false
        }
    }

    /// Saves, merged into the file so keys other writers own survive.
    /// Throws, writing nothing, while `configProblem` is set or when the
    /// file on disk has stopped reading as a config since it was loaded.
    public func trySaveConfig() throws {
        if let configProblem {
            throw ConfigFileError.unreadable(path: configPath.path, reason: "refusing to save: \(configProblem)")
        }
        do {
            lastWritten = try file.write(config)
            refreshQueuedCount()
            scheduleSnoozeExpiryRefresh()
            onConfigChange?()
        } catch let error as ConfigFileError {
            configProblem = error.localizedDescription
            throw error
        }
    }

    /// Re-reads the config when something other than this process changes the
    /// file: the `speaker-broadcast` CLI, a skill, or the Mac agent acting for
    /// the phone. Without this the menu bar kept showing whatever it loaded at
    /// launch and would write that stale copy back on its next save, silently
    /// undoing the remote change.
    ///
    /// The DIRECTORY is watched, not the file. Every writer here (including
    /// `saveConfig`) replaces the file atomically, which is a rename: a
    /// descriptor on the old file would see one delete event and then watch
    /// an unlinked inode forever.
    public func startWatchingConfigFile() {
        guard watcher == nil else { return }
        let folder = configPath.deletingLastPathComponent()
        if !fileManager.fileExists(atPath: folder.path) {
            try? fileManager.createDirectory(at: folder, withIntermediateDirectories: true)
        }
        let fd = open(folder.path, O_EVTONLY)
        guard fd >= 0 else { return }
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: fd, eventMask: [.write, .rename, .delete], queue: .main)
        source.setEventHandler { [weak self] in self?.folderChanged() }
        source.setCancelHandler { close(fd) }
        source.resume()
        watcher = source
    }

    /// Told on every change in the watched folder, after the settings are
    /// re-read. The app reads its role from the choice file here, which sits
    /// in the same folder (`~/.gemini/speaker_door.json`), so a choice made
    /// in the extension reaches it within a second.
    public var onFolderChange: (@MainActor () -> Void)?

    /// Something in the watched folder changed: the settings are re-read,
    /// queued items are counted again, then `onFolderChange` is told.
    public func folderChanged() {
        reloadIfChangedExternally()
        refreshQueuedCount()
        refreshPhoneLink()
        onFolderChange?()
    }

    public func stopWatchingConfigFile() {
        watcher?.cancel()
        watcher = nil
        snoozeExpiryTimer?.invalidate()
        snoozeExpiryTimer = nil
    }

    public func refreshPhoneLink() {
        let status = phoneLink?.read()
        if phoneLinkStatus != status { phoneLinkStatus = status }
    }

    /// When the phone outage the menu shows began: phone output on and
    /// the link last seen down. Nil otherwise.
    public var phoneOutageSince: Date? {
        PhoneLinkStatusFile.outageSince(phoneLinkStatus, config: config)
    }

    public func refreshQueuedCount() {
        let count = snoozeQueue.count()
        if queuedCount != count { queuedCount = count }
    }

    private func scheduleSnoozeExpiryRefresh() {
        snoozeExpiryTimer?.invalidate()
        snoozeExpiryTimer = nil
        guard let until = config.snoozeUntil else { return }
        let remaining = until.timeIntervalSinceNow
        guard remaining > 0 else { return }
        let delay = remaining + 0.05
        snoozeExpiryTimer = Timer.scheduledTimer(withTimeInterval: delay, repeats: false) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.objectWillChange.send()
                self.refreshQueuedCount()
                self.onConfigChange?()
            }
        }
    }

    /// Applies the on-disk config when it differs from what this process
    /// last wrote. Public so a test can drive it without a real file event.
    ///
    /// A file that no longer reads sets `configProblem` (so nothing saves
    /// over it) and keeps the settings in memory. A chat-monitor change is
    /// passed on to `chatMonitor`, which starts, stops or restarts to match.
    public func reloadIfChangedExternally() {
        guard let data = try? file.fileSystem.read(configPath), data != lastWritten else { return }
        switch file.decode(data) {
        case .loaded(let fresh):
            lastWritten = data
            configProblem = nil
            let before = config.effectiveChatMonitor
            if fresh != config { config = fresh }
            reconcileChatMonitor(from: before, to: fresh.effectiveChatMonitor)
            refreshQueuedCount()
            scheduleSnoozeExpiryRefresh()
            onConfigChange?()
        case .unreadable(let why):
            configProblem = why.localizedDescription
        case .missing:
            break
        }
    }

    private func reconcileChatMonitor(from before: ChatMonitorConfig, to after: ChatMonitorConfig) {
        guard let monitor = chatMonitor else { return }
        switch ChatMonitorReconciliation.decide(old: before, new: after, isRunning: monitor.isRunning) {
        case .none: break
        case .start: monitor.start()
        case .stop: monitor.stop()
        case .restart:
            monitor.stop()
            monitor.start()
        }
    }

    /// Applies one setting change through `SettingsActions.applySet`, saves
    /// the file, and reconciles `chatMonitor` when chat-monitor settings change.
    @discardableResult
    public func setSetting(
        _ key: SettingsCatalog.Key,
        value: SettingsActions.Value,
        clampNumbers: Bool = true,
        secrets: Secrets? = nil,
        systemVoices: [LocalVoice] = []
    ) throws -> SettingsActions.SetResult {
        let before = config
        var draft = config
        let result = try SettingsActions.applySet(
            key: key,
            value: value,
            to: &draft,
            secrets: secrets ?? self.secrets.load(),
            systemVoices: systemVoices,
            clampNumbers: clampNumbers
        )
        guard draft != before else { return result }
        config = draft
        guard saveConfig() else {
            config = before
            throw ConfigFileError.unreadable(path: configPath.path, reason: configProblem ?? "could not save")
        }
        if draft.effectiveChatMonitor != before.effectiveChatMonitor {
            reconcileChatMonitor(from: before.effectiveChatMonitor, to: draft.effectiveChatMonitor)
        }
        return result
    }

    /// Applies one setting change through `SettingsActions.applySet` and saves;
    /// returns `true` when the setting changed and was written to disk.
    @discardableResult
    public func applySetting(
        _ key: SettingsCatalog.Key,
        _ value: SettingsActions.Value,
        clampNumbers: Bool = true,
        secrets: Secrets? = nil,
        systemVoices: [LocalVoice] = []
    ) -> Bool {
        let before = config
        guard (try? setSetting(key, value: value, clampNumbers: clampNumbers, secrets: secrets, systemVoices: systemVoices)) != nil else {
            return false
        }
        return config != before
    }

    /// Saves the Gemini API key (blank clears it) and updates
    /// `hasGeminiKey` at once.
    public func saveGeminiKey(_ key: String) throws {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        try secrets.update { $0.geminiApiKey = trimmed.isEmpty ? nil : trimmed }
        checkConnection()
    }

    /// Applies one row of the Style picker (`StyleChoice.value`) through
    /// `SettingsActions.applyStyleChoice` and saves both settings at once;
    /// `true` when anything changed and was written to disk.
    @discardableResult
    public func applyStyleChoice(_ value: String) -> Bool {
        let before = config
        var draft = config
        guard (try? SettingsActions.applyStyleChoice(value, to: &draft)) == true else { return false }
        config = draft
        guard saveConfig() else {
            config = before
            return false
        }
        return true
    }

    /// Switches one chat source here, saves, and brings `chatMonitor`
    /// along as an edit on disk would: on from all off starts it, the last
    /// one off stops it, any other change restarts it. A change this
    /// process saves is not seen by the file watcher (`lastWritten`), so
    /// without this the menu bar's switches would leave the monitor as it
    /// was. False, with nothing changed, when the value was already so or
    /// the file would not take it.
    @discardableResult
    public func setChatSource(_ source: WritableKeyPath<ChatMonitorConfig, Bool>, _ isOn: Bool) -> Bool {
        guard config.effectiveChatMonitor[keyPath: source] != isOn else { return false }
        switch source {
        case \.slackEnabled:
            return applySetting(.slackEnabled, .bool(isOn))
        case \.googleChatEnabled:
            return applySetting(.googleChatEnabled, .bool(isOn))
        case \.beeperEnabled:
            return applySetting(.beeperEnabled, .bool(isOn))
        case \.courierEnabled:
            return applySetting(.courierEnabled, .bool(isOn))
        default:
            let before = config.effectiveChatMonitor
            guard before[keyPath: source] != isOn else { return false }
            config.effectiveChatMonitor[keyPath: source] = isOn
            guard saveConfig() else {
                config.effectiveChatMonitor = before
                return false
            }
            reconcileChatMonitor(from: before, to: config.effectiveChatMonitor)
            return true
        }
    }

    /// Mutes one Beeper network (`reading` false) or reads it again, and
    /// saves. The monitor is left alone: each poll reads the mutes fresh,
    /// and a restart would drop what arrived meanwhile. False, with
    /// nothing changed, when it was already so or the file would not take it.
    @discardableResult
    public func setBeeperNetwork(_ key: String, reading: Bool) -> Bool {
        setNetwork(key, of: .beeper, reading: reading)
    }

    /// Reads one of Courier's networks although Vitruvian Speaker's own Slack or
    /// Google Chat reader covers it, or leaves it to that reader again,
    /// and saves. The monitor restarts so the accounts are sorted again.
    @discardableResult
    public func setCourierReadsAnyway(_ key: String, _ isOn: Bool) -> Bool {
        let before = config.effectiveChatMonitor
        SettingsActions.applySetReadAnyway(key: key, on: isOn, to: &config)
        let after = config.effectiveChatMonitor
        guard after != before else { return false }
        guard saveConfig() else {
            config.effectiveChatMonitor = before
            return false
        }
        reconcileChatMonitor(from: before, to: after)
        return true
    }

    /// The same, for a network in `app`'s own list (Beeper's or Courier's).
    @discardableResult
    public func setNetwork(_ key: String, of app: ChatApp, reading: Bool) -> Bool {
        let before = config.effectiveChatMonitor
        SettingsActions.applySetNetwork(app: app, key: key, reading: reading, to: &config)
        let after = config.effectiveChatMonitor
        guard after.mutedNetworks(for: app) != before.mutedNetworks(for: app) else { return false }
        guard saveConfig() else {
            config.effectiveChatMonitor = before
            return false
        }
        return true
    }

    /// Switches one coding agent's announcements and saves. False, with
    /// nothing changed, when it was already so or the file would not take it.
    @discardableResult
    public func setAnnounces(_ agent: CodingAgent, _ isOn: Bool) -> Bool {
        guard config.announces(agent) != isOn else { return false }
        return applySetting(SettingsCatalog.Key.forAgent(agent), .bool(isOn))
    }

    public func toggleEnabled() {
        _ = applySetting(.enabled, .bool(!config.enabled))
    }

    public func setTarget(_ targetKey: String) {
        if !applySetting(.defaultTarget, .string(targetKey)) {
            guard config.defaultTarget != targetKey else { return }
            config.defaultTarget = targetKey
            saveConfig()
        }
    }

    public func removeTarget(_ key: String) {
        SettingsActions.removeSpeaker(key, from: &config)
        saveConfig()
    }

    @discardableResult
    public func applyDiscovery(
        structure: HomeStructure,
        targets: [String: SpeakerDevice],
        homes: [HomeStructure]? = nil
    ) -> Bool {
        guard !targets.isEmpty else { return false }
        let changed = config.applyDiscovery(
            structureId: structure.id,
            structureName: structure.name,
            targets: targets,
            homes: homes
        )
        if changed { saveConfig() }
        return changed
    }

    @discardableResult
    public func rememberHomes(_ homes: [HomeStructure]) -> Bool {
        let changed = config.rememberHomes(homes)
        if changed { saveConfig() }
        return changed
    }

    /// Adds `item` to the history file -- under its lock, on top of whatever
    /// the CLI or the Stop hook added meanwhile -- and shows the result. If
    /// the file cannot be written the entry still shows, as before.
    public func addLogItem(_ item: BroadcastLogItem) {
        do {
            recentBroadcasts = try history.append(item)
        } catch {
            print("Error saving broadcast history: \(error.localizedDescription)")
            recentBroadcasts = Array(([item] + recentBroadcasts).prefix(BroadcastHistory.limit))
        }
    }

    /// Re-reads the history file, so entries `VitruvianSpeaker --say`, the Stop
    /// hook or another copy of the app wrote show up. The menu calls this
    /// each time it opens.
    public func reloadHistory() {
        let items = history.load()
        if items != recentBroadcasts { recentBroadcasts = items }
    }

    /// Re-reads the secret store once and updates two things: the Google
    /// login, "connected" when a refresh token is present, and
    /// `hasGeminiKey`, true when a non-blank Gemini key is saved. The menu
    /// and Settings call it as they open, so a key saved elsewhere (the CLI,
    /// sync-secrets) shows then; views read the result, never the file, as
    /// they draw.
    public func checkConnection() {
        let saved = secrets.load()
        let google = saved.google
        isConnectedToGoogle = !(google?.refreshToken.isEmpty ?? true)
        googleEmail = google?.email
        let hasKey = !(saved.geminiApiKey ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        if hasGeminiKey != hasKey { hasGeminiKey = hasKey }
    }
}
