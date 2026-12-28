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

import AppKit
import Foundation
import RemoteMenuCore
import VitruvianToolKit
import VitruvianToolProtocol

/// Coordinates the Vitruvian Remote extension (`dev.vitruvian.remote`): manages
/// settings, coexistence with the standalone app, `vitruvian-remote-agent` supervision,
/// QR and 6-digit pairing, and Protocol 2 panel events and commands.
public final class RemoteToolController: @unchecked Sendable {
    public static let islandPanelID = "remote"
    public static let smsPanelID = "sms"
    public static let phoneFilesPanelID = "phoneFiles"
    public static let settingsPanelID = "settings"

    public enum Command {
        public static let pairWithQR = "pairWithQR"
        public static let restartAgent = "restartAgent"
        public static let toggleNotifications = "toggleNotifications"
        public static let togglePermissionHook = "togglePermissionHook"
        public static let copyMCPCommand = "copyMCPCommand"
        public static let openLog = "openLog"
        public static let pingPhone = "pingPhone"
        public static let ringPhone = "ringPhone"
        public static let mirrorPhone = "mirrorPhone"
        public static let shareFileToPhone = "shareFileToPhone"
        public static let shareFinderSelection = "shareFinderSelection"
        public static let shareUrlToPhone = "shareUrlToPhone"
        public static let shareTextToPhone = "shareTextToPhone"
        public static let exportPhoneContacts = "exportPhoneContacts"
        public static let toggleClipboardSync = "toggleClipboardSync"
        public static let silenceIncomingCall = "silenceIncomingCall"
        public static let togglePauseOnCall = "togglePauseOnCall"
        public static let toggleKeepAwake = "toggleKeepAwake"

        public static let all: [String] = [
            pairWithQR,
            restartAgent,
            toggleNotifications,
            togglePermissionHook,
            copyMCPCommand,
            openLog,
            pingPhone,
            ringPhone,
            mirrorPhone,
            shareFileToPhone,
            shareFinderSelection,
            shareUrlToPhone,
            shareTextToPhone,
            exportPhoneContacts,
            toggleClipboardSync,
            silenceIncomingCall,
            togglePauseOnCall,
            toggleKeepAwake,
        ]
    }

    public let profile: RemoteProfile
    public let appProfile: RemoteProfile
    public let home: URL
    public let settingsStore: RemoteSettingsStore
    public let supervisor: AgentSupervisor
    public let continuityClient: ContinuityClient
    public let commsClient: CommsClient
    public let slice3Client: Slice3Client
    public let slice4Client: Slice4Client
    public let clipboardWatcher: ClipboardWatcher
    private let macEventsSubscriber: MacEventsSubscriber
    private var presenterOverlay: PresenterOverlayWindow?
    private let pickShareFile: @Sendable () -> URL?
    private let resolveFinderOrClipboardFiles: @Sendable () -> [URL]
    private let readClipboardString: @Sendable () -> String?
    private let saveDownloadedFile: @Sendable (String, Data) -> URL?
    private let pollSnapshot: @Sendable () -> StatusSnapshot
    private let resolveTailscaleAddress: @Sendable () -> String?
    private let resolveLanAddress: @Sendable () -> String?
    private let checkStandaloneInstalled: @Sendable () -> Bool
    private let checkStandaloneAppBundleExists: @Sendable () -> Bool
    private let terminateStandaloneApp: @Sendable () -> Void
    private let trashStandaloneAppBundle: @Sendable () -> Void
    private var liveLock: LiveLock?
    /// Hands a mirrored phone notification to the extension's loop, which
    /// posts it as a banner (`postPhoneBanner`); main.swift sets it.
    public var phoneBannerSink: (@Sendable (PhoneNotificationItem) -> Void)?
    /// What each recent banner opens, by its number. Read and written on the
    /// extension's loop only.
    private var bannerTargets: [String: PhoneNotificationItem] = [:]
    private var bannerOrder: [String] = []
    private var bannerCount = 0
    public static let maxBannerTargets = 64
    /// Phone mirroring (docs/phone-mirror.md); its log sits beside the agent's.
    /// Under the fake status the tests use, it finds neither adb nor the mirror
    /// window, so pressing
    /// Mirror Phone in a test never reaches a real phone (on 2026-12-16 the
    /// conformance checker's tap opened two real mirror windows).
    public private(set) lazy var mirror: PhoneMirror = {
        let findsNothing: @Sendable (String) -> URL? = { _ in nil }
        return PhoneMirror(
            logURL: profile.logURL.deletingLastPathComponent().appendingPathComponent("vitruvian-remote-mirror.log"),
            findTool: mirrorFindsTools ? nil : findsNothing
        )
    }()
    private let mirrorFindsTools: Bool

    public private(set) var section: RemotePages.SettingsSection = .general
    public private(set) var activeQR: RemotePages.ActiveQRSession?
    public private(set) var pairCodeDraft: String = ""
    public private(set) var confirmingUnpair: Bool = false
    public private(set) var confirmingUseExtension: Bool = false
    public private(set) var choiceDraft = RemotePages.ChoiceConfirmationDraft()
    public private(set) var notice: String?
    /// Whether the app draws sections (`ui.sections`), as its hello said:
    /// `App.supports(.sections)`. Set once the app has said hello.
    public var offersSections = false
    public var offersMessages = false
    public var offersComposer = false
    public private(set) var lastSnapshot: StatusSnapshot = StatusSnapshot(state: .down)
    public private(set) var phoneNotifications: [PhoneNotificationItem] = []
    public private(set) var smsThreads: [SmsThreadItem] = []
    public private(set) var selectedSmsThreadId: String?
    public private(set) var smsMessages: [SmsMessageItem] = []
    public private(set) var contacts: [PhoneContactItem] = []
    public private(set) var contactQueryDraft: String = ""
    public private(set) var smsRecipientDraft: String = ""
    public private(set) var smsBodyDraft: String = ""
    public private(set) var smsConfirmingSend: Bool = false
    public private(set) var smsAttachmentsByPartId: [String: SmsAttachmentItem] = [:]
    public private(set) var smsAttachmentDraft: RemotePages.SmsComposerAttachment?
    public private(set) var phoneMedia: PhoneMediaState = PhoneMediaState()
    public private(set) var phoneVolume: PhoneVolumeState = PhoneVolumeState()
    public private(set) var macCommands: MacCommandsState = MacCommandsState()
    public private(set) var phoneCommands: PhoneCommandsState = PhoneCommandsState()
    public private(set) var phoneSafRoots: [PhoneSafRoot] = []
    public private(set) var selectedSafRootId: String?
    public private(set) var currentSafPath: String = ""
    public private(set) var phoneSafEntries: [PhoneSafEntry] = []
    public private(set) var confirmingSafDeletePath: String?
    public private(set) var kdePeers: KdeConnectPeersState = KdeConnectPeersState()
    public private(set) var batteryAlert: BatteryAlertSettings = BatteryAlertSettings()
    public private(set) var batteryThresholdDraft: String = "15"
    public private(set) var appRules: AppRulesState = AppRulesState()
    public private(set) var rulePackageDraft: String = ""
    public private(set) var ruleMirrorDraft: Bool = true
    public private(set) var rulePauseMediaDraft: Bool = false
    public private(set) var ruleMuteMacDraft: Bool = false
    public private(set) var shareUrlDraft: String = ""
    public private(set) var phoneKeyboardDraft: String = ""
    private var lastStatusSent: RemotePages.StatusMark?
    private let agentClient: AgentClient
    private let hasCustomPollSnapshot: Bool
    private var lastTailnetProbeAt: Date?
    private var lastBackgroundPollAt: Date?
    public static let idlePollInterval: TimeInterval = 15
    public static let tailnetProbeInterval: TimeInterval = 60

    public init(
        profile: RemoteProfile,
        appProfile: RemoteProfile? = nil,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        supervisor: AgentSupervisor? = nil,
        continuityClient: ContinuityClient? = nil,
        commsClient: CommsClient? = nil,
        slice3Client: Slice3Client? = nil,
        slice4Client: Slice4Client? = nil,
        clipboardWatcher: ClipboardWatcher? = nil,
        pickShareFile: (@Sendable () -> URL?)? = nil,
        resolveFinderOrClipboardFiles: (@Sendable () -> [URL])? = nil,
        readClipboardString: (@Sendable () -> String?)? = nil,
        saveDownloadedFile: (@Sendable (String, Data) -> URL?)? = nil,
        pollSnapshot: (@Sendable () -> StatusSnapshot)? = nil,
        resolveTailscaleAddress: @escaping @Sendable () -> String? = QRPairing.tailscaleAddress,
        resolveLanAddress: @escaping @Sendable () -> String? = QRPairing.lanAddress,
        checkStandaloneInstalled: (@Sendable () -> Bool)? = nil,
        checkStandaloneAppBundleExists: (@Sendable () -> Bool)? = nil,
        terminateStandaloneApp: @escaping @Sendable () -> Void = RemoteToolController.defaultTerminateStandaloneApp,
        trashStandaloneAppBundle: @escaping @Sendable () -> Void = RemoteToolController.defaultTrashStandaloneAppBundle,
        mirrorFindsTools: Bool = true
    ) {
        self.mirrorFindsTools = mirrorFindsTools
        self.profile = profile
        let resolvedAppProfile = appProfile ?? .app(home: home)
        self.appProfile = resolvedAppProfile
        self.home = home
        self.settingsStore = RemoteSettingsStore(profile: profile)
        self.supervisor = supervisor ?? AgentSupervisor(profile: profile, home: home)
        let resolvedContinuity = continuityClient ?? ContinuityClient(tokenURL: profile.tokenURL)
        self.continuityClient = resolvedContinuity
        self.commsClient = commsClient ?? CommsClient(continuityClient: resolvedContinuity)
        self.slice3Client = slice3Client ?? Slice3Client(continuityClient: resolvedContinuity)
        self.slice4Client = slice4Client ?? Slice4Client(continuityClient: resolvedContinuity)
        self.clipboardWatcher = clipboardWatcher ?? ClipboardWatcher()
        self.macEventsSubscriber = MacEventsSubscriber(baseURL: resolvedContinuity.baseURL, tokenURL: profile.tokenURL)
        self.pickShareFile = pickShareFile ?? RemoteToolController.defaultPickShareFile
        self.resolveFinderOrClipboardFiles = resolveFinderOrClipboardFiles ?? RemoteToolController.defaultResolveFinderOrClipboardFiles
        self.readClipboardString = readClipboardString ?? { NSPasteboard.general.string(forType: .string) }
        self.saveDownloadedFile = saveDownloadedFile ?? RemoteToolController.defaultSaveDownloadedFile
        let client = AgentClient(binaryURL: profile.agentBinaryURL)
        self.agentClient = client
        self.hasCustomPollSnapshot = pollSnapshot != nil
        self.pollSnapshot = pollSnapshot ?? { client.snapshotSync() }
        self.resolveTailscaleAddress = resolveTailscaleAddress
        self.resolveLanAddress = resolveLanAddress
        self.checkStandaloneInstalled = checkStandaloneInstalled ?? {
            RemoteCoexistence.isStandaloneInstalled(home: home)
        }
        self.checkStandaloneAppBundleExists = checkStandaloneAppBundleExists ?? {
            RemoteCoexistence.defaultAppBundlePaths(home: home).contains {
                FileManager.default.fileExists(atPath: $0)
            }
        }
        self.terminateStandaloneApp = terminateStandaloneApp
        self.trashStandaloneAppBundle = trashStandaloneAppBundle
    }

    /// Builds a controller configured from environment variables (for hermetic conformance
    /// tests) or the live Vitruvian tool execution environment.
    public static func fromEnvironment(
        env: [String: String] = ProcessInfo.processInfo.environment,
        programPath: String = CommandLine.arguments.first ?? ""
    ) -> RemoteToolController {
        let home: URL
        if let customHome = env["REMOTETOOL_HOME"], !customHome.isEmpty {
            home = URL(fileURLWithPath: customHome, isDirectory: true)
        } else {
            home = FileManager.default.homeDirectoryForCurrentUser
        }

        let programURL = URL(fileURLWithPath: programPath)
        let resolvedFolders = RemoteProfile.extensionFolders(program: programURL)
        let dataFolder: URL
        if let customData = env["REMOTETOOL_DATA_FOLDER"], !customData.isEmpty {
            dataFolder = URL(fileURLWithPath: customData, isDirectory: true)
        } else if let resolved = resolvedFolders?.data {
            dataFolder = resolved
        } else {
            dataFolder = URL(fileURLWithPath: FileManager.default.currentDirectoryPath, isDirectory: true)
        }

        let toolFolder: URL?
        if let customTool = env["REMOTETOOL_TOOL_FOLDER"], !customTool.isEmpty {
            toolFolder = URL(fileURLWithPath: customTool, isDirectory: true)
        } else if let resolved = resolvedFolders?.tool {
            toolFolder = resolved
        } else {
            let parent = programURL.deletingLastPathComponent().deletingLastPathComponent()
            toolFolder = FileManager.default.fileExists(atPath: parent.path) ? parent : nil
        }

        let extProfile = RemoteProfile.extension(
            dataFolder: dataFolder,
            toolFolder: toolFolder,
            home: home
        )
        let appProfile = RemoteProfile.app(home: home)

        let allowSpawn: Bool
        let runner: AgentSupervisor.CommandRunner
        if let cmdOverride = env["REMOTETOOL_AGENT_COMMAND"] {
            allowSpawn = false
            if cmdOverride.isEmpty {
                runner = { exe, args in
                    Self.simulatedCommandRunner(
                        exe: exe,
                        args: args,
                        profile: extProfile,
                        claudeSettingsURL: ClaudeHookInspector.defaultSettingsURL(home: home)
                    )
                }
            } else {
                runner = { _, args in
                    Runner.runSync(URL(fileURLWithPath: cmdOverride), args)
                }
            }
        } else {
            allowSpawn = true
            runner = Runner.runSync
        }

        let sup = AgentSupervisor(
            profile: extProfile,
            home: home,
            claudeSettingsURL: ClaudeHookInspector.defaultSettingsURL(home: home),
            allowChildSpawn: allowSpawn,
            runCommand: runner
        )

        let pollFn: (@Sendable () -> StatusSnapshot)?
        if let statusMode = env["REMOTETOOL_FAKE_STATUS"], !statusMode.isEmpty {
            pollFn = {
                switch statusMode {
                case "down":
                    return StatusSnapshot(state: .down)
                case "unpaired":
                    return StatusSnapshot(
                        state: .running(version: "1.9.1"),
                        health: AgentHealth(ok: true, agentVersion: "1.9.1", paired: false, sampleAgeMs: 200),
                        phone: PhoneLink(connected: false, tools: []),
                        tailnetReachable: true
                    )
                default:
                    return StatusSnapshot(
                        state: .running(version: "1.9.1"),
                        health: AgentHealth(
                            ok: true,
                            agentVersion: "1.9.1",
                            paired: true,
                            sampleAgeMs: 180,
                            notify: .init(configured: true, enabled: true)
                        ),
                        phone: PhoneLink(
                            connected: true,
                            device: .init(model: "Pixel Fold", android: "16"),
                            since: "2026-10-15T16:00:00Z",
                            tools: ["sms.list", "notifications.list"]
                        ),
                        tailnetReachable: true
                    )
                }
            }
        } else {
            pollFn = nil
        }

        let tsFn: @Sendable () -> String?
        if let fakeTS = env["REMOTETOOL_TAILSCALE_ADDRESS"] {
            tsFn = { fakeTS.isEmpty ? nil : fakeTS }
        } else {
            tsFn = QRPairing.tailscaleAddress
        }

        let lanFn: @Sendable () -> String?
        if let fakeLAN = env["REMOTETOOL_LAN_ADDRESS"] {
            lanFn = { fakeLAN.isEmpty ? nil : fakeLAN }
        } else {
            lanFn = QRPairing.lanAddress
        }

        let standaloneFn: (@Sendable () -> Bool)?
        if let fakeStandalone = env["REMOTETOOL_STANDALONE_INSTALLED"] {
            standaloneFn = { fakeStandalone == "1" || fakeStandalone.lowercased() == "true" }
        } else {
            standaloneFn = nil
        }

        let simulatedContinuity: ContinuityClient?
        let simulatedComms: CommsClient?
        let simulatedSlice3: Slice3Client?
        if let cmdOverride = env["REMOTETOOL_AGENT_COMMAND"], cmdOverride.isEmpty {
            let client = ContinuityClient(tokenURL: extProfile.tokenURL) { _, url, _, _ in
                switch url.path {
                case "/v1/phone/notifications":
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"notifications\":[]}".utf8)))
                case "/v1/phone/sms/threads":
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"threads\":[]}".utf8)))
                case "/v1/phone/sms/messages":
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"messages\":[]}".utf8)))
                case "/v1/phone/contacts":
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"contacts\":[]}".utf8)))
                case "/v1/phone/media":
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"available\":false,\"reason\":\"\",\"active_session_id\":\"\",\"sessions\":[]}".utf8)))
                case "/v1/phone/volume":
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"streams\":[]}".utf8)))
                case "/v1/inhibit":
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"active\":false,\"reasons\":[],\"expires_at\":null}".utf8)))
                default:
                    return .success(ContinuityClient.HTTPResponse(status: 200, body: Data("{\"ok\":true}".utf8)))
                }
            }
            simulatedContinuity = client
            simulatedComms = CommsClient(continuityClient: client)
            simulatedSlice3 = Slice3Client(continuityClient: client)
        } else {
            simulatedContinuity = nil
            simulatedComms = nil
            simulatedSlice3 = nil
        }

        return RemoteToolController(
            profile: extProfile,
            appProfile: appProfile,
            home: home,
            supervisor: sup,
            continuityClient: simulatedContinuity,
            commsClient: simulatedComms,
            slice3Client: simulatedSlice3,
            pollSnapshot: pollFn,
            resolveTailscaleAddress: tsFn,
            resolveLanAddress: lanFn,
            checkStandaloneInstalled: standaloneFn,
            mirrorFindsTools: (env["REMOTETOOL_FAKE_STATUS"] ?? "").isEmpty
        )
    }

    /// Hermetic in-process simulation for `pair`, `token --rotate`, and `install-claude-hook`
    /// when `REMOTETOOL_AGENT_COMMAND=""` in conformance tests.
    private static func simulatedCommandRunner(
        exe: URL,
        args: [String],
        profile: RemoteProfile,
        claudeSettingsURL: URL
    ) -> CommandResult {
        guard let verb = args.first else {
            return CommandResult(exitStatus: 0, output: "")
        }
        switch verb {
        case "pair":
            guard let code = args.last, PairCode.normalize(code) != nil else {
                return CommandResult(exitStatus: 2, output: "Code must be six digits")
            }
            let payload = #"{"code":"\#(code)","expires":"2099-01-01T00:00:00Z","attempts":0}"#
            try? FileLock.writeAtomically(Data(payload.utf8), to: profile.pairJSONURL, permissions: 0o600)
            return CommandResult(exitStatus: 0, output: "pairing open for 5m0s: the phone showing \(code) may now claim a token.")
        case "token":
            if args.contains("--rotate") {
                try? FileManager.default.removeItem(at: profile.pairedURL)
                try? FileLock.writeAtomically(Data(String(repeating: "a", count: 64).utf8), to: profile.tokenURL, permissions: 0o600)
                return CommandResult(exitStatus: 0, output: "rotated token")
            }
            return CommandResult(exitStatus: 0, output: String(repeating: "b", count: 64))
        case "install-claude-hook":
            let remove = args.contains("--remove")
            if remove {
                try? FileLock.writeAtomically(Data("{}".utf8), to: claudeSettingsURL, permissions: 0o600)
                return CommandResult(exitStatus: 0, output: "removed hook")
            } else {
                let cmd = profile.hookCommandLine()
                let obj: [String: Any] = [
                    "hooks": [
                        "PermissionRequest": [
                            [
                                "matcher": "",
                                "hooks": [
                                    [
                                        "type": "command",
                                        "command": cmd,
                                        "timeout": 150,
                                    ],
                                ],
                            ],
                        ],
                    ],
                ]
                if let data = try? JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys]) {
                    try? FileLock.writeAtomically(data, to: claudeSettingsURL, permissions: 0o600)
                }
                return CommandResult(exitStatus: 0, output: "added hook")
            }
        default:
            return CommandResult(exitStatus: 0, output: "")
        }
    }

    // MARK: - Lifecycle

    public func start(programPath: String = CommandLine.arguments.first ?? "") {
        if let lockURL = profile.liveLockURL {
            liveLock = try? LiveLock.hold(at: lockURL)
        }
        _ = try? RemoteChoiceFile.recordExtension(
            program: programPath,
            dataFolder: profile.settingsURL.deletingLastPathComponent().path,
            version: RemoteVersion.current,
            at: profile.choiceFileURL
        )
        let appSummary = RemoteSideSummary.inspect(appProfile)
        choiceDraft.copyFromStandalone = appSummary.hasDataToCopy || appSummary.hasMCPToken
        reconcileProcessAndPoll()
        reconcileClipboardWatcher()
        if supervisor.allowChildSpawn {
            macEventsSubscriber.start { [weak self] eventName, data in
                guard let self else { return }
                if eventName == "presenter" {
                    Task { @MainActor in
                        let overlay = self.presenterOverlay ?? PresenterOverlayWindow()
                        self.presenterOverlay = overlay
                        overlay.handleEventJSON(data)
                    }
                } else if eventName == "battery.low" {
                    if let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] {
                        let name = (obj["device_name"] as? String) ?? "Phone"
                        let pct = (obj["percent"] as? Int) ?? 0
                        self.notice = "\(name) battery low (\(pct)%)."
                    }
                } else if eventName == "notification.posted" {
                    guard self.settingsStore.load().phoneBanners,
                          let item = try? JSONDecoder().decode(PhoneNotificationItem.self, from: data),
                          !item.ongoing
                    else { return }
                    self.phoneBannerSink?(item)
                } else if eventName == "clipboard.image" {
                    if let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
                       let sha = obj["sha256"] as? String,
                       !sha.isEmpty
                    {
                        self.clipboardWatcher.suppressRemoteEcho(hash: sha)
                    }
                }
            }
        }
    }

    /// Posts a mirrored phone notification as a notice with a macOS banner;
    /// a click on the banner taps `phoneBanner_<n>` on the island panel, which
    /// opens it in the phone mirror. Call it on the extension's loop.
    public func postPhoneBanner(_ item: PhoneNotificationItem, app: App) throws {
        let banner = registerBanner(item)
        try app.showNotice(banner.title, detail: banner.detail, icon: "iphone", system: true, tap: banner.tap)
    }

    /// Remembers what a new banner opens and gives back what it shows: the
    /// app and title, the text, and the block its click taps. The newest
    /// `maxBannerTargets` are kept; an older banner's click says it is too old.
    public func registerBanner(_ item: PhoneNotificationItem) -> (title: String, detail: String?, tap: NoticeTap) {
        bannerCount += 1
        let token = String(bannerCount)
        bannerTargets[token] = item
        bannerOrder.append(token)
        while bannerOrder.count > Self.maxBannerTargets {
            bannerTargets.removeValue(forKey: bannerOrder.removeFirst())
        }
        let source = item.app.isEmpty ? item.package : item.app
        let title = item.title.isEmpty ? source : "\(source): \(item.title)"
        return (title, item.text.isEmpty ? nil : item.text,
                NoticeTap(panel: Self.islandPanelID, block: RemotePages.Block.phoneBannerPrefix + token))
    }

    /// The notification a banner opens, by the block its click tapped.
    public func bannerTarget(forBlock block: String) -> PhoneNotificationItem? {
        guard block.hasPrefix(RemotePages.Block.phoneBannerPrefix) else { return nil }
        return bannerTargets[String(block.dropFirst(RemotePages.Block.phoneBannerPrefix.count))]
    }

    /// Opens a phone notification in the mirror, starting it if need be: the
    /// notification itself when the phone can, its app otherwise.
    func openInMirror(_ item: PhoneNotificationItem) -> String {
        let comms = commsClient
        let key = item.key
        return mirror.openApp(package: item.package, appName: item.app,
                              pairedModel: lastSnapshot.phone?.device?.model) { display in
            if case .success = comms.openNotification(key: key, displayID: display) { return true }
            return false
        }.message
    }

    public func stop() {
        // A mirror window outliving the extension would be one nothing can close.
        mirror.stop()
        macEventsSubscriber.stop()
        Task { @MainActor [weak self] in
            self?.presenterOverlay?.hideImmediately()
        }
        clipboardWatcher.stop()
        supervisor.stopSupervisedProcess()
        liveLock?.release()
        liveLock = nil
    }

    public func currentRole() -> RemoteRole {
        let choice = RemoteChoiceFile.read(at: profile.choiceFileURL)
        let standaloneInstalled = checkStandaloneInstalled()
        return RemoteRole.resolve(
            for: .extension,
            choice: choice,
            appInstalled: standaloneInstalled,
            extensionInstalled: true
        )
    }

    /// Reconciles the supervised agent process against the current role and settings,
    /// and polls the latest `StatusSnapshot`.
    @discardableResult
    public func reconcileProcessAndPoll(
        forceTailnetProbe: Bool = true,
        now: Date = Date()
    ) -> RemotePages.State {
        let role = currentRole()
        let settings = settingsStore.load()
        if role.isActive {
            if settings.autoStartAgent {
                _ = supervisor.startSupervisedProcess(settings: settings)
            }
            if hasCustomPollSnapshot {
                lastSnapshot = pollSnapshot()
            } else {
                let probeDue = forceTailnetProbe
                    || !lastSnapshot.state.isHealthy
                    || lastTailnetProbeAt.map { now.timeIntervalSince($0) >= Self.tailnetProbeInterval } ?? true
                let snap = agentClient.snapshotSync(
                    checkTailnet: probeDue,
                    fallbackTailnet: lastSnapshot.tailnetReachable
                )
                if probeDue, snap.state.isHealthy {
                    lastTailnetProbeAt = now
                } else if !snap.state.isHealthy {
                    lastTailnetProbeAt = nil
                }
                lastSnapshot = snap
            }
        } else {
            supervisor.stopSupervisedProcess()
            lastSnapshot = StatusSnapshot(state: .down)
            lastTailnetProbeAt = nil
        }
        lastBackgroundPollAt = now
        if let qr = activeQR, now >= qr.expiresAt {
            activeQR = nil
        }
        return currentState()
    }

    /// Background timer tick: polls at full frequency while any UI panel is open,
    /// and backs off to every `idlePollInterval` (15 s) while closed.
    public func backgroundPollIfDue(anyPanelOpen: Bool, now: Date = Date()) -> RemotePages.State? {
        if !anyPanelOpen,
           let last = lastBackgroundPollAt,
           now.timeIntervalSince(last) < Self.idlePollInterval
        {
            return nil
        }
        return reconcileProcessAndPoll(forceTailnetProbe: anyPanelOpen, now: now)
    }

    public func currentState() -> RemotePages.State {
        let role = currentRole()
        let settings = settingsStore.load()
        return RemotePages.State(
            profile: profile,
            role: role,
            settings: settings,
            snapshot: lastSnapshot,
            tailscaleAddress: resolveTailscaleAddress(),
            lanAddress: resolveLanAddress(),
            isPairedOnDisk: settingsStore.isPairedOnDisk,
            notifyEnabled: settingsStore.notifyEnabledOnDisk,
            notifyKinds: settingsStore.notifyKindsOnDisk,
            hasNtfyToken: settingsStore.hasNtfyToken,
            hasPrometheusToken: settingsStore.hasPrometheusToken,
            permissionHookInstalled: supervisor.isPermissionHookInstalled(),
            section: section,
            activeQR: activeQR,
            pairCodeDraft: pairCodeDraft,
            confirmingUnpair: confirmingUnpair,
            confirmingUseExtension: confirmingUseExtension,
            choiceDraft: choiceDraft,
            appSummary: RemoteSideSummary.inspect(appProfile),
            extensionSummary: RemoteSideSummary.inspect(profile),
            standaloneAppBundleExists: checkStandaloneAppBundleExists(),
            notice: notice,
            offersSections: offersSections,
            offersMessages: offersMessages,
            offersComposer: offersComposer,
            phoneNotifications: phoneNotifications,
            smsThreads: smsThreads,
            selectedSmsThreadId: selectedSmsThreadId,
            smsMessages: smsMessages,
            contacts: contacts,
            contactQueryDraft: contactQueryDraft,
            smsRecipientDraft: smsRecipientDraft,
            smsBodyDraft: smsBodyDraft,
            smsConfirmingSend: smsConfirmingSend,
            smsAttachmentsByPartId: smsAttachmentsByPartId,
            smsAttachmentDraft: smsAttachmentDraft,
            phoneMedia: phoneMedia,
            phoneVolume: phoneVolume,
            macCommands: macCommands,
            phoneCommands: phoneCommands,
            phoneSafRoots: phoneSafRoots,
            selectedSafRootId: selectedSafRootId,
            currentSafPath: currentSafPath,
            phoneSafEntries: phoneSafEntries,
            confirmingSafDeletePath: confirmingSafDeletePath,
            kdePeers: kdePeers,
            batteryAlert: batteryAlert,
            batteryThresholdDraft: batteryThresholdDraft,
            appRules: appRules,
            rulePackageDraft: rulePackageDraft,
            ruleMirrorDraft: ruleMirrorDraft,
            rulePauseMediaDraft: rulePauseMediaDraft,
            ruleMuteMacDraft: ruleMuteMacDraft,
            mirroring: mirror.isRunning,
            shareUrlDraft: shareUrlDraft,
            phoneKeyboardDraft: phoneKeyboardDraft
        )
    }

    public func syncClosedIslandStatus(to app: App) {
        let mark = RemotePages.statusMark(for: currentState())
        guard mark != lastStatusSent else { return }
        if (try? app.status(mark.state, text: mark.text.isEmpty ? nil : .plain(mark.text), icon: mark.icon)) != nil {
            lastStatusSent = mark
        }
    }

    // MARK: - Panel Builders

    public func islandPage() -> UITree {
        let state = reconcileProcessAndPoll()
        if state.snapshot.phone?.connected == true,
           case .success(let items) = commsClient.fetchNotifications(refresh: false)
        {
            phoneNotifications = items
        }
        return RemotePages.islandPage(currentState())
    }

    public func smsPage() -> UITree {
        let state = reconcileProcessAndPoll()
        if state.snapshot.phone?.connected == true,
           case .success(let threads) = commsClient.fetchSmsThreads(limit: 30)
        {
            smsThreads = threads
            if let sel = selectedSmsThreadId {
                loadSmsMessagesAndAttachments(threadId: sel)
            }
        }
        return RemotePages.smsPage(currentState())
    }

    public func phoneFilesPage() -> UITree {
        let state = reconcileProcessAndPoll()
        if state.snapshot.phone?.connected == true {
            refreshPhoneFilesState()
        }
        return RemotePages.phoneFilesPage(currentState())
    }

    public func settingsPage() -> UITree {
        let state = reconcileProcessAndPoll()
        if state.snapshot.state.isHealthy {
            if case .success(let alert) = commsClient.fetchBatteryAlert() {
                batteryAlert = alert
                batteryThresholdDraft = "\(alert.thresholdPercent)"
            }
            if case .success(let rules) = commsClient.fetchRules() {
                appRules = rules
            }
            return RemotePages.settingsPage(currentState())
        }
        return RemotePages.settingsPage(state)
    }

    // MARK: - Event Handling

    public func handleIslandEvent(_ event: PanelEvent, app: App? = nil) -> PanelAnswer {
        handleEvent(event, in: Self.islandPanelID, app: app)
    }

    public func handleSmsEvent(_ event: PanelEvent, app: App? = nil) -> PanelAnswer {
        handleEvent(event, in: Self.smsPanelID, app: app)
    }

    public func handlePhoneFilesEvent(_ event: PanelEvent, app: App? = nil) -> PanelAnswer {
        handleEvent(event, in: Self.phoneFilesPanelID, app: app)
    }

    public func handleSettingsEvent(_ event: PanelEvent, app: App? = nil) -> PanelAnswer {
        handleEvent(event, in: Self.settingsPanelID, app: app)
    }

    private func handleEvent(_ event: PanelEvent, in panelID: String, app: App?) -> PanelAnswer {
        guard let block = event.block else { return .keep }
        // An app that draws sections has no tabs: a tap on one comes from a
        // page drawn before, and changes nothing.
        if offersSections, RemotePages.SettingsSection.allCases.contains(where: { $0.blockID == block }) {
            return .keep
        }
        notice = nil

        switch block {
        // --- Coexistence / Choice ---
        case RemotePages.Block.chooseExtension, RemotePages.Block.switchToExtension:
            let appSummary = RemoteSideSummary.inspect(appProfile)
            choiceDraft.copyFromStandalone = appSummary.hasDataToCopy || appSummary.hasMCPToken
            confirmingUseExtension = true
            if currentRole() == .quietChosen {
                performSwitchToExtension()
            }

        case RemotePages.Block.cancelChoiceStep:
            confirmingUseExtension = false

        case RemotePages.Block.copyFromStandalone:
            if let on = event.isOn {
                choiceDraft.copyFromStandalone = on
            }

        case RemotePages.Block.disableStandaloneAtLogin:
            if let on = event.isOn {
                choiceDraft.disableStandaloneAtLogin = on
            }

        case RemotePages.Block.trashStandaloneApp:
            if let on = event.isOn {
                choiceDraft.trashStandaloneApp = on
            }

        case RemotePages.Block.confirmUseExtension:
            performSwitchToExtension()

        case RemotePages.Block.chooseStandaloneApp, RemotePages.Block.switchToStandaloneApp:
            performSwitchToStandaloneApp()

        case RemotePages.Block.copyFromStandaloneNow:
            if let res = try? RemoteDataCopy.copy(from: appProfile, to: profile, home: home) {
                _ = supervisor.restartAgent(settings: res.copiedSettings)
                lastSnapshot = pollSnapshot()
                notice = "Copied settings and \(res.copiedFiles.count) credential file(s) from the standalone setup."
            } else {
                notice = "Could not copy from the standalone setup."
            }

        // --- Section Tabs ---
        case RemotePages.Block.tabGeneral:
            section = .general
        case RemotePages.Block.tabPairing:
            section = .pairing
        case RemotePages.Block.tabNotifications:
            section = .notifications
        case RemotePages.Block.tabIntegrations:
            section = .integrations

        // --- Agent & Network ---
        case RemotePages.Block.autoStartAgent:
            if let on = event.isOn {
                _ = try? settingsStore.update { $0.autoStartAgent = on }
                if on {
                    _ = supervisor.startSupervisedProcess(settings: settingsStore.load())
                    lastSnapshot = pollSnapshot()
                } else {
                    supervisor.stopSupervisedProcess()
                    lastSnapshot = StatusSnapshot(state: .down)
                }
                notice = on ? "The Mac helper will start automatically." : "Auto-start turned off."
            }

        case RemotePages.Block.tailscaleEnabled:
            if let on = event.isOn {
                let updated = (try? settingsStore.update { $0.tailscale = on }) ?? settingsStore.load()
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
                notice = on ? "Tailscale listener enabled." : "Tailscale listener disabled (loopback only)."
            }

        case RemotePages.Block.allowLan:
            if let on = event.isOn {
                let updated = (try? settingsStore.update { $0.allowLan = on }) ?? settingsStore.load()
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
                notice = on
                    ? "LAN mode enabled (paired bearer token required on LAN)."
                    : "LAN mode disabled."
            }

        case RemotePages.Block.intervalSeconds:
            if let raw = event.text {
                let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
                if let val = Int(trimmed), (RemoteSettings.minIntervalSeconds...RemoteSettings.maxIntervalSeconds).contains(val) {
                    let updated = (try? settingsStore.update { $0.intervalSeconds = val }) ?? settingsStore.load()
                    _ = supervisor.restartAgent(settings: updated)
                    lastSnapshot = pollSnapshot()
                    notice = "Metrics refresh interval set to \(val)s."
                } else {
                    notice = "Refresh interval must be a whole number between 1 and 60 seconds."
                }
            }

        case RemotePages.Block.islandRestartAgent, RemotePages.Block.restartAgent:
            let res = supervisor.restartAgent(settings: settingsStore.load())
            lastSnapshot = pollSnapshot()
            notice = res.succeeded ? "Mac helper restarted." : (res.output.isEmpty ? "Could not restart the Mac helper." : res.output)

        case RemotePages.Block.openLog:
            openAgentLog(app: app)

        // --- Pairing ---
        case RemotePages.Block.islandPairWithQR, RemotePages.Block.settingsPairWithQR:
            startQRPairing()

        case RemotePages.Block.islandDismissQR, RemotePages.Block.settingsDismissQR:
            activeQR = nil

        case RemotePages.Block.islandPairCodeField, RemotePages.Block.settingsPairCodeField:
            if let text = event.text {
                pairCodeDraft = text
                if event.kind == .submit {
                    submitPairCode(text)
                }
            }

        case RemotePages.Block.islandPairWithCode, RemotePages.Block.settingsPairWithCode:
            submitPairCode(pairCodeDraft)

        case RemotePages.Block.islandAskUnpair, RemotePages.Block.settingsAskUnpair:
            confirmingUnpair = true

        case RemotePages.Block.islandCancelUnpair, RemotePages.Block.settingsCancelUnpair:
            confirmingUnpair = false

        case RemotePages.Block.islandConfirmUnpair, RemotePages.Block.settingsConfirmUnpair:
            confirmingUnpair = false
            let res = supervisor.rotateToken()
            lastSnapshot = pollSnapshot()
            notice = res.succeeded
                ? "Rotated bearer token — all previously paired phones are now unpaired."
                : (res.output.isEmpty ? "Could not rotate token." : res.output)

        // --- Claude Permission Hook & MCP Bridge ---
        case RemotePages.Block.islandTogglePermissionHook, RemotePages.Block.permissionHookToggle:
            if let on = event.isOn {
                let res = supervisor.setPermissionHookEnabled(on)
                notice = res.succeeded
                    ? (on ? "Claude Code permission hook enabled." : "Claude Code permission hook removed.")
                    : (res.output.isEmpty ? "Could not update ~/.claude/settings.json." : res.output)
            }

        case RemotePages.Block.permissionWaitSeconds:
            if let raw = event.text {
                let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
                if let val = Int(trimmed),
                   (RemoteSettings.minPermissionWaitSeconds...RemoteSettings.maxPermissionWaitSeconds).contains(val)
                {
                    let updated = (try? settingsStore.update { $0.permissionWaitSeconds = val }) ?? settingsStore.load()
                    _ = supervisor.restartAgent(settings: updated)
                    lastSnapshot = pollSnapshot()
                    notice = "Permission prompt wait set to \(val)s."
                } else {
                    notice = "Wait timeout must be a whole number between 5 and 140 seconds."
                }
            }

        case RemotePages.Block.formWaitSeconds:
            if let raw = event.text {
                let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
                if let val = Int(trimmed),
                   (RemoteSettings.minFormWaitSeconds...RemoteSettings.maxFormWaitSeconds).contains(val)
                {
                    let updated = (try? settingsStore.update { $0.formWaitSeconds = val }) ?? settingsStore.load()
                    _ = supervisor.restartAgent(settings: updated)
                    lastSnapshot = pollSnapshot()
                    notice = "MCP forms and links now wait \(val)s for a screen."
                } else {
                    notice = "Form wait must be a whole number between 10 and 140 seconds."
                }
            }

        case RemotePages.Block.copyMCPCommand:
            copyMCPSetupCommand(app: app)

        // --- Notifications ---
        case RemotePages.Block.islandToggleNotifications, RemotePages.Block.notifyEnabledToggle:
            if let on = event.isOn {
                try? settingsStore.setNotifyEnabledOnDisk(on)
                _ = supervisor.restartAgent(settings: settingsStore.load())
                lastSnapshot = pollSnapshot()
                notice = on ? "Push notifications enabled." : "Push notifications muted."
            }

        case let b where b.hasPrefix(RemotePages.Block.notifyKindTogglePrefix):
            let kind = String(b.dropFirst(RemotePages.Block.notifyKindTogglePrefix.count))
            if let on = event.isOn, let title = NotifyKind.all.first(where: { $0.id == kind })?.title {
                do {
                    try settingsStore.setNotifyKindOnDisk(kind, on)
                    _ = supervisor.restartAgent(settings: settingsStore.load())
                    lastSnapshot = pollSnapshot()
                    notice = "\(title): push \(on ? "on" : "off")."
                } catch {
                    notice = "Could not save that push setting: \(error.localizedDescription)"
                }
            }

        case RemotePages.Block.ntfyURL:
            if let text = event.text {
                let updated = (try? settingsStore.update { $0.ntfyURL = text }) ?? settingsStore.load()
                if updated.notificationsConfigured || updated.ntfyURL.isEmpty {
                    _ = supervisor.restartAgent(settings: updated)
                    lastSnapshot = pollSnapshot()
                }
                notice = updated.ntfyURL.isEmpty ? "Cleared ntfy URL." : "Saved ntfy URL."
            }

        case RemotePages.Block.ntfyTopic:
            if let text = event.text {
                let updated = (try? settingsStore.update { $0.ntfyTopic = text }) ?? settingsStore.load()
                if updated.notificationsConfigured || updated.ntfyTopic.isEmpty {
                    _ = supervisor.restartAgent(settings: updated)
                    lastSnapshot = pollSnapshot()
                }
                notice = updated.ntfyTopic.isEmpty ? "Cleared ntfy topic." : "Saved ntfy topic."
            }

        case RemotePages.Block.ntfyTokenField:
            if let text = event.text {
                try? settingsStore.saveNtfyToken(text)
                let updated = settingsStore.load()
                if updated.notificationsConfigured {
                    _ = supervisor.restartAgent(settings: updated)
                    lastSnapshot = pollSnapshot()
                }
                notice = settingsStore.hasNtfyToken ? "Saved ntfy bearer token (0600)." : "Cleared ntfy bearer token."
            }

        case RemotePages.Block.clearNtfyToken:
            try? settingsStore.clearNtfyToken()
            let updated = settingsStore.load()
            if updated.notificationsConfigured {
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
            }
            notice = "Cleared ntfy bearer token."

        // --- Integrations ---
        case RemotePages.Block.execDir:
            if let text = event.text {
                let updated = (try? settingsStore.update { $0.execDir = text }) ?? settingsStore.load()
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
                notice = updated.execDir.isEmpty ? "Cleared working directory." : "Saved working directory."
            }

        case RemotePages.Block.ghExtraRepos:
            if let text = event.text {
                let updated = (try? settingsStore.update { $0.ghExtraRepos = text }) ?? settingsStore.load()
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
                notice = updated.ghExtraRepos.isEmpty ? "Cleared extra GitHub repositories." : "Saved extra GitHub repositories."
            }

        case RemotePages.Block.kubeconfig:
            if let text = event.text {
                let updated = (try? settingsStore.update { $0.kubeconfig = text }) ?? settingsStore.load()
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
                notice = updated.kubeconfig.isEmpty ? "Cleared kubeconfig path." : "Saved kubeconfig path."
            }

        case RemotePages.Block.kubeContext:
            if let text = event.text {
                let updated = (try? settingsStore.update { $0.kubeContext = text }) ?? settingsStore.load()
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
                notice = updated.kubeContext.isEmpty ? "Cleared kubeconfig context." : "Saved kubeconfig context."
            }

        case RemotePages.Block.prometheusURL:
            if let text = event.text {
                let updated = (try? settingsStore.update { $0.prometheusURL = text }) ?? settingsStore.load()
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
                notice = updated.prometheusURL.isEmpty ? "Cleared Prometheus URL." : "Saved Prometheus URL."
            }

        case RemotePages.Block.prometheusTokenField:
            if let text = event.text {
                try? settingsStore.savePrometheusToken(text)
                let updated = settingsStore.load()
                if !updated.prometheusURL.isEmpty {
                    _ = supervisor.restartAgent(settings: updated)
                    lastSnapshot = pollSnapshot()
                }
                notice = settingsStore.hasPrometheusToken ? "Saved Prometheus bearer token (0600)." : "Cleared Prometheus bearer token."
            }

        case RemotePages.Block.clearPrometheusToken:
            try? settingsStore.clearPrometheusToken()
            let updated = settingsStore.load()
            if !updated.prometheusURL.isEmpty {
                _ = supervisor.restartAgent(settings: updated)
                lastSnapshot = pollSnapshot()
            }
            notice = "Cleared Prometheus bearer token."

        // --- Continuity (Slice 1) ---
        case RemotePages.Block.islandDismissFindMac:
            switch continuityClient.dismissFindMac() {
            case .success:
                lastSnapshot = pollSnapshot()
                notice = "Dismissed Find This Mac alert."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandPingPhone:
            switch continuityClient.pingPhone() {
            case .success:
                notice = "Sent ping to paired phone."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandMirrorPhone:
            notice = mirror.start(pairedModel: lastSnapshot.phone?.device?.model).message

        case RemotePages.Block.islandShowPhoneApps:
            notice = mirror.showApps().message

        case RemotePages.Block.islandStopMirroring:
            mirror.stop()
            notice = "Stopped mirroring."

        case RemotePages.Block.islandMirrorPairField:
            if event.kind == .submit, let text = event.text {
                if let pairing = PhoneMirrorPlan.parsePairing(text) {
                    notice = mirror.pair(hostPort: pairing.hostPort, code: pairing.code).message
                } else {
                    notice = "Type the address with its port and the six-digit code, like 192.168.1.20:37123 123456."
                }
            }

        case RemotePages.Block.islandRingPhone:
            switch continuityClient.ringPhone(action: "start") {
            case .success:
                notice = "Ringing paired phone."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandSelectPhonePrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandSelectPhonePrefix.count))
            switch continuityClient.setPrimaryPhone(deviceId: deviceId) {
            case .success(let updated):
                lastSnapshot = StatusSnapshot(
                    state: lastSnapshot.state,
                    health: lastSnapshot.health,
                    phone: updated,
                    tailnetReachable: lastSnapshot.tailnetReachable,
                    latestPhoneApp: lastSnapshot.latestPhoneApp,
                    findMac: lastSnapshot.findMac,
                    pauseMusic: lastSnapshot.pauseMusic,
                    inhibit: lastSnapshot.inhibit
                )
                let name = updated.device?.name ?? updated.device?.model ?? deviceId
                notice = "Switched active phone to \(name)."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandShareFile:
            if let fileURL = pickShareFile() {
                switch continuityClient.shareFileToPhone(path: fileURL.path) {
                case .success(let name):
                    notice = "Sent \(name) to paired phone."
                case .failure(let err):
                    notice = err.userMessage
                }
            } else {
                return .keep
            }

        case RemotePages.Block.islandShareFinderOrClipboard:
            switch shareFinderOrClipboardToPhone() {
            case .success(let msg):
                notice = msg
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandShareUrlField:
            if let text = event.text {
                shareUrlDraft = text
            }
            if event.kind == .submit {
                submitShareURLToPhone()
            }

        case RemotePages.Block.islandShareUrlSubmit:
            submitShareURLToPhone()

        case RemotePages.Block.islandShareText:
            let copied = readClipboardString() ?? ""
            switch continuityClient.shareTextToPhone(text: copied) {
            case .success:
                notice = "Sent copied text to paired phone."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandPhoneKeyboardField:
            if let text = event.text {
                phoneKeyboardDraft = text
            }
            if event.kind == .submit {
                guard !phoneKeyboardDraft.isEmpty else {
                    notice = "Type text to send to your phone first."
                    break
                }
                sendPhoneKeyboardInput(
                    text: phoneKeyboardDraft,
                    clearDraftOnSuccess: true,
                    successNotice: "Sent text to phone."
                )
            }

        case RemotePages.Block.islandPhoneKeyboardSend:
            guard !phoneKeyboardDraft.isEmpty else {
                notice = "Type text to send to your phone first."
                break
            }
            sendPhoneKeyboardInput(
                text: phoneKeyboardDraft,
                clearDraftOnSuccess: true,
                successNotice: "Sent text to phone."
            )

        case RemotePages.Block.islandPhoneKeyboardSendEnter:
            let draft = phoneKeyboardDraft.isEmpty ? nil : phoneKeyboardDraft
            sendPhoneKeyboardInput(
                text: draft,
                key: "enter",
                clearDraftOnSuccess: true,
                successNotice: draft == nil ? "Sent Enter key to phone." : "Sent text + Enter to phone."
            )

        case RemotePages.Block.islandPhoneKeyboardEnter:
            sendPhoneKeyboardInput(key: "enter", successNotice: "Sent Enter key to phone.")

        case RemotePages.Block.islandPhoneKeyboardBackspace:
            sendPhoneKeyboardInput(key: "backspace", successNotice: "Sent Backspace key to phone.")

        case RemotePages.Block.islandPhoneKeyboardClear:
            sendPhoneKeyboardInput(clear: true, clearDraftOnSuccess: true, successNotice: "Cleared phone field.")

        case let b where Self.phoneNavButtonMap[b] != nil:
            if let nav = Self.phoneNavButtonMap[b] {
                switch continuityClient.sendPhonePointerKey(nav.key) {
                case .success:
                    notice = "Sent \(nav.label) to phone."
                case .failure(let err):
                    notice = err.userMessage
                }
            }

        case RemotePages.Block.islandToggleClipboardSync, RemotePages.Block.clipboardSyncToggle:
            if let on = event.isOn {
                setClipboardSyncEnabled(on)
            }

        case RemotePages.Block.phoneBannersToggle:
            if let on = event.isOn {
                _ = try? settingsStore.update { $0.phoneBanners = on }
                notice = on ? "Phone notifications will show on this Mac." : "Phone notifications won't show on this Mac."
            }

        case RemotePages.Block.pauseOnCallToggle:
            if let on = event.isOn {
                setPauseOnCallEnabled(on)
            }

        case RemotePages.Block.batteryAlertToggle:
            if let on = event.isOn {
                switch commsClient.setBatteryAlert(enabled: on) {
                case .success(let updated):
                    batteryAlert = updated
                    batteryThresholdDraft = "\(updated.thresholdPercent)"
                    notice = updated.enabled
                        ? "Low phone battery Mac alerts enabled (<= \(updated.thresholdPercent)%)."
                        : "Low phone battery Mac alerts disabled."
                case .failure(let err):
                    notice = err.userMessage
                }
            }

        case RemotePages.Block.batteryAlertThresholdField:
            if let text = event.text {
                batteryThresholdDraft = text
                if event.kind == .submit {
                    saveBatteryAlertThreshold()
                }
            }

        case RemotePages.Block.saveBatteryAlertThreshold:
            saveBatteryAlertThreshold()

        case RemotePages.Block.callMuteMacToggle:
            if let on = event.isOn {
                switch commsClient.setCallMuteMac(enabled: on) {
                case .success(let updated):
                    appRules = updated
                    notice = updated.callMuteMac
                        ? "Will mute Mac audio on incoming phone calls."
                        : "Auto-mute Mac audio on phone calls turned off."
                case .failure(let err):
                    notice = err.userMessage
                }
            }

        case RemotePages.Block.rulePackageField:
            if let text = event.text {
                rulePackageDraft = text
                if event.kind == .submit {
                    saveAppRuleDraft()
                }
            }

        case RemotePages.Block.ruleMirrorToggle:
            if let on = event.isOn {
                ruleMirrorDraft = on
            }

        case RemotePages.Block.rulePauseMediaToggle:
            if let on = event.isOn {
                rulePauseMediaDraft = on
            }

        case RemotePages.Block.ruleMuteMacToggle:
            if let on = event.isOn {
                ruleMuteMacDraft = on
            }

        case RemotePages.Block.saveAppRule:
            saveAppRuleDraft()

        case let b where b.hasPrefix(RemotePages.Block.deleteRulePrefix):
            let pkg = String(b.dropFirst(RemotePages.Block.deleteRulePrefix.count))
            switch commsClient.deleteRule(package: pkg) {
            case .success(let updated):
                appRules = updated
                notice = "Removed auto-rule for \(pkg)."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.kdeconnectLanToggle:
            if let on = event.isOn {
                setKdeconnectLanEnabled(on)
            }

        case RemotePages.Block.islandToggleKeepAwake:
            let wantOn = event.isOn ?? !(lastSnapshot.inhibit?.active ?? false)
            switch slice3Client.setInhibit(enabled: wantOn, reason: "Vitruvian Atrium") {
            case .success(let st):
                lastSnapshot.inhibit = st
                notice = st.active ? "Mac will stay awake." : "Keep Mac Awake turned off."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandLockPhone:
            switch slice3Client.lockPhone() {
            case .success:
                notice = "Locked paired phone."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandRefreshPhoneMedia:
            switch slice3Client.fetchPhoneMedia() {
            case .success(let media):
                phoneMedia = media
                notice = media.primarySession != nil ? "Refreshed phone media." : "No active phone media."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandPhoneMediaPrev:
            switch slice3Client.controlPhoneMedia(action: "prev", sessionId: phoneMedia.primarySession?.sessionId) {
            case .success(let media):
                phoneMedia = media
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandPhoneMediaPlayPause:
            switch slice3Client.controlPhoneMedia(action: "play_pause", sessionId: phoneMedia.primarySession?.sessionId) {
            case .success(let media):
                phoneMedia = media
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandPhoneMediaNext:
            switch slice3Client.controlPhoneMedia(action: "next", sessionId: phoneMedia.primarySession?.sessionId) {
            case .success(let media):
                phoneMedia = media
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandRefreshPhoneVolume:
            switch slice3Client.fetchPhoneVolume() {
            case .success(let vol):
                phoneVolume = vol
                notice = "Refreshed phone volume."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandPhoneVolDownPrefix):
            let streamName = String(b.dropFirst(RemotePages.Block.islandPhoneVolDownPrefix.count))
            let cur = phoneVolume.streams.first(where: { $0.stream == streamName })?.percent ?? 50
            switch slice3Client.setPhoneVolume(stream: streamName, percent: max(0, cur - 10)) {
            case .success(let vol):
                phoneVolume = vol
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandPhoneVolUpPrefix):
            let streamName = String(b.dropFirst(RemotePages.Block.islandPhoneVolUpPrefix.count))
            let cur = phoneVolume.streams.first(where: { $0.stream == streamName })?.percent ?? 50
            switch slice3Client.setPhoneVolume(stream: streamName, percent: min(100, cur + 10)) {
            case .success(let vol):
                phoneVolume = vol
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandPhoneVolMutePrefix):
            let streamName = String(b.dropFirst(RemotePages.Block.islandPhoneVolMutePrefix.count))
            let curMuted = phoneVolume.streams.first(where: { $0.stream == streamName })?.muted ?? false
            switch slice3Client.setPhoneVolume(stream: streamName, muted: !curMuted) {
            case .success(let vol):
                phoneVolume = vol
            case .failure(let err):
                notice = err.userMessage
            }

        // --- Slice 2 Comms (Island) ---
        case RemotePages.Block.islandOpenSMS:
            return .open(Self.smsPanelID)

        case RemotePages.Block.islandOpenPhoneFiles:
            return .open(Self.phoneFilesPanelID)

        // --- Slice 4 Commands & KDE Connect LAN (Island) ---
        case RemotePages.Block.islandRefreshCommands:
            if case .success(let cmds) = slice4Client.fetchCommands() {
                macCommands = cmds
            }
            if case .success(let pcmds) = slice4Client.fetchPhoneCommands() {
                phoneCommands = pcmds
            }
            notice = "Loaded \(macCommands.commands.count) Mac and \(phoneCommands.commands.count) phone command(s)."

        case let b where b.hasPrefix(RemotePages.Block.islandRunMacCommandPrefix):
            let id = String(b.dropFirst(RemotePages.Block.islandRunMacCommandPrefix.count))
            switch slice4Client.runCommand(id: id) {
            case .success(let res):
                notice = "Mac command \(res.name.isEmpty ? res.id : res.name) exited \(res.exitCode)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandRunPhoneCommandPrefix):
            let id = String(b.dropFirst(RemotePages.Block.islandRunPhoneCommandPrefix.count))
            switch slice4Client.runPhoneCommand(id: id) {
            case .success:
                notice = "Ran phone command \(id)."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandRefreshKdePeers:
            switch slice4Client.fetchKdePeers() {
            case .success(let st):
                kdePeers = st
                notice = st.enabled ? "Found \(st.peers.count) KDE Connect peer(s)." : st.reason
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandKdePairRequestPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdePairRequestPrefix.count))
            performKdePairAction(deviceId: deviceId, action: "request")

        case let b where b.hasPrefix(RemotePages.Block.islandKdePairAcceptPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdePairAcceptPrefix.count))
            performKdePairAction(deviceId: deviceId, action: "accept")

        case let b where b.hasPrefix(RemotePages.Block.islandKdePairRejectPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdePairRejectPrefix.count))
            performKdePairAction(deviceId: deviceId, action: "reject")

        case let b where b.hasPrefix(RemotePages.Block.islandKdeUnpairPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdeUnpairPrefix.count))
            performKdePairAction(deviceId: deviceId, action: "unpair")

        case let b where b.hasPrefix(RemotePages.Block.islandKdePingPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdePingPrefix.count))
            switch slice4Client.sendKdeAction(deviceId: deviceId, action: "ping") {
            case .success:
                notice = "Pinged KDE Connect peer \(deviceId)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandKdeRingPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdeRingPrefix.count))
            switch slice4Client.sendKdeAction(deviceId: deviceId, action: "ring") {
            case .success:
                notice = "Ringing KDE Connect peer \(deviceId)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandKdeShareFilePrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdeShareFilePrefix.count))
            guard let fileURL = pickShareFile() else { return .keep }
            guard let data = try? Data(contentsOf: fileURL) else {
                notice = "Could not read \(fileURL.lastPathComponent)."
                break
            }
            if data.count > 256 * 1024 * 1024 {
                notice = "\(fileURL.lastPathComponent) exceeds the 256 MiB transfer limit."
                break
            }
            switch slice4Client.shareFileToKdePeer(
                deviceId: deviceId,
                filename: fileURL.lastPathComponent,
                data: data
            ) {
            case .success:
                notice = "Sent \(fileURL.lastPathComponent) to \(deviceId)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandKdeShareUrlPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdeShareUrlPrefix.count))
            let rawClip = readClipboardString() ?? ""
            guard let validURL = ContinuityClient.extractHTTPURL(from: rawClip) else {
                notice = "Copy an http:// or https:// URL to your clipboard first."
                break
            }
            switch slice4Client.shareUrlToKdePeer(deviceId: deviceId, url: validURL) {
            case .success:
                notice = "Sent \(validURL) to \(deviceId)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandKdePushClipboardPrefix):
            let deviceId = String(b.dropFirst(RemotePages.Block.islandKdePushClipboardPrefix.count))
            let clipText = readClipboardString() ?? ""
            let params: [String: Any] = clipText.isEmpty ? [:] : ["content": clipText]
            switch slice4Client.sendKdeAction(deviceId: deviceId, action: "clipboard", params: params) {
            case .success:
                notice = "Pushed Mac clipboard to \(deviceId)."
            case .failure(let err):
                notice = err.userMessage
            }

        // --- Slice 4 Phone Files (SAF) Window Panel ---
        case RemotePages.Block.filesRefreshRoots:
            refreshPhoneFilesState()
            notice = phoneSafRoots.isEmpty ? "No SAF folders shared yet." : "Loaded \(phoneSafRoots.count) shared folder(s)."

        case let b where b.hasPrefix(RemotePages.Block.filesSelectRootPrefix):
            let rootId = String(b.dropFirst(RemotePages.Block.filesSelectRootPrefix.count))
            selectedSafRootId = rootId
            currentSafPath = ""
            confirmingSafDeletePath = nil
            loadSafDirectory(rootId: rootId, path: "")

        case RemotePages.Block.filesGoUp:
            guard let rootId = selectedSafRootId else { return .keep }
            let parts = currentSafPath.split(separator: "/").dropLast()
            let nextPath = parts.joined(separator: "/")
            currentSafPath = nextPath
            confirmingSafDeletePath = nil
            loadSafDirectory(rootId: rootId, path: nextPath)

        case let b where b.hasPrefix(RemotePages.Block.filesOpenDirPrefix):
            guard let rootId = selectedSafRootId else { return .keep }
            let name = String(b.dropFirst(RemotePages.Block.filesOpenDirPrefix.count))
            let nextPath = currentSafPath.isEmpty ? name : "\(currentSafPath)/\(name)"
            currentSafPath = nextPath
            confirmingSafDeletePath = nil
            loadSafDirectory(rootId: rootId, path: nextPath)

        case let b where b.hasPrefix(RemotePages.Block.filesDownloadPrefix):
            guard let rootId = selectedSafRootId else { return .keep }
            let name = String(b.dropFirst(RemotePages.Block.filesDownloadPrefix.count))
            let relPath = currentSafPath.isEmpty ? name : "\(currentSafPath)/\(name)"
            switch slice4Client.downloadPhoneFile(rootId: rootId, path: relPath) {
            case .success(let data):
                if let savedURL = saveDownloadedFile(name, data) {
                    notice = "Saved \(name) (\(data.count) bytes) to \(savedURL.path)."
                } else {
                    notice = "Downloaded \(name) (\(data.count) bytes), but could not save to Downloads."
                }
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.filesUploadFile:
            guard let rootId = selectedSafRootId, let fileURL = pickShareFile() else { return .keep }
            guard let data = try? Data(contentsOf: fileURL) else {
                notice = "Could not read \(fileURL.lastPathComponent)."
                break
            }
            switch slice4Client.uploadPhoneFile(
                rootId: rootId,
                dirPath: currentSafPath,
                filename: fileURL.lastPathComponent,
                data: data
            ) {
            case .success:
                notice = "Uploaded \(fileURL.lastPathComponent) to phone."
                loadSafDirectory(rootId: rootId, path: currentSafPath)
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.filesAskDeletePrefix):
            let name = String(b.dropFirst(RemotePages.Block.filesAskDeletePrefix.count))
            confirmingSafDeletePath = currentSafPath.isEmpty ? name : "\(currentSafPath)/\(name)"

        case RemotePages.Block.filesCancelDelete:
            confirmingSafDeletePath = nil

        case let b where b.hasPrefix(RemotePages.Block.filesConfirmDeletePrefix):
            guard let rootId = selectedSafRootId else { return .keep }
            let name = String(b.dropFirst(RemotePages.Block.filesConfirmDeletePrefix.count))
            let relPath = currentSafPath.isEmpty ? name : "\(currentSafPath)/\(name)"
            confirmingSafDeletePath = nil
            switch slice4Client.deletePhoneFile(rootId: rootId, path: relPath) {
            case .success:
                notice = "Deleted \(name) on phone."
                loadSafDirectory(rootId: rootId, path: currentSafPath)
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandCallMute:
            switch commsClient.callAction(action: "mute_ringer") {
            case .success:
                notice = "Silenced incoming call ringer."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandCallDecline:
            switch commsClient.callAction(action: "decline") {
            case .success:
                lastSnapshot = pollSnapshot()
                notice = "Declined call on paired phone."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandCallDismiss:
            switch commsClient.callAction(action: "dismiss") {
            case .success:
                lastSnapshot = pollSnapshot()
                notice = "Dismissed call banner."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.islandCallReplyField:
            if let text = event.text {
                let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !trimmed.isEmpty else { return .keep }
                let num = lastSnapshot.phone?.callState?.number
                switch commsClient.callAction(action: "reply_sms", number: num, text: trimmed) {
                case .success:
                    notice = "Sent quick SMS reply."
                case .failure(let err):
                    notice = err.userMessage
                }
            }

        case RemotePages.Block.islandRefreshNotifications:
            switch commsClient.fetchNotifications(refresh: true) {
            case .success(let items):
                phoneNotifications = items
                notice = "Refreshed \(items.count) phone notification(s)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.phoneBannerPrefix):
            if let item = bannerTarget(forBlock: b) {
                notice = openInMirror(item)
            } else {
                notice = "That notification is too old to open; open the app from Show Phone Apps."
            }

        case let b where b.hasPrefix(RemotePages.Block.islandNotifOpenPrefix):
            let idxStr = String(b.dropFirst(RemotePages.Block.islandNotifOpenPrefix.count))
            guard let idx = Int(idxStr), phoneNotifications.indices.contains(idx) else { return .keep }
            notice = openInMirror(phoneNotifications[idx])

        case let b where b.hasPrefix(RemotePages.Block.islandNotifDismissPrefix):
            let idxStr = String(b.dropFirst(RemotePages.Block.islandNotifDismissPrefix.count))
            guard let idx = Int(idxStr), phoneNotifications.indices.contains(idx) else { return .keep }
            let item = phoneNotifications[idx]
            switch commsClient.dismissNotification(key: item.key) {
            case .success:
                phoneNotifications.remove(at: idx)
                notice = "Dismissed notification."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.islandNotifReplyPrefix):
            let idxStr = String(b.dropFirst(RemotePages.Block.islandNotifReplyPrefix.count))
            guard let idx = Int(idxStr),
                  phoneNotifications.indices.contains(idx),
                  let text = event.text
            else { return .keep }
            let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { return .keep }
            let item = phoneNotifications[idx]
            switch commsClient.replyNotification(key: item.key, text: trimmed) {
            case .success:
                notice = "Replied to \(item.app.isEmpty ? "notification" : item.app)."
            case .failure(let err):
                notice = err.userMessage
            }

        // --- Slice 2 SMS Window Panel ---
        case RemotePages.Block.smsContactQuery:
            if let q = event.text {
                contactQueryDraft = q
                if event.kind == .submit {
                    switch commsClient.searchContacts(query: q) {
                    case .success(let found):
                        contacts = found
                        notice = found.isEmpty ? "No matching contacts." : "Found \(found.count) contact(s)."
                    case .failure(let err):
                        notice = err.userMessage
                    }
                }
            }

        case RemotePages.Block.smsExportContactsVCard:
            switch exportPhoneContactsToDownloads() {
            case .success(let savedURL):
                notice = "Saved phone contacts to \(savedURL.path)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.smsPickContactPrefix):
            let idxStr = String(b.dropFirst(RemotePages.Block.smsPickContactPrefix.count))
            guard let idx = Int(idxStr), contacts.indices.contains(idx) else { return .keep }
            let contact = contacts[idx]
            if let num = contact.numbers.first, !num.isEmpty {
                smsRecipientDraft = num
                smsConfirmingSend = false
                if let match = smsThreads.first(where: { $0.address.contains(num) || num.contains($0.address) }) {
                    selectedSmsThreadId = match.threadId
                    loadSmsMessagesAndAttachments(threadId: match.threadId)
                }
                notice = "Selected \(contact.name) (\(num))."
            } else {
                notice = "\(contact.name) has no phone number."
            }

        case RemotePages.Block.smsRecipientField:
            if let text = event.text {
                smsRecipientDraft = text
                smsConfirmingSend = false
            }

        case RemotePages.Block.smsRefreshThreads:
            switch commsClient.fetchSmsThreads(limit: 30) {
            case .success(let threads):
                smsThreads = threads
                if let sel = selectedSmsThreadId {
                    loadSmsMessagesAndAttachments(threadId: sel)
                }
                notice = "Loaded \(threads.count) SMS thread(s)."
            case .failure(let err):
                notice = err.userMessage
            }

        case let b where b.hasPrefix(RemotePages.Block.smsSelectThreadPrefix):
            let idxStr = String(b.dropFirst(RemotePages.Block.smsSelectThreadPrefix.count))
            guard let idx = Int(idxStr), smsThreads.indices.contains(idx) else { return .keep }
            let thread = smsThreads[idx]
            selectedSmsThreadId = thread.threadId
            let addrs = thread.resolvedAddresses
            smsRecipientDraft = addrs.count > 1 ? addrs.joined(separator: ", ") : thread.address
            smsConfirmingSend = false
            loadSmsMessagesAndAttachments(threadId: thread.threadId, reportErrors: true)

        case RemotePages.Block.smsComposerBody:
            if let text = event.text {
                smsBodyDraft = text
                if event.kind == .submit {
                    beginSmsSendReview()
                }
            }

        case RemotePages.Block.smsAttachImage:
            guard let fileURL = pickShareFile() else { return .keep }
            switch Self.prepareSmsImageAttachment(url: fileURL) {
            case .success(let att):
                smsAttachmentDraft = att
                smsConfirmingSend = false
                notice = "Attached \(att.filename) (\(att.bytes) bytes)."
            case .failure(let err):
                notice = err.userMessage
            }

        case RemotePages.Block.smsClearAttachment:
            smsAttachmentDraft = nil
            smsConfirmingSend = false
            notice = "Removed attached image."

        case RemotePages.Block.smsReviewSend:
            beginSmsSendReview()

        case RemotePages.Block.smsCancelSend:
            smsConfirmingSend = false
            notice = "Cancelled SMS send."

        case RemotePages.Block.smsConfirmSend:
            let recipients = RemotePages.parseSmsRecipients(smsRecipientDraft)
            let body = smsBodyDraft.trimmingCharacters(in: .whitespacesAndNewlines)
            let attachment = smsAttachmentDraft
            smsConfirmingSend = false
            guard let primaryTo = recipients.first, (!body.isEmpty || attachment != nil) else {
                notice = "Recipient number and message text or image attachment are required."
                break
            }
            switch commsClient.sendSms(
                to: primaryTo,
                addresses: recipients.count > 1 ? recipients : [],
                text: body,
                mediaBase64: attachment?.base64,
                mediaMime: attachment?.mime
            ) {
            case .success:
                smsBodyDraft = ""
                smsAttachmentDraft = nil
                let targetLabel = recipients.count > 1 ? "\(recipients.count) recipients" : primaryTo
                notice = attachment != nil || recipients.count > 1
                    ? "MMS sent to \(targetLabel)."
                    : "SMS sent to \(targetLabel)."
                if let sel = selectedSmsThreadId {
                    loadSmsMessagesAndAttachments(threadId: sel)
                }
            case .failure(let err):
                notice = err.userMessage
            }

        default:
            return .keep
        }

        if let app {
            syncClosedIslandStatus(to: app)
        }
        let state = currentState()
        let tree: UITree
        switch panelID {
        case Self.islandPanelID:
            tree = RemotePages.islandPage(state)
        case Self.smsPanelID:
            tree = RemotePages.smsPage(state)
        case Self.phoneFilesPanelID:
            tree = RemotePages.phoneFilesPage(state)
        default:
            tree = RemotePages.settingsPage(state)
        }
        return .page(tree)
    }

    // MARK: - Commands

    public func runCommand(_ commandID: String, app: App) throws {
        switch commandID {
        case Command.pairWithQR:
            startQRPairing()
            if let qr = activeQR {
                try? app.showMessage("Pairing code \(qr.code) open for 5m (\(qr.address))", icon: "qrcode")
            } else if let msg = notice {
                throw CommandRefused(msg)
            }
        case Command.restartAgent:
            let res = supervisor.restartAgent(settings: settingsStore.load())
            lastSnapshot = pollSnapshot()
            syncClosedIslandStatus(to: app)
            if res.succeeded {
                try? app.showMessage("Vitruvian Remote Mac helper restarted", icon: "arrow.clockwise")
            } else {
                throw CommandRefused(res.output.isEmpty ? "Could not restart the Mac helper" : res.output)
            }
        case Command.toggleNotifications:
            let settings = settingsStore.load()
            guard settings.notificationsConfigured else {
                throw CommandRefused("Configure ntfy URL and topic in Vitruvian Remote settings first")
            }
            let next = !settingsStore.notifyEnabledOnDisk
            try settingsStore.setNotifyEnabledOnDisk(next)
            _ = supervisor.restartAgent(settings: settings)
            lastSnapshot = pollSnapshot()
            syncClosedIslandStatus(to: app)
            try? app.showMessage(next ? "Push notifications enabled" : "Push notifications muted", icon: "bell")
        case Command.togglePermissionHook:
            let next = !supervisor.isPermissionHookInstalled()
            let res = supervisor.setPermissionHookEnabled(next)
            if res.succeeded {
                try? app.showMessage(
                    next ? "Claude Code permission hook enabled" : "Claude Code permission hook removed",
                    icon: "checkmark.shield"
                )
            } else {
                throw CommandRefused(res.output.isEmpty ? "Could not update Claude Code settings" : res.output)
            }
        case Command.copyMCPCommand:
            copyMCPSetupCommand(app: app)
            try? app.showMessage("Copied Claude Code Phone MCP command", icon: "doc.on.doc")
        case Command.openLog:
            openAgentLog(app: app)
        case Command.pingPhone:
            switch continuityClient.pingPhone() {
            case .success:
                try? app.showMessage("Pinged paired phone", icon: "bell.badge")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.mirrorPhone:
            switch mirror.start(pairedModel: lastSnapshot.phone?.device?.model) {
            case .failed(let why):
                throw CommandRefused(why)
            case let outcome:
                try? app.showMessage(outcome.message, icon: "iphone")
            }
        case Command.ringPhone:
            switch continuityClient.ringPhone(action: "start") {
            case .success:
                try? app.showMessage("Ringing paired phone", icon: "iphone.radiowaves.left.and.right")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.shareFileToPhone:
            guard let fileURL = pickShareFile() else {
                return
            }
            switch continuityClient.shareFileToPhone(path: fileURL.path) {
            case .success(let name):
                try? app.showMessage("Sent \(name) to paired phone", icon: "paperplane")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.shareFinderSelection:
            switch shareFinderOrClipboardToPhone() {
            case .success(let msg):
                try? app.showMessage(msg, icon: "doc.badge.arrow.up")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.shareUrlToPhone:
            let copied = readClipboardString() ?? ""
            guard let validURL = ContinuityClient.extractHTTPURL(from: copied) else {
                throw CommandRefused("Copy an http:// or https:// URL to your clipboard first.")
            }
            switch continuityClient.shareURLToPhone(url: validURL) {
            case .success:
                try? app.showMessage("Opened \(validURL) on paired phone", icon: "link")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.shareTextToPhone:
            let copied = readClipboardString() ?? ""
            switch continuityClient.shareTextToPhone(text: copied) {
            case .success:
                try? app.showMessage("Sent copied text to paired phone", icon: "text.bubble")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.exportPhoneContacts:
            switch exportPhoneContactsToDownloads() {
            case .success(let savedURL):
                _ = try? app.open(savedURL.absoluteString)
                try? app.showMessage("Saved \(savedURL.lastPathComponent) to Downloads", icon: "person.crop.rectangle.stack")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.toggleClipboardSync:
            let next = !settingsStore.load().clipboardSyncEnabled
            setClipboardSyncEnabled(next)
            try? app.showMessage(
                next ? "Clipboard sync to phone turned on" : "Clipboard sync turned off",
                icon: "doc.on.clipboard"
            )
        case Command.silenceIncomingCall:
            switch commsClient.callAction(action: "mute_ringer") {
            case .success:
                try? app.showMessage("Silenced incoming call ringer", icon: "speaker.slash")
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        case Command.togglePauseOnCall:
            let next = !settingsStore.load().pauseOnCall
            setPauseOnCallEnabled(next)
            try? app.showMessage(
                next ? "Auto-pause Mac media on call turned on" : "Auto-pause Mac media on call turned off",
                icon: "pause.circle"
            )
        case Command.toggleKeepAwake:
            let currentlyActive = lastSnapshot.inhibit?.active ?? false
            switch slice3Client.setInhibit(enabled: !currentlyActive, reason: "Vitruvian Atrium") {
            case .success(let st):
                lastSnapshot.inhibit = st
                try? app.showMessage(
                    st.active ? "Keep Mac Awake turned on" : "Keep Mac Awake turned off",
                    icon: "bolt.shield"
                )
            case .failure(let err):
                throw CommandRefused(err.userMessage)
            }
        default:
            throw CommandRefused("Unknown command \(commandID)")
        }
    }

    // MARK: - Internal Helpers

    private func performSwitchToExtension() {
        let wasHookInstalled = supervisor.isPermissionHookInstalled()
        if choiceDraft.copyFromStandalone {
            _ = try? RemoteDataCopy.copy(from: appProfile, to: profile, home: home)
        }
        _ = try? RemoteChoiceFile.choose(.extension, at: profile.choiceFileURL)
        confirmingUseExtension = false
        supervisor.stopStandaloneAgent(disableLaunchAgentAtLogin: choiceDraft.disableStandaloneAtLogin)
        if supervisor.allowChildSpawn {
            terminateStandaloneApp()
            if choiceDraft.trashStandaloneApp {
                trashStandaloneAppBundle()
            }
        }
        if wasHookInstalled {
            _ = supervisor.setPermissionHookEnabled(true)
        }
        let settings = settingsStore.load()
        _ = supervisor.startSupervisedProcess(settings: settings)
        lastSnapshot = pollSnapshot()
        notice = choiceDraft.copyFromStandalone
            ? "Switched to the Vitruvian extension and copied your standalone pairing and settings."
            : "Switched to the Vitruvian extension."
    }

    private func performSwitchToStandaloneApp() {
        let wasHookInstalled = supervisor.isPermissionHookInstalled()
        supervisor.stopSupervisedProcess()
        _ = try? RemoteChoiceFile.choose(.app, at: profile.choiceFileURL)
        confirmingUseExtension = false
        if supervisor.allowChildSpawn {
            let appSupervisor = AgentSupervisor(profile: appProfile, home: home)
            if wasHookInstalled {
                _ = appSupervisor.setPermissionHookEnabled(true)
            }
            let appSettings = RemoteSettingsStore(profile: appProfile).load()
            _ = appSupervisor.restartAgent(settings: appSettings)
        }
        lastSnapshot = StatusSnapshot(state: .down)
        notice = "Switched to the standalone Vitruvian Remote setup."
    }

    private func startQRPairing() {
        let settings = settingsStore.load()
        let tsAddress = resolveTailscaleAddress()
        let lanAddr = settings.allowLan ? resolveLanAddress() : nil
        guard let address = tsAddress ?? lanAddr else {
            notice = settings.allowLan
                ? "Neither Tailscale nor local Wi-Fi is connected on this Mac. Connect one or pair with the 6-digit code shown on the phone."
                : "Tailscale is not connected on this Mac. Connect Tailscale, enable LAN mode, or pair with the 6-digit code shown on the phone."
            return
        }
        let code = QRPairing.newCode()
        let extraLan = (tsAddress != nil) ? lanAddr : nil
        guard let url = QRPairing.pageURL(
            address: address,
            code: code,
            lanAddress: extraLan,
            allowLan: settings.allowLan,
            name: QRPairing.thisMacName()
        ),
              let pngDataURL = QRPairing.pngDataURL(for: url.absoluteString)
        else {
            notice = "Could not build pairing QR code."
            return
        }
        let res = supervisor.pair(code: code)
        guard res.succeeded else {
            notice = res.output.isEmpty ? "Could not open pairing window." : res.output
            return
        }
        activeQR = RemotePages.ActiveQRSession(
            code: code,
            address: address,
            url: url,
            pngDataURL: pngDataURL,
            expiresAt: Date().addingTimeInterval(5 * 60)
        )
        notice = "Pairing open for 5 minutes (code \(code))."
    }

    private func submitPairCode(_ rawCode: String) {
        guard let code = PairCode.normalize(rawCode) else {
            notice = "Code must be six ASCII digits (for example, 482917)."
            return
        }
        let res = supervisor.pair(code: code)
        if res.succeeded {
            pairCodeDraft = ""
            notice = "Pairing open for 5 minutes: the phone showing \(code) can now claim a token."
        } else {
            notice = res.output.isEmpty ? "Pairing failed." : res.output
        }
    }

    private func copyMCPSetupCommand(app: App?) {
        let cmd = profile.mcpAddCommand
        if let app, (try? app.setClipboardText(cmd)) == true {
            notice = "Copied Claude Code MCP command to the clipboard."
            return
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(cmd, forType: .string)
        notice = "Copied Claude Code MCP command to the clipboard."
    }

    private func openAgentLog(app: App?) {
        let logURL = profile.logURL
        if !FileManager.default.fileExists(atPath: logURL.path) {
            try? FileManager.default.createDirectory(
                at: logURL.deletingLastPathComponent(),
                withIntermediateDirectories: true
            )
            FileManager.default.createFile(atPath: logURL.path, contents: nil)
        }
        if let app, (try? app.open(logURL.absoluteString)) == true {
            notice = "Opened \(logURL.lastPathComponent)."
            return
        }
        NSWorkspace.shared.open(logURL)
        notice = "Opened \(logURL.lastPathComponent)."
    }

    public func setClipboardSyncEnabled(_ enabled: Bool) {
        _ = try? settingsStore.update { $0.clipboardSyncEnabled = enabled }
        _ = continuityClient.setMacClipboardSync(enabled: enabled)
        reconcileClipboardWatcher()
        notice = enabled
            ? "Auto-syncing Mac clipboard to paired phone."
            : "Clipboard sync turned off."
    }

    public func setPauseOnCallEnabled(_ enabled: Bool) {
        _ = try? settingsStore.update { $0.pauseOnCall = enabled }
        _ = commsClient.setPauseOnCall(enabled: enabled)
        notice = enabled
            ? "Will auto-pause Mac media on incoming phone calls."
            : "Auto-pause media on phone calls turned off."
    }

    private func saveBatteryAlertThreshold() {
        let trimmed = batteryThresholdDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let rawVal = Int(trimmed), (5...50).contains(rawVal) else {
            notice = "Low battery threshold must be a whole number between 5 and 50%."
            return
        }
        switch commsClient.setBatteryAlert(thresholdPercent: rawVal) {
        case .success(let updated):
            batteryAlert = updated
            batteryThresholdDraft = "\(updated.thresholdPercent)"
            notice = "Low battery alert threshold set to \(updated.thresholdPercent)%."
        case .failure(let err):
            notice = err.userMessage
        }
    }

    private func saveAppRuleDraft() {
        let pkg = rulePackageDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !pkg.isEmpty else {
            notice = "Enter an Android package name (for example, com.slack)."
            return
        }
        let rule = AppRuleItem(
            package: pkg,
            mirror: ruleMirrorDraft,
            pauseMacMedia: rulePauseMediaDraft,
            muteMac: ruleMuteMacDraft
        )
        switch commsClient.upsertRule(rule) {
        case .success(let updated):
            appRules = updated
            rulePackageDraft = ""
            ruleMirrorDraft = true
            rulePauseMediaDraft = false
            ruleMuteMacDraft = false
            notice = "Saved auto-rule for \(pkg)."
        case .failure(let err):
            notice = err.userMessage
        }
    }

    public func setKdeconnectLanEnabled(_ enabled: Bool) {
        let updated = (try? settingsStore.update { $0.kdeconnectLanEnabled = enabled }) ?? settingsStore.load()
        _ = supervisor.restartAgent(settings: updated)
        lastSnapshot = pollSnapshot()
        if enabled, case .success(let st) = slice4Client.fetchKdePeers() {
            kdePeers = st
        } else if !enabled {
            kdePeers = KdeConnectPeersState()
        }
        notice = enabled
            ? "KDE Connect LAN interop enabled (UDP/TCP 1716)."
            : "KDE Connect LAN interop turned off."
    }

    private func refreshPhoneFilesState() {
        switch slice4Client.fetchPhoneFileRoots() {
        case .success(let st):
            phoneSafRoots = st.roots
            if let sel = selectedSafRootId, st.roots.contains(where: { $0.rootId == sel }) {
                loadSafDirectory(rootId: sel, path: currentSafPath)
            } else if let first = st.roots.first {
                selectedSafRootId = first.rootId
                currentSafPath = ""
                loadSafDirectory(rootId: first.rootId, path: "")
            } else {
                selectedSafRootId = nil
                currentSafPath = ""
                phoneSafEntries = []
            }
        case .failure:
            break
        }
    }

    private func loadSafDirectory(rootId: String, path: String) {
        switch slice4Client.listPhoneFiles(rootId: rootId, path: path) {
        case .success(let listed):
            phoneSafEntries = listed.entries
        case .failure(let err):
            notice = err.userMessage
        }
    }

    private func performKdePairAction(deviceId: String, action: String) {
        switch slice4Client.pairKdePeer(deviceId: deviceId, action: action) {
        case .success:
            if case .success(let st) = slice4Client.fetchKdePeers() {
                kdePeers = st
            }
            notice = "KDE Connect: \(action) \(deviceId)."
        case .failure(let err):
            notice = err.userMessage
        }
    }

    public static func sanitizeDownloadFilename(_ raw: String) -> String? {
        if raw.contains("/") || raw.contains("\\") ||
            raw.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
        {
            return nil
        }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty || trimmed == "." || trimmed == ".." || trimmed.contains("..") {
            return nil
        }
        return String(trimmed.prefix(255))
    }

    public static func saveDownloadedFile(_ filename: String, data: Data, into directory: URL) -> URL? {
        guard let safeName = sanitizeDownloadFilename(filename) else { return nil }
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        } catch {
            return nil
        }
        let nsName = safeName as NSString
        let stem = nsName.deletingPathExtension
        let ext = nsName.pathExtension
        for attempt in 0..<10_000 {
            let candidateName: String
            if attempt == 0 {
                candidateName = safeName
            } else if ext.isEmpty {
                candidateName = "\(stem) (\(attempt))"
            } else {
                candidateName = "\(stem) (\(attempt)).\(ext)"
            }
            let target = directory.appendingPathComponent(candidateName)
            do {
                try data.write(to: target, options: .withoutOverwriting)
                return target
            } catch let error as NSError where error.domain == NSCocoaErrorDomain && error.code == NSFileWriteFileExistsError {
                continue
            } catch {
                return nil
            }
        }
        return nil
    }

    private static let defaultSaveDownloadedFile: @Sendable (String, Data) -> URL? = { filename, data in
        let downloads = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Downloads", isDirectory: true)
        return saveDownloadedFile(filename, data: data, into: downloads)
    }

    private func beginSmsSendReview() {
        let recipients = RemotePages.parseSmsRecipients(smsRecipientDraft)
        let body = smsBodyDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        if recipients.isEmpty || (body.isEmpty && smsAttachmentDraft == nil) {
            notice = "Enter a recipient phone number and message text or attach an image."
            smsConfirmingSend = false
        } else {
            smsConfirmingSend = true
        }
    }

    private func loadSmsMessagesAndAttachments(threadId: String, reportErrors: Bool = false) {
        switch commsClient.fetchSmsMessages(threadId: threadId) {
        case .success(let msgs):
            smsMessages = msgs
            var fetchedCount = 0
            for msg in msgs.suffix(12) {
                for part in msg.mmsParts ?? [] where part.isImage {
                    guard let partId = part.partId,
                          !partId.isEmpty,
                          smsAttachmentsByPartId[partId] == nil,
                          fetchedCount < 6
                    else { continue }
                    fetchedCount += 1
                    if case .success(let att) = commsClient.fetchSmsAttachment(partId: partId) {
                        if smsAttachmentsByPartId.count >= 24, let firstKey = smsAttachmentsByPartId.keys.first {
                            smsAttachmentsByPartId.removeValue(forKey: firstKey)
                        }
                        smsAttachmentsByPartId[partId] = att
                    }
                }
            }
        case .failure(let err):
            if reportErrors {
                notice = err.userMessage
            }
        }
    }

    private struct ShareFlowError: Error {
        let userMessage: String
    }

    private func shareFinderOrClipboardToPhone() -> Result<String, ShareFlowError> {
        let urls = resolveFinderOrClipboardFiles()
        guard !urls.isEmpty else {
            return .failure(ShareFlowError(userMessage: "No file selected in Finder or copied to the clipboard."))
        }
        var sentNames: [String] = []
        for url in urls.prefix(10) {
            switch continuityClient.shareFileToPhone(path: url.path) {
            case .success(let name):
                sentNames.append(name)
            case .failure(let err):
                return .failure(ShareFlowError(userMessage: err.userMessage))
            }
        }
        if sentNames.count == 1, let first = sentNames.first {
            return .success("Sent \(first) to paired phone.")
        }
        return .success("Sent \(sentNames.count) files to paired phone (\(sentNames.joined(separator: ", "))).")
    }

    private static let phoneNavButtonMap: [String: (key: String, label: String)] = [
        RemotePages.Block.islandPhoneNavBack: ("back", "Back"),
        RemotePages.Block.islandPhoneNavHome: ("home", "Home"),
        RemotePages.Block.islandPhoneNavRecents: ("recents", "Recents"),
        RemotePages.Block.islandPhoneNavNotifications: ("notifications", "Notification Shade"),
        RemotePages.Block.islandPhoneNavQuickSettings: ("quick_settings", "Quick Settings"),
    ]

    private func exportPhoneContactsToDownloads() -> Result<URL, ContinuityClient.ContinuityError> {
        commsClient.exportContactsVCard().flatMap { data in
            guard let savedURL = saveDownloadedFile("vitruvian-phone-contacts.vcf", data) else {
                return .failure(.requestFailed("Exported contacts, but could not save vitruvian-phone-contacts.vcf to Downloads."))
            }
            return .success(savedURL)
        }
    }

    private func submitShareURLToPhone() {
        let candidate = shareUrlDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? (readClipboardString() ?? "")
            : shareUrlDraft
        guard let validURL = ContinuityClient.extractHTTPURL(from: candidate) else {
            notice = "Enter or copy an http:// or https:// URL first."
            return
        }
        switch continuityClient.shareURLToPhone(url: validURL) {
        case .success:
            shareUrlDraft = ""
            notice = "Opened \(validURL) on paired phone."
        case .failure(let err):
            notice = err.userMessage
        }
    }

    private func sendPhoneKeyboardInput(
        text: String? = nil,
        key: String? = nil,
        clear: Bool = false,
        clearDraftOnSuccess: Bool = false,
        successNotice: String
    ) {
        switch continuityClient.sendPhoneKeyboard(text: text, key: key, clear: clear) {
        case .success:
            if clearDraftOnSuccess {
                phoneKeyboardDraft = ""
            }
            notice = successNotice
        case .failure(let err):
            notice = err.userMessage
        }
    }

    public static func prepareSmsImageAttachment(url: URL) -> Result<RemotePages.SmsComposerAttachment, ContinuityClient.ContinuityError> {
        guard let raw = try? Data(contentsOf: url), !raw.isEmpty else {
            return .failure(.requestFailed("Could not read \(url.lastPathComponent)."))
        }
        let maxRawBytes = 3_932_160 // 5 MiB base64 ceiling
        let ext = url.pathExtension.lowercased()
        var finalBytes = raw
        var mime: String?
        if raw.starts(with: [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
            mime = "image/png"
        } else if raw.starts(with: [0xFF, 0xD8, 0xFF]) {
            mime = "image/jpeg"
        } else if raw.starts(with: Array("GIF87a".utf8)) || raw.starts(with: Array("GIF89a".utf8)) {
            mime = "image/gif"
        } else if raw.count >= 12 && raw.starts(with: Array("RIFF".utf8)) && Array(raw[8..<12]) == Array("WEBP".utf8) {
            mime = "image/webp"
        } else if ext == "tif" || ext == "tiff" || ext == "heic" || ext == "bmp",
                  let png = SystemPasteboardReader.pngData(fromTIFF: raw)
        {
            finalBytes = png
            mime = "image/png"
        }
        guard let resolvedMime = mime else {
            return .failure(.requestFailed("Select a PNG, JPEG, GIF, or WebP image for MMS."))
        }
        let b64 = finalBytes.base64EncodedString()
        guard finalBytes.count <= maxRawBytes, b64.utf8.count <= 5 * 1024 * 1024 else {
            return .failure(.requestFailed("MMS image attachment exceeds 5 MiB base64 limit."))
        }
        return .success(
            RemotePages.SmsComposerAttachment(
                filename: url.lastPathComponent,
                mime: resolvedMime,
                base64: b64,
                bytes: finalBytes.count
            )
        )
    }

    public static func defaultResolveFinderOrClipboardFiles() -> [URL] {
        let finderURLs = readFinderSelectedFileURLs()
        if !finderURLs.isEmpty {
            return finderURLs
        }
        return readPasteboardFileURLs()
    }

    private static func readFinderSelectedFileURLs() -> [URL] {
        let script = """
        if application "Finder" is running then
            tell application "Finder"
                set sel to selection
                if (count of sel) > 0 then
                    set outPaths to {}
                    repeat with itm in sel
                        try
                            set p to POSIX path of (itm as alias)
                            set end of outPaths to p
                        end try
                    end repeat
                    set AppleScript's text item delimiters to linefeed
                    return outPaths as text
                end if
            end tell
        end if
        return ""
        """
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/osascript")
        proc.arguments = ["-e", script]
        let outPipe = Pipe()
        proc.standardOutput = outPipe
        proc.standardError = Pipe()
        guard (try? proc.run()) != nil else { return [] }
        proc.waitUntilExit()
        guard proc.terminationStatus == 0 else { return [] }
        let raw = String(decoding: outPipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        return filterRegularFileURLs(
            raw.split(whereSeparator: \.isNewline).map {
                URL(fileURLWithPath: String($0).trimmingCharacters(in: .whitespacesAndNewlines))
            }
        )
    }

    public static func readPasteboardFileURLs(pasteboard: NSPasteboard = .general) -> [URL] {
        let objs = pasteboard.readObjects(
            forClasses: [NSURL.self],
            options: [.urlReadingFileURLsOnly: true]
        ) as? [URL] ?? []
        return filterRegularFileURLs(objs)
    }

    private static func filterRegularFileURLs(_ candidates: [URL]) -> [URL] {
        let fm = FileManager.default
        var out: [URL] = []
        var seen = Set<String>()
        for url in candidates where url.isFileURL {
            let path = url.path
            var isDir: ObjCBool = false
            if fm.fileExists(atPath: path, isDirectory: &isDir), !isDir.boolValue, seen.insert(path).inserted {
                out.append(url)
            }
        }
        return out
    }

    public func reconcileClipboardWatcher() {
        let role = currentRole()
        let settings = settingsStore.load()
        if role.isActive && settings.clipboardSyncEnabled {
            let client = continuityClient
            clipboardWatcher.start { payload in
                switch payload {
                case .text(let text, let sha256):
                    _ = client.pushClipboardToPhone(text: text, sha256: sha256)
                case .image(let data, let mime, let sha256):
                    _ = client.pushClipboardImageToPhone(data: data, mime: mime, sha256: sha256)
                }
            }
        } else {
            clipboardWatcher.stop()
        }
    }

    public static func defaultPickShareFile() -> URL? {
        if Thread.isMainThread {
            return MainActor.assumeIsolated { runOpenPanel() }
        }
        let box = SendableURLBox()
        DispatchQueue.main.sync {
            box.url = MainActor.assumeIsolated { runOpenPanel() }
        }
        return box.url
    }

    @MainActor
    private static func runOpenPanel() -> URL? {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.prompt = "Send to Phone"
        return panel.runModal() == .OK ? panel.url : nil
    }

    public static func defaultTerminateStandaloneApp() {
        for app in NSRunningApplication.runningApplications(withBundleIdentifier: RemoteProfile.appBundleID) {
            app.terminate()
        }
    }

    public static func defaultTrashStandaloneAppBundle() {
        for path in RemoteCoexistence.defaultAppBundlePaths() where FileManager.default.fileExists(atPath: path) {
            let url = URL(fileURLWithPath: path)
            NSWorkspace.shared.recycle([url], completionHandler: nil)
        }
    }
}

private final class SendableURLBox: @unchecked Sendable {
    var url: URL?
}
