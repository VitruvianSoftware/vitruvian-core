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
import VitruvianSpeakerCore
import VitruvianToolKit
import VitruvianToolProtocol

/// The tool's two pages, pure functions of what it knows. English, as
/// Vitruvian Speaker is.
public enum Pages {
    /// The parts of the settings panel: one shown at a time, or every one
    /// under its own heading for an app that draws sections.
    public enum Section: String, CaseIterable, Sendable {
        case general, speakers, monitor, agents, googleCloud

        public var title: String {
            switch self {
            case .general: return "General"
            case .speakers: return "Speakers"
            case .monitor: return "Chats"
            case .agents: return "AI Agents"
            case .googleCloud: return "Google Cloud"
            }
        }
    }

    /// The Google Home sign-in, as Settings shows it: never a token.
    public struct Account: Equatable, Sendable {
        public var isSignedIn = false
        public var email: String?
        public var hasOAuthClient = false
        public var hasAntigravityTokens = false
        /// The person's own OAuth client id, if one is saved. Never its secret.
        public var customOAuthClientId: String?
        public var hasCustomOAuthClientSecret = false
        /// Vitruvian Speaker.app was packaged with a shared OAuth client.
        public var hasBundledOAuthClient = false

        public init(isSignedIn: Bool = false, email: String? = nil, hasOAuthClient: Bool = false, hasAntigravityTokens: Bool = false,
                    customOAuthClientId: String? = nil, hasCustomOAuthClientSecret: Bool = false, hasBundledOAuthClient: Bool = false) {
            self.isSignedIn = isSignedIn
            self.email = email
            self.hasOAuthClient = hasOAuthClient
            self.hasAntigravityTokens = hasAntigravityTokens
            self.customOAuthClientId = customOAuthClientId
            self.hasCustomOAuthClientSecret = hasCustomOAuthClientSecret
            self.hasBundledOAuthClient = hasBundledOAuthClient
        }
    }

    /// The coding agents, as AI Agents shows them.
    public struct Agents: Equatable {
        /// Each agent's state, read from its files.
        public var statuses: [AgentIntegration.AgentStatus] = []
        /// The command a hook runs, by agent: only while Vitruvian Speaker is
        /// installed, since without it there is nothing a hook could run.
        public var hookCommands: [CodingAgent: String] = [:]
        /// The 1.x chat-monitor launch agent is still on this Mac.
        public var legacyLaunchAgent = false

        public init(statuses: [AgentIntegration.AgentStatus] = [], hookCommands: [CodingAgent: String] = [:],
                    legacyLaunchAgent: Bool = false) {
            self.statuses = statuses
            self.hookCommands = hookCommands
            self.legacyLaunchAgent = legacyLaunchAgent
        }
    }

    /// Where Vitruvian Speaker keeps things, and the versions, as Files lists them.
    public struct Files: Equatable, Sendable {
        public var settings = ""
        public var secrets = ""
        public var history = ""
        public var toolVersion = ToolVersion.current
        /// The installed Vitruvian Speaker's version; nil when it cannot be read.
        public var vitruvianSpeakerVersion: String?

        public init(settings: String = "", secrets: String = "", history: String = "", toolVersion: String = ToolVersion.current,
                    vitruvianSpeakerVersion: String? = nil) {
            self.settings = settings
            self.secrets = secrets
            self.history = history
            self.toolVersion = toolVersion
            self.vitruvianSpeakerVersion = vitruvianSpeakerVersion
        }
    }

    /// The Chats credentials and surroundings, as Settings shows
    /// them: whether a Slack, Beeper or Courier token is saved, never the
    /// token.
    public struct Chat: Equatable, Sendable {
        public var hasSlackToken = false
        public var hasBeeperToken = false
        public var hasCourierToken = false
        /// A Gemini API key is saved, for the rewording and the Gemini voice.
        public var hasGeminiKey = false
        /// The Google Chat login exists with every Chat scope.
        public var hasChatAccess = false
        /// Where the `gws` command is; nil when it is not installed.
        public var gwsPath: String?
        /// The process that runs the chat monitor (Vitruvian Speaker.app, for the
        /// app) is running, and so can read messages.
        public var ownerRunning = false
        /// What the monitor last wrote about itself (`ChatMonitorStatusFile`),
        /// as far as it can be believed: with its owner not running it never
        /// reads as running, whatever the file says.
        public var monitor: ChatMonitorStatus?

        public init(hasSlackToken: Bool = false, hasChatAccess: Bool = false, gwsPath: String? = nil, ownerRunning: Bool = false,
                    monitor: ChatMonitorStatus? = nil, hasBeeperToken: Bool = false, hasGeminiKey: Bool = false,
                    hasCourierToken: Bool = false) {
            self.hasSlackToken = hasSlackToken
            self.hasBeeperToken = hasBeeperToken
            self.hasCourierToken = hasCourierToken
            self.hasGeminiKey = hasGeminiKey
            self.hasChatAccess = hasChatAccess
            self.gwsPath = gwsPath
            self.ownerRunning = ownerRunning
            self.monitor = monitor?.believed(ownerRunning: ownerRunning)
        }

        /// The monitor is polling: its owner runs and says so.
        public var monitorRunning: Bool { ownerRunning && monitor?.isRunning == true }

        /// Whether `app`'s token is saved.
        public func hasToken(_ app: ChatApp) -> Bool {
            switch app {
            case .beeper: return hasBeeperToken
            case .courier: return hasCourierToken
            }
        }

        /// What went wrong while it ran, when it is running.
        public var runtimeError: String? {
            guard monitorRunning, let error = monitor?.lastError?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !error.isEmpty else { return nil }
            return error
        }
    }

    public struct Status: Equatable {
        public var installed = true
        public var config = SpeakerConfig()
        public var volume: Volume?
        /// What Vitruvian Speaker is doing for the tool right now, if anything.
        public var busy: Job?
        /// The last thing worth saying: where a text was spoken, or why not.
        public var notice: String?
        public var now: Date?
        public var quietNow = false
        /// The app draws a `choice` block; without it, a list stands in.
        public var offersChoice = false
        /// The app draws a `chips` block (`ProtocolFeature.chips`): Beeper's
        /// networks are then one block, not a switch each.
        public var offersChips = false
        /// The app groups a page into sections (`ProtocolFeature.sections`).
        public var offersSections = false
        /// The app opens Vitruvian Speaker's settings panel when the tool's answer
        /// names it (`VitruvianSpeakerTool.openSettingsFeature`): the island's
        /// last line is then a "More settings…" button, not where to look.
        public var opensSettings = false
        /// Why the settings file does not read, while it does not. Nothing
        /// is saved until it reads again.
        public var configProblem: String?
        /// The section picked, for an app that does not draw sections.
        public var section = Section.general
        /// The setup job Vitruvian Speaker is running, beside any speaker job.
        public var setupBusy: Job?
        /// Courier's switch was turned on from the island with no token
        /// saved: the island asks for the token under it, and Courier goes
        /// on once one is saved.
        public var courierTokenAsked = false
        /// The last thing a setup job said.
        public var setupNotice: String?
        public var account = Account()
        /// What the last media-pause test said.
        public var mediaPauseReport: String?
        /// The homes this account sees; nil until they have been listed.
        public var homes: [HomeStructure]?
        public var selectedHomeId: String?
        /// The English voices installed on this Mac.
        public var voices: [LocalVoice] = []
        /// The saved AI voices, and whether the AI voice is ready: read
        /// while the AI voice is the engine.
        public var aiVoices: [AIVoiceEntry] = []
        public var aiVoiceStatus: AIVoiceStatus?
        public var previewing = false
        /// A tap on a speaker removes it, rather than making it the default.
        public var removingSpeakers = false
        public var chat = Chat()
        public var agents = Agents()
        public var files = Files()
        /// The Client ID typed under Google Cloud and not saved yet.
        public var draftClientId = ""
        /// A client secret is typed and not saved yet. The field itself is
        /// always drawn empty: a secret goes in and never comes back out.
        public var draftClientSecretTyped = false
        /// The shared history (`BroadcastHistory`), newest first: what the
        /// app, `VitruvianSpeaker --say` and the Stop hook have spoken.
        public var recentBroadcasts: [BroadcastLogItem] = []
        /// An AI-voice clip is kept (`SpokenClipStore`), so "That one
        /// sounded wrong" has one to flag.
        public var hasSpokenClip = false
        /// Which Vitruvian Speaker is in use, and the step the person is on.
        public var door = DoorState()
        /// What the engine said when it last put a speaker back
        /// (`VolumeRestoreCoordinator.lastReport`); nil until it has.
        public var volumeRestoreReport: String?
        /// Number of announcements waiting in the snooze queue.
        public var queuedCount = 0
        /// When the phone's link went down, while phone output is on and
        /// it has not been seen back (`PhoneLinkStatusFile.outageSince`).
        public var phoneOutageSince: Date?
        /// Whether Custom… is open in the island's snooze interval picker.
        public var customIslandSnoozeOpen = false
        /// Whether Custom… is open for Default snooze length in General settings.
        public var customDefaultSnoozeOpen = false

        public init() {}

        /// Not signed in, or signed in with no speakers yet: the island
        /// offers the first-run steps where the speaker picker would be.
        public var needsSetup: Bool { !account.isSignedIn || config.targets.isEmpty }

        public var effectiveNow: Date { now ?? Date() }
    }

    public static let releases = "https://github.com/VitruvianSoftware/vitruvian-core/releases?q=vitruvian-speaker"
    public static let maxSpeakerRows = 20
    /// How many of the history's entries the island lists: the island has
    /// little room, and the menu bar app keeps the rest.
    public static let maxRecentBroadcasts = 3
    /// How many homes the island's setup offers as buttons.
    public static let maxSetupHomes = 10
    public static let noRecentBroadcasts = "No recent announcements"
    public static let vitruvianSpeakersOff = "Home speakers are off"
    /// A volume or mute that waited, dropped: it was for the old speaker.
    public static let pendingDropped = "The waiting volume or mute change was dropped: the speaker changed"
    /// Where to fix a chat problem, for an app that cannot open Vitruvian Speaker's
    /// settings (3.57 and before): the Section menu's Chats.
    public static let fixChatInSettings = "Fix it in Vitruvian Settings › Extensions › Speaker › Section: Chats"
    /// The same, for an app that draws every section on one page: there is
    /// no Section menu, only Chats on the page.
    public static let fixChatInSettingsOnOnePage = "Fix it in Vitruvian Settings › Extensions › Speaker › Chats"
    /// The warning's button, for an app that can: opens Vitruvian Speaker's
    /// settings on Chats.
    public static let openChatSettingsButton = "Open Chats…"
    /// The same button for an app that draws every section on one page:
    /// the answer opens Settings at its top and cannot name a section.
    public static let openSettingsButton = "Open Settings…"
    /// The token fields' save buttons, as Vitruvian Speaker's own Settings has.
    public static let saveTokenButton = "Save Token"
    public static let slackTokenTitle = "User token (xoxp-…)"
    public static let beeperTokenTitle = "Access token"
    /// The island's token fields, under a source switched on with no token.
    public static let pasteSlackToken = "Paste Slack token and press Return"
    public static let pasteBeeperToken = "Paste Beeper token and press Return"
    public static let pasteCourierToken = "Paste Courier token and press Return"
    /// Under Courier's switch while no token is saved: Courier stays off
    /// until one is, as in Vitruvian Speaker's own Settings.
    public static let courierTokenFirst = "Save a token to turn Courier on."
    /// Under the island's Courier token field: where the token comes from.
    public static let courierTokenSteps = "Make a token in Courier: Settings › Integrations › New connection…, then paste it here."
    /// The Gemini API key's field, its island placeholder and its button.
    public static let geminiKeyTitle = "Gemini API key"
    public static let pasteGeminiKey = "Paste Gemini API key and press Return"
    public static let saveKeyButton = "Save Key"
    /// The custom style's field.
    public static let customStyleTitle = "Custom style"
    public static let customStylePlaceholder = "e.g. One short sentence, like a ship captain"
    /// Under the Style picker, for an app that draws help.
    public static let styleHelp = "How a coding agent's reply is worded before it is spoken. "
        + "Written for listening has a language model say the whole reply for the ear (tables as sentences, "
        + "no symbols) and is used only when it keeps every number and name; the other styles say it in a "
        + "sentence or two. Chat messages and what you type are always read as written."
    public static let styleModelHelp = SettingsCatalog.styleModelHelp
    public static let geminiKeyHelp = "Make a key at aistudio.google.com › Get API key. "
        + "With Gemini TTS, what this Mac says is sent to Google to be spoken; "
        + "with no key, or when Gemini fails, this Mac uses the Mac voice below."
    /// Where the rest of Vitruvian Speaker's settings are, at the foot of the
    /// island, for an app that cannot open them (3.57 and before).
    public static let moreSettings = "More settings: Vitruvian Settings › Extensions › Speaker"
    /// The button that opens them, for an app that can.
    public static let moreSettingsButton = "More settings…"
    /// The island's button that speaks what is on the clipboard.
    public static let sayClipboardButton = "Speak clipboard"
    public static let soundedWrongButton = "That one sounded wrong"
    public static let soundedWrongHint = "Keeps the last AI-voice announcement's audio and details so it can be looked at."
    /// The island's button that pauses automated announcements for 30 minutes.
    public static let snoozeButton = "Snooze 30 min"
    /// The island's button label for pausing automated announcements for `minutes`.
    public static func snoozeButton(minutes: Int) -> String {
        "Snooze \(minutes) min"
    }
    /// The island's button while snoozed, showing local end time and clearing snooze.
    public static func resumeSnoozeButton(
        until: Date, queuedCount: Int = 0, calendar: Calendar = .current
    ) -> String {
        let time = SpeakerConfig.localTimeHHmm(until, calendar: calendar)
        if queuedCount > 0 {
            return "Resume now (snoozed until \(time) · \(queuedCount) queued)"
        }
        return "Resume now (snoozed until \(time))"
    }
    /// What Preview says, in the voice picked.
    public static let previewText = "This is how announcements will sound on this Mac."

    public enum Block {
        public static let say = "say"
        /// The island's button that speaks the clipboard, as the
        /// `sayClipboard` command does.
        public static let sayClipboard = "sayClipboard"
        /// Under Recent Broadcasts: flags the last AI-voice clip, as the
        /// `soundedWrong` command does.
        public static let soundedWrong = "soundedWrong"
        public static let broadcasting = "broadcasting"
        public static let quiet = "quiet"
        public static let snooze = "snooze"
        public static let snoozePreset = "snoozePreset"
        public static let snoozeCustomMinutes = "snoozeCustomMinutes"
        public static let snoozeDefaultLength = "snoozeDefaultLength"
        public static let snoozeDefaultCustom = "snoozeDefaultCustom"
        public static let snoozeQueue = "snoozeQueue"
        /// The island's Mute switch: on mutes, off unmutes.
        public static let mute = "mute"
        public static let volume = "volume"
        public static let speakers = "speakers"
        public static let section = "section"
        public static let signIn = "signIn"
        public static let signOut = "signOut"
        public static let importAntigravity = "importAntigravity"
        public static let speechLength = "speechLength"
        public static let announceSource = "announceSource"
        public static let announcementStyle = "announcementStyle"
        public static let customStylePrompt = "customStylePrompt"
        public static let omlxURL = "omlxURL"
        public static let omlxModel = "omlxModel"
        public static let localEngine = "localEngine"
        public static let geminiVoice = "geminiVoice"
        public static let aiVoice = "aiVoice"
        public static let keepSpokenClips = "keepSpokenClips"
        public static let prepareAIVoice = "prepareAIVoice"
        public static let geminiApiKey = "geminiApiKey"
        public static let saveGeminiApiKey = "saveGeminiApiKey"
        public static let clearGeminiApiKey = "clearGeminiApiKey"
        public static let speakHome = "speakHome"
        public static let homeCastVoice = "homeCastVoice"
        public static let speakLocal = "speakLocal"
        public static let speakPhone = "speakPhone"
        public static let phoneVoiceEngine = "phoneVoiceEngine"
        public static let phonePauseMedia = "phonePauseMedia"
        public static let phoneHeadphonesOnly = "phoneHeadphonesOnly"
        public static let announceVolume = "announceVolume"
        public static let announceLevel = "announceLevel"
        public static let pauseMedia = "pauseMedia"
        public static let pauseExtra = "pauseExtra"
        public static let testMediaPause = "testMediaPause"
        public static let quietStart = "quietStart"
        public static let quietEnd = "quietEnd"
        public static let home = "home"
        public static let discover = "discover"
        public static let targets = "targets"
        public static let editSpeakers = "editSpeakers"
        public static let voice = "voice"
        public static let previewVoice = "previewVoice"
        public static let slackEnabled = "slackEnabled"
        public static let slackToken = "slackToken"
        public static let clearSlackToken = "clearSlackToken"
        /// Saves what was pasted into the Slack token field, as Return does.
        public static let saveSlackToken = "saveSlackToken"
        public static let beeperEnabled = "beeperEnabled"
        public static let beeperToken = "beeperToken"
        public static let clearBeeperToken = "clearBeeperToken"
        public static let saveBeeperToken = "saveBeeperToken"
        public static let beeperAnnounce = "beeperAnnounce"
        public static let beeperAddress = "beeperAddress"
        public static let courierEnabled = "courierEnabled"
        public static let courierToken = "courierToken"
        public static let clearCourierToken = "clearCourierToken"
        public static let saveCourierToken = "saveCourierToken"
        public static let courierAnnounce = "courierAnnounce"
        public static let courierAddress = "courierAddress"
        public static let googleChatEnabled = "googleChatEnabled"
        /// Each coding agent's own switch, under Broadcasting: on the
        /// island and in Settings › AI Agents.
        public static let claudeCodeEnabled = "claudeCodeEnabled"
        public static let antigravityEnabled = "antigravityEnabled"
        public static let opencodeEnabled = "opencodeEnabled"
        public static let codexEnabled = "codexEnabled"
        public static let chatSource = "chatSource"
        public static let grantChat = "grantChat"
        public static let disconnectChat = "disconnectChat"
        public static let gwsAccount = "gwsAccount"
        public static let muteOwnMessages = "muteOwnMessages"
        public static let pollInterval = "pollInterval"
        public static let openGoogleCloud = "openGoogleCloud"
        public static let oauthClientId = "oauthClientId"
        public static let oauthClientSecret = "oauthClientSecret"
        public static let saveOAuthClient = "saveOAuthClient"
        public static let clearOAuthClient = "clearOAuthClient"
        public static let removeLegacyAgent = "removeLegacyAgent"
        public static let startChatMonitor = "startChatMonitor"
        public static let stopChatMonitor = "stopChatMonitor"
        /// The island's last line, as a button: opens Settings on
        /// Vitruvian Speaker's detail.
        public static let moreSettings = "moreSettings"
        /// The island's chat warning, as a button: opens Settings on
        /// Vitruvian Speaker's Chats.
        public static let openChatSettings = "openChatSettings"
        // The island's first-run setup and its outputs. Their own ids, so
        // the island never answers to a settings control's.
        public static let setupSignIn = "setup.signIn"
        public static let setupImportAntigravity = "setup.importAntigravity"
        public static let setupDiscover = "setup.discover"
        public static let setupDiscoverHomePrefix = "setup.discoverHome."
        public static let outputHome = "output.home"
        public static let outputLocal = "output.local"
        public static let outputPhone = "output.phone"
        /// A Recent Broadcasts row: a tap speaks it again.
        public static let replayPrefix = "replay."
        public static let beeperNetworkPrefix = "beeper.network."
        /// Beeper's networks as one `chips` block, for an app that draws
        /// one (`Status.offersChips`): a chip on reads the network, off
        /// mutes it.
        public static let beeperNetworks = "beeperNetworks"
        public static let courierNetworkPrefix = "courier.network."
        /// Courier's networks as one `chips` block, as Beeper's are.
        public static let courierNetworks = "courierNetworks"

        /// `app`'s switch.
        public static func enabled(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return beeperEnabled
            case .courier: return courierEnabled
            }
        }

        /// `app`'s Announce picker.
        public static func announce(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return beeperAnnounce
            case .courier: return courierAnnounce
            }
        }

        /// `app`'s server address field.
        public static func address(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return beeperAddress
            case .courier: return courierAddress
            }
        }

        /// `app`'s networks as one `chips` block.
        public static func networks(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return beeperNetworks
            case .courier: return courierNetworks
            }
        }

        /// `app`'s token field, its save and its clear buttons.
        public static func token(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return beeperToken
            case .courier: return courierToken
            }
        }

        public static func saveToken(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return saveBeeperToken
            case .courier: return saveCourierToken
            }
        }

        public static func clearToken(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return clearBeeperToken
            case .courier: return clearCourierToken
            }
        }

        static func networkPrefix(_ app: ChatApp) -> String {
            switch app {
            case .beeper: return beeperNetworkPrefix
            case .courier: return courierNetworkPrefix
            }
        }

        /// One of `app`'s network switches, by the network's key, as
        /// `beeperNetwork` is for Beeper.
        public static func network(_ app: ChatApp, _ key: String) -> String { "\(networkPrefix(app))\(key)" }

        /// The app and network key a switch's id names; nil for any other
        /// id, or a key no network has.
        public static func networkKey(_ id: String) -> (app: ChatApp, key: String)? {
            for app in ChatApp.allCases {
                if let key = networkKey(id, of: app) { return (app, key) }
            }
            return nil
        }

        /// The network key one of `app`'s switches names; nil for any other id.
        public static func networkKey(_ id: String, of app: ChatApp) -> String? {
            let prefix = networkPrefix(app)
            guard id.hasPrefix(prefix) else { return nil }
            let key = id.dropFirst(prefix.count)
            guard !key.isEmpty, key.unicodeScalars.allSatisfy({
                ("a"..."z").contains($0) || ("0"..."9").contains($0) || $0 == "_" || $0 == "-"
            }) else { return nil }
            return String(key)
        }

        /// The switch for `agent`'s announcements.
        public static func agentEnabled(_ agent: CodingAgent) -> String {
            switch agent {
            case .claudeCode: return claudeCodeEnabled
            case .antigravity: return antigravityEnabled
            case .opencode: return opencodeEnabled
            case .codex: return codexEnabled
            }
        }

        /// The agent a switch's id names; nil for any other id.
        public static func agentEnabledAgent(_ id: String) -> CodingAgent? {
            CodingAgent.allCases.first { agentEnabled($0) == id }
        }

        /// The row of the broadcast `id` in the history. By its id, not its
        /// place: an announcement added between drawing and the tap moves
        /// every row down one, and would replay the wrong one.
        public static func replayBroadcast(_ id: UUID) -> String { "\(replayPrefix)\(id.uuidString)" }

        /// The broadcast a row's id names; nil for any other id.
        public static func replayBroadcastId(_ id: String) -> UUID? {
            guard id.hasPrefix(replayPrefix) else { return nil }
            return UUID(uuidString: String(id.dropFirst(replayPrefix.count)))
        }

        /// A Beeper network's switch: on reads it, off mutes it. By the
        /// network's key (`ChatAppClient.networkKey`): only `a-z`, `0-9`,
        /// `_` and `-`, and at most `ChatAppClient.maxNetworkKeyLength`
        /// (64) long, which keeps the id within the protocol's 128. The
        /// cap is the engine's; `beeperNetworkKey` checks the characters
        /// only, not the length.
        public static func beeperNetwork(_ key: String) -> String { network(.beeper, key) }

        /// The network key a switch's id names; nil for any other id, or a
        /// key no network has.
        public static func beeperNetworkKey(_ id: String) -> String? { networkKey(id, of: .beeper) }

        /// The button that finds the speakers of the home at `index` in
        /// the homes listed.
        public static func setupDiscoverHome(_ index: Int) -> String { "\(setupDiscoverHomePrefix)\(index)" }

        /// The index a home button's id names; nil for any other id.
        public static func setupDiscoverHomeIndex(_ id: String) -> Int? {
            guard id.hasPrefix(setupDiscoverHomePrefix) else { return nil }
            return Int(id.dropFirst(setupDiscoverHomePrefix.count)).flatMap { $0 >= 0 ? $0 : nil }
        }

        /// What every stand-in row id starts with (`rowId`).
        public static let rowIdPrefix = "row."

        /// The id of a list row, or the value of a choice's option, that
        /// stands for `value`: a speaker's key, a home's id, a voice. The
        /// value itself when the protocol takes it as a name
        /// (`ManifestRules.isWellFormedName`), as every value Vitruvian Speaker
        /// makes is. Else, for one written by hand (`Living Room`,
        /// `den:2`, one too long), `row.` and 16 hex digits made from it,
        /// the same every time: Vitruvian refuses a whole page over one id
        /// it does not take. A value that starts with `row.` is made a
        /// stand-in too, so no value is ever read as another's.
        public static func rowId(_ value: String) -> String {
            if ManifestRules.isWellFormedName(value), !value.hasPrefix(rowIdPrefix) { return value }
            // FNV-1a, 64 bits: not `hashValue`, which changes from run to run.
            var hash: UInt64 = 0xcbf2_9ce4_8422_2325
            for byte in value.utf8 {
                hash ^= UInt64(byte)
                hash = hash &* 0x0000_0100_0000_01b3
            }
            let hex = String(hash, radix: 16)
            return rowIdPrefix + String(repeating: "0", count: 16 - hex.count) + hex
        }

        /// The value among `values` that the row or option `id` stands
        /// for (`rowId`); nil for none of them. A value as it is also
        /// reads, as before: a menu an older tool drew answers with the key
        /// itself.
        public static func rowValue(_ id: String?, among values: some Sequence<String>) -> String? {
            guard let id else { return nil }
            let values = Array(values)
            return values.first { rowId($0) == id } ?? values.first { $0 == id }
        }

        /// What a button under AI Agents does to one agent. Its block id is
        /// `<action>.<agent>`, e.g. `installHook.claudeCode`. Never a colon:
        /// a block id is a protocol name (letters, digits, `.`, `-`, `_`),
        /// and Vitruvian refuses the whole page over one that is not
        /// (Vitruvian Speaker 1.27.1's `installHook:claudeCode` did that).
        public enum AgentAction: String, CaseIterable, Sendable {
            case installHook, removeHook, disableRival, addInstruction
        }

        public static func agent(_ action: AgentAction, _ agent: CodingAgent) -> String {
            "\(action.rawValue).\(agent.rawValue)"
        }

        /// The action and agent an AI Agents button's id names; nil for any
        /// other id. The colon of a page an older tool drew still reads.
        public static func agentAction(_ id: String) -> (AgentAction, CodingAgent)? {
            for separator: Character in [".", ":"] {
                let parts = id.split(separator: separator, maxSplits: 1, omittingEmptySubsequences: false).map(String.init)
                if parts.count == 2, let action = AgentAction(rawValue: parts[0]), let agent = CodingAgent(rawValue: parts[1]) {
                    return (action, agent)
                }
            }
            return nil
        }
    }

    // MARK: - The island page

    /// The island. While the other Vitruvian Speaker is in use, the quiet card
    /// (or the step the person started from it) is all there is; otherwise
    /// the choice card, when there is one, comes first. No heading: the
    /// island's header, and the menu bar panel's card, already name it.
    public static func island(_ status: Status) -> UITree {
        var quietFor: VitruvianSpeakerProfile.Door?
        if case .quiet(let other) = status.door.role { quietFor = other }
        if let other = quietFor {
            return UITree {
                if status.door.step == nil {
                    quietCardBlocks(other: other, starting: status.door.otherStarting)
                } else {
                    doorCardBlocks(status)
                }
                doorReportBlocks(status)
                moreSettingsBlocks(status)
            }
        }
        let config = status.config
        return UITree {
            doorCardBlocks(status)
            doorReportBlocks(status)
            configProblemBlocks(status)
            phoneLinkBlocks(status)
            if config.enabled { chatWarningBlocks(status) }
            // Before setup only this Mac or this phone can speak: offer the field
            // when it would. What you type plays regardless of automatic broadcasting.
            if !status.needsSetup || config.effectiveSpeakLocal || config.effectiveSpeakPhone {
                field(Block.say, title: "Say something", value: "", placeholder: "Type it and press Return")
                // The `sayClipboard` command, here because the island's
                // Tools grid leaves an extension's commands to its own page.
                button(Block.sayClipboard, UIText.plain(sayClipboardButton))
            }
            if let notice = status.notice { text(UIText.plain(notice), style: .caption) }
            if let busy = shownBusy(status) { text(UIText.plain(busyLine(busy)), style: .caption) }
            toggle(Block.broadcasting, "Broadcasting", isOn: config.enabled)
            // Off, the subordinate automatic broadcasting controls collapse,
            // while manual quick announcements, recent broadcasts, and settings remain.
            if config.enabled {
                broadcastingBlocks(status)
            } else {
                text(UIText.plain(SpeakerConfig.broadcastingOffLine), style: .caption)
                divider()
                recentBroadcastBlocks(status)
            }
            moreSettingsBlocks(status)
        }
    }

    /// What the island's Broadcasting switch governs, under it while it is
    /// on: how replies are said, quiet hours, the speaker, where to speak,
    /// what may speak and what was said.
    static func broadcastingBlocks(_ status: Status) -> [UIBlock] {
        let config = status.config
        return UITree {
            speakPicker(status)
            // The style rewords coding agents' replies only.
            if SettingsCatalog.Key.announcementStyle.shown(config: config) {
                stylePicker(status)
                customStyleBlocks(status)
                // A Gemini row with no key: the field to paste it, as Speak
                // on asks for it while Gemini speaks, in Settings' order.
                if config.showsStyleGeminiKey && !status.chat.hasGeminiKey {
                    field(Block.geminiApiKey, title: UIText.plain(geminiKeyTitle), value: "", placeholder: UIText.plain(pasteGeminiKey),
                          kind: .secret)
                    button(Block.saveGeminiApiKey, UIText.plain(saveKeyButton))
                }
            }
            toggle(Block.quiet, "Quiet hours", isOn: config.quietHoursEnabled ?? false)
            // The times only while quiet hours are on: off, they hold nothing.
            if SettingsCatalog.Key.quietHoursStart.shown(config: config) {
                quietHourBlocks(status)
            }
            if status.quietNow, let until = config.quietHoursEnd {
                text(UIText.plain("Quiet hours until \(until): what you type still plays"), style: .caption)
            }
            let now = status.effectiveNow
            if config.isSnoozed(at: now), let until = config.snoozeUntil {
                if status.queuedCount > 0 {
                    text(UIText.plain(SpeakerConfig.snoozedStatusLine(until, queuedCount: status.queuedCount)), style: .caption)
                }
                button(Block.snooze, UIText.plain(resumeSnoozeButton(until: until, queuedCount: status.queuedCount)))
            } else {
                let defaultMinutes = config.effectiveSnoozeDefaultMinutes
                button(Block.snooze, UIText.plain(snoozeButton(minutes: defaultMinutes)))
                let pickedValue = status.customIslandSnoozeOpen ? "custom" : "\(defaultMinutes)"
                picker(Block.snoozePreset, title: "Snooze interval", value: pickedValue,
                       options: snoozeOptions(custom: true), choice: status.offersChoice)
                if status.customIslandSnoozeOpen {
                    field(Block.snoozeCustomMinutes, title: "Custom snooze minutes (1-240)",
                          value: "\(defaultMinutes)", placeholder: "1-240", kind: .number)
                }
            }
            divider()
            if config.effectiveSpeakHome {
                if status.needsSetup {
                    setupBlocks(status)
                } else {
                    speakerBlocks(status)
                }
            }
            outputBlocks(status)
            divider()
            sourceBlocks(status)
            divider()
            recentBroadcastBlocks(status)
        }.blocks
    }

    /// The speaker job the island mentions. The read on every opening is
    /// not, while a level from before is shown: it would only make the
    /// page jump each time it opens.
    static func shownBusy(_ status: Status) -> Job? {
        guard let busy = status.busy else { return nil }
        if busy == .volume, status.volume?.percent != nil { return nil }
        return busy
    }

    /// The island's last line: the rest of the settings. A button that
    /// opens them, for an app that can; otherwise where to find them.
    static func moreSettingsBlocks(_ status: Status) -> [UIBlock] {
        if status.opensSettings {
            return [button(Block.moreSettings, UIText.plain(moreSettingsButton))]
        }
        return [text(UIText.plain(moreSettings), style: .caption)]
    }

    /// Phone output is on and the phone is not connected: its
    /// announcements are being dropped, so say so and how to fix it.
    static func phoneLinkBlocks(_ status: Status, calendar: Calendar = .current) -> [UIBlock] {
        guard let since = status.phoneOutageSince else { return [] }
        return [
            row(nil, UIText.plain(PhoneLinkStatusFile.headline(since: since, calendar: calendar)),
                subtitle: UIText.plain(PhoneLinkStatusFile.hint), icon: "iphone.slash"),
        ]
    }

    /// The settings file is there and does not read: said first, on both
    /// pages, since nothing is saved until it reads again.
    static func configProblemBlocks(_ status: Status) -> [UIBlock] {
        guard let problem = status.configProblem else { return [] }
        return [
            row(nil, "The settings file does not read", subtitle: UIText.plain(problem), icon: "exclamationmark.triangle.fill"),
            text("Nothing is saved until it reads again: fix or remove the file.", style: .caption),
        ]
    }

    /// The default speaker, its volume and Mute. Where the app draws a
    /// `choice`, the speaker and the volume are one-line menus; before 3.48
    /// they are the list and the typed field. With Home speakers off there
    /// is none of it: "Speak on" below says where it is spoken instead.
    static func speakerBlocks(_ status: Status) -> [UIBlock] {
        let config = status.config
        guard config.showsHomeControls else { return [] }
        let speakers = config.uniqueTargets()
        return UITree {
            if status.offersChoice {
                choice(Block.speakers, title: "Speaker", value: config.defaultDevice == nil ? "" : Block.rowId(config.defaultTarget),
                       options: speakerOptions(status))
            } else if !speakers.isEmpty {
                text("Speaker", style: .caption)
                list(Block.speakers, speakerRows(speakers, chosen: config.defaultTarget))
            }
            if config.defaultDevice != nil {
                if status.offersChoice {
                    choice(Block.volume, title: "Volume", value: status.volume?.percent.map(String.init) ?? "",
                           options: volumeOptions(status.volume?.percent))
                } else {
                    field(Block.volume, title: "Volume (0 to 100)", value: status.volume?.percent.map(String.init) ?? "",
                          placeholder: "Type a level and press Return", kind: .number)
                }
                toggle(Block.mute, "Mute", isOn: status.volume?.muted == true)
            }
            if let note = speakerNote(status) { text(UIText.plain(note), style: .caption) }
        }.blocks
    }

    /// The speaker menu: each speaker once, and "None picked" first while
    /// no speaker is the default, so the menu always shows what is so.
    static func speakerOptions(_ status: Status) -> [UIChoiceOption] {
        var options = SettingsCatalog(config: status.config).entry(.defaultTarget).choices.map {
            UIChoiceOption(value: Block.rowId($0.value), title: UIText.plain($0.label))
        }
        if status.config.defaultDevice == nil { options.insert(UIChoiceOption(value: "", title: "None picked"), at: 0) }
        return Array(options.prefix(UILimits.maxChoiceOptions))
    }

    /// The volume menu: every ten, with the level read kept in its place
    /// when it is between two, so the menu never quietly changes it. "—"
    /// stands first until the level is read.
    public static func volumeOptions(_ percent: Int?) -> [UIChoiceOption] {
        var levels = SettingsCatalog.volumeSteps
        if let percent, !levels.contains(percent) { levels = (levels + [percent]).sorted() }
        var options = levels.map { UIChoiceOption(value: String($0), title: UIText.plain("\($0) %")) }
        if percent == nil { options.insert(UIChoiceOption(value: "", title: "—"), at: 0) }
        return options
    }

    /// What the controls cannot show, only when it is not as usual: the
    /// speaker offline, or (without a menu) none picked.
    public static func speakerNote(_ status: Status) -> String? {
        guard let device = status.config.defaultDevice else { return status.offersChoice ? nil : "No speaker picked yet" }
        if status.volume?.online == false { return "\(device.name) is offline" }
        return nil
    }

    /// The first run, inline: the island cannot open Settings. Sign in,
    /// then find the speakers, as Settings' General and Speakers do.
    static func setupBlocks(_ status: Status) -> [UIBlock] {
        let account = status.account
        let idle = status.setupBusy == nil
        let canRun = status.installed && idle
        let homes = status.homes ?? []
        return UITree {
            heading("Setup")
            if account.isSignedIn {
                row(nil, "1 · Google sign-in", subtitle: UIText.plain(account.email.map { "Signed in as \($0)" } ?? "Signed in"),
                    icon: "checkmark.circle.fill")
            } else {
                row(nil, "1 · Google sign-in", subtitle: "Not signed in", icon: "exclamationmark.triangle.fill")
                button(Block.setupSignIn, "Sign In…", style: .prominent, enabled: canRun && account.hasOAuthClient)
                if !account.hasOAuthClient {
                    text("Sign In needs a Google Cloud project of your own first: set it up in Settings > Google Cloud.", style: .caption)
                }
                if account.hasAntigravityTokens {
                    button(Block.setupImportAntigravity, "Import Antigravity login", enabled: idle)
                }
            }
            row(nil, "2 · Find your speakers",
                subtitle: UIText.plain(status.config.targets.isEmpty ? "No speakers yet" : "Speakers found"),
                icon: status.config.targets.isEmpty ? "circle" : "checkmark.circle.fill")
            button(Block.setupDiscover, "Find Speakers", style: .prominent, enabled: canRun && account.isSignedIn)
            if homes.count > 1 {
                text("Or pick the home to find them in:", style: .caption)
                for (index, home) in homes.prefix(maxSetupHomes).enumerated() {
                    button(Block.setupDiscoverHome(index), UIText.plain(home.name), enabled: canRun && account.isSignedIn)
                }
            }
            if let busy = status.setupBusy { text(UIText.plain(busyLine(busy)), style: .caption) }
            if let notice = status.setupNotice { text(UIText.plain(notice), style: .caption) }
        }.blocks
    }

    /// Where announcements go: the outputs and what they add up to.
    static func outputBlocks(_ status: Status) -> [UIBlock] {
        let config = status.config
        let label = config.activeOutputsLabel
        return UITree {
            text("Speak on", style: .caption)
            toggle(Block.outputHome, "Home speakers", isOn: config.effectiveSpeakHome)
            toggle(Block.outputLocal, "This Mac", isOn: config.effectiveSpeakLocal)
            toggle(Block.outputPhone, "Your phone", isOn: config.effectiveSpeakPhone)
            // Gemini chosen with no key: the field to paste it, as for a
            // chat source switched on with no token.
            if config.geminiSpeaks && !status.chat.hasGeminiKey {
                field(Block.geminiApiKey, title: UIText.plain(geminiKeyTitle), value: "", placeholder: UIText.plain(pasteGeminiKey),
                      kind: .secret)
                button(Block.saveGeminiApiKey, UIText.plain(saveKeyButton))
            }
            text(UIText.plain(label.isEmpty ? outputsFooter(config) : "Speaking on \(label)"), style: .caption)
        }.blocks
    }

    /// What may speak, under Broadcasting: each coding agent and each chat
    /// app has its own switch, grouped under a caption as "Speak on" is.
    /// Drawn only while Broadcasting is on; Settings keeps them to set for
    /// later.
    static func sourceBlocks(_ status: Status) -> [UIBlock] {
        let config = status.config
        let chat = config.effectiveChatMonitor
        return UITree {
            text("Coding agents", style: .caption)
            for agent in CodingAgent.allCases {
                toggle(Block.agentEnabled(agent), UIText.plain(agent.displayName), isOn: config.announces(agent))
            }
            text("Chat apps", style: .caption)
            toggle(Block.slackEnabled, "Slack", isOn: chat.slackEnabled)
            // On with no token: the field to paste it, right under the
            // switch, so turning a source on is all it takes to find it.
            if chat.slackEnabled && !status.chat.hasSlackToken {
                field(Block.slackToken, title: UIText.plain(slackTokenTitle), value: "", placeholder: UIText.plain(pasteSlackToken),
                      kind: .secret)
                button(Block.saveSlackToken, UIText.plain(saveTokenButton))
            }
            toggle(Block.googleChatEnabled, "Google Chat", isOn: chat.googleChatEnabled)
            toggle(Block.beeperEnabled, "Beeper", isOn: chat.beeperEnabled)
            if chat.beeperEnabled && !status.chat.hasBeeperToken {
                field(Block.beeperToken, title: UIText.plain(beeperTokenTitle), value: "", placeholder: UIText.plain(pasteBeeperToken),
                      kind: .secret)
                button(Block.saveBeeperToken, UIText.plain(saveTokenButton))
            }
            islandBeeperBlocks(status)
            // Courier stays off until a token is saved, as in Vitruvian Speaker's
            // own Settings: turned on without one, the island asks for it
            // here and turns Courier on once it is saved.
            toggle(Block.courierEnabled, "Courier", isOn: chat.courierEnabled)
            if (chat.courierEnabled || status.courierTokenAsked) && !status.chat.hasCourierToken {
                field(Block.courierToken, title: UIText.plain(beeperTokenTitle), value: "",
                      placeholder: UIText.plain(pasteCourierToken), kind: .secret)
                button(Block.saveCourierToken, UIText.plain(saveTokenButton))
                text(UIText.plain(courierTokenSteps), style: .caption)
            }
            islandChatAppBlocks(.courier, status)
            // Skipping your own messages is for every chat app, so it
            // follows them all, and only while one of them reads.
            if chat.anySourceEnabled {
                toggle(Block.muteOwnMessages, "Skip messages I sent", isOn: chat.muteOwnMessages)
            }
        }.blocks
    }

    /// What follows Beeper's switch (and its token, when none is saved)
    /// while Beeper is on: which messages it announces, then a switch for
    /// each of its networks. Nothing while it is off.
    static func islandBeeperBlocks(_ status: Status) -> [UIBlock] {
        islandChatAppBlocks(.beeper, status)
    }

    /// The same for either app.
    static func islandChatAppBlocks(_ app: ChatApp, _ status: Status) -> [UIBlock] {
        guard status.config.effectiveChatMonitor.isEnabled(app) else { return [] }
        return announcePicker(app, status) + networkBlocks(app, status)
    }

    /// Under the networks while the monitor has not read Beeper: only the
    /// muted ones are known.
    public static let beeperNetworksLater = BeeperNetworkList.othersLater

    /// The Beeper networks, each with its switch's state, as the app's
    /// Settings window shows them too (`BeeperNetworkList`).
    public static func beeperNetworkList(_ status: Status) -> BeeperNetworkList {
        networkList(.beeper, status)
    }

    /// `app`'s networks, each with its switch's state.
    public static func networkList(_ app: ChatApp, _ status: Status) -> BeeperNetworkList {
        BeeperNetworkList(listed: networksRead(app, status), muted: status.config.effectiveChatMonitor.mutedNetworks(for: app))
    }

    /// The rows of `beeperNetworkList`.
    public static func beeperNetworkRows(_ status: Status) -> [BeeperNetworkState] {
        beeperNetworkList(status).rows
    }

    /// The networks the running monitor last listed; nil while it is not
    /// running or has not read Beeper.
    static func beeperNetworksRead(_ status: Status) -> [BeeperNetworkState]? {
        networksRead(.beeper, status)
    }

    /// The same for either app.
    static func networksRead(_ app: ChatApp, _ status: Status) -> [BeeperNetworkState]? {
        guard status.chat.monitorRunning else { return nil }
        return status.chat.monitor?.networks(for: app).states
    }

    /// A Courier network Vitruvian Speaker's own Slack or Google Chat reader
    /// covers, or one read through Courier anyway: its switch is the
    /// "read it here as well" choice (`ChatMonitorConfig.courierReadAnyway`),
    /// not a mute, as in Vitruvian Speaker's own Settings. Never for Beeper,
    /// whose skipped networks stay greyed.
    static func readsAnywaySwitch(_ app: ChatApp, _ row: BeeperNetworkState, _ monitor: ChatMonitorConfig) -> Bool {
        app == .courier && (row.state == .skipped || monitor.readsAnyway(app).contains(row.key))
    }

    /// A switch for each Beeper network, under a caption: on reads it, off
    /// mutes it. A network Vitruvian Speaker reads itself is shown off and
    /// greyed. With Beeper on and its networks not being read, the caption
    /// and the saved mutes, then where the others will show, even with no
    /// mutes saved. Nothing once the running monitor has listed none, nor
    /// with Beeper off and nothing saved. An app that draws chips gets the
    /// caption and the switches as one block (`beeperNetworkChips`).
    static func beeperNetworkBlocks(_ status: Status) -> [UIBlock] {
        networkBlocks(.beeper, status)
    }

    /// The same for either app. Courier's networks that Vitruvian Speaker reads
    /// itself are not greyed: their switch reads them through Courier as
    /// well (`readsAnywaySwitch`).
    static func networkBlocks(_ app: ChatApp, _ status: Status) -> [UIBlock] {
        let list = networkList(app, status)
        let monitor = status.config.effectiveChatMonitor
        guard list.shows(beeperEnabled: monitor.isEnabled(app)) else { return [] }
        return UITree {
            if let networks = networkChips(app, status, rows: list.rows) {
                networks
            } else {
                text(UIText.plain(beeperNetworksTitle), style: .caption)
                // Only a key a network can have (`ChatAppClient.networkKey`)
                // gets a switch: a mute saved by hand as `My Network` mutes
                // nothing, and its id would refuse the page.
                for row in list.rows where hasSwitch(app, row.key) {
                    if readsAnywaySwitch(app, row, monitor) {
                        let on = monitor.readsAnyway(app).contains(row.key)
                        toggle(Block.network(app, row.key), UIText.plain("\(row.name) · \(on ? alsoReadHere : beeperReadDirectly)"),
                               isOn: on)
                    } else {
                        switch row.state {
                        case .reading:
                            toggle(Block.network(app, row.key), UIText.plain(row.name), isOn: true)
                        case .muted:
                            toggle(Block.network(app, row.key), UIText.plain(row.name), isOn: false)
                        case .skipped:
                            toggle(Block.network(app, row.key), UIText.plain("\(row.name) · \(beeperReadDirectly)"), isOn: false,
                                   enabled: false)
                        }
                    }
                }
            }
            if !list.isListed {
                text(UIText.plain(BeeperNetworkList.othersLater(app)), style: .caption)
            }
        }.blocks
    }

    /// A Beeper network key that can be a switch: one `Block.beeperNetwork`
    /// reads back, in an id the protocol takes.
    static func hasSwitch(_ key: String) -> Bool {
        hasSwitch(.beeper, key)
    }

    /// The same for either app.
    static func hasSwitch(_ app: ChatApp, _ key: String) -> Bool {
        let id = Block.network(app, key)
        return Block.networkKey(id, of: app) == key && ManifestRules.isWellFormedName(id)
    }

    /// Over Beeper's networks: the caption, or the chips' title.
    static let beeperNetworksTitle = "Networks"
    /// Why a network Vitruvian Speaker reads itself cannot be muted.
    static let beeperReadDirectly = "Read directly"
    /// A Courier network Vitruvian Speaker reads itself, read through Courier
    /// as well, as Vitruvian Speaker's own Settings says it.
    static let alsoReadHere = "Also read here"

    /// Beeper's networks as one `chips` block titled Networks, for an app
    /// that draws chips: a chip a network, by name, on while it is read.
    /// A network Vitruvian Speaker reads itself is a dimmed chip that says so.
    /// Nil for an app without chips, with no network to show (the block
    /// needs one), with more than the block may carry, with two rows of
    /// one key, or with a key longer than a chip's value may be (a saved
    /// mute edited by hand): the app would refuse the page, so the
    /// switches stand in.
    static func beeperNetworkChips(_ status: Status, rows: [BeeperNetworkState]) -> UIBlock? {
        networkChips(.beeper, status, rows: rows)
    }

    /// The same for either app. A Courier network Vitruvian Speaker reads itself
    /// is a chip that reads it through Courier as well.
    static func networkChips(_ app: ChatApp, _ status: Status, rows: [BeeperNetworkState]) -> UIBlock? {
        guard status.offersChips, (1...UILimits.maxChoiceOptions).contains(rows.count),
              Set(rows.map(\.key)).count == rows.count,
              rows.allSatisfy({ $0.key.unicodeScalars.count <= UILimits.maxChoiceValueLength }) else { return nil }
        let monitor = status.config.effectiveChatMonitor
        return chips(Block.networks(app), title: UIText.plain(beeperNetworksTitle), options: rows.map { row in
            if readsAnywaySwitch(app, row, monitor) {
                let on = monitor.readsAnyway(app).contains(row.key)
                return UIChipOption(value: row.key, title: UIText.plain("\(row.name) · \(on ? alsoReadHere : beeperReadDirectly)"),
                                    on: on)
            }
            switch row.state {
            case .reading:
                return UIChipOption(value: row.key, title: UIText.plain(row.name), on: true)
            case .muted:
                return UIChipOption(value: row.key, title: UIText.plain(row.name), on: false)
            case .skipped:
                return UIChipOption(value: row.key, title: UIText.plain(row.name), on: false, enabled: false,
                                    reason: UIText.plain(beeperReadDirectly))
            }
        })
    }

    /// Saves a change of the `beeperNetworks` chips into `monitor`, for the
    /// island and Settings alike: `values` are the chips now on, `rows` the
    /// networks as they were drawn, with any Vitruvian Speaker now reads itself
    /// marked skipped. Every row whose chip
    /// is off is muted and every other read, except a network Vitruvian Speaker
    /// reads itself, whose saved mute is left as it is; a saved mute with
    /// no row is kept. True when the mutes changed.
    static func saveBeeperNetworkChips(_ values: [String], rows: [BeeperNetworkState],
                                       into monitor: inout ChatMonitorConfig) -> Bool {
        saveNetworkChips(.beeper, values, rows: rows, into: &monitor)
    }

    /// The same for either app. A Courier network Vitruvian Speaker reads
    /// itself (`readsAnywaySwitch`) is read through Courier as well while
    /// its chip is on, and left to Vitruvian Speaker's reader while it is off;
    /// it is never muted.
    static func saveNetworkChips(_ app: ChatApp, _ values: [String], rows: [BeeperNetworkState],
                                 into monitor: inout ChatMonitorConfig) -> Bool {
        let before = monitor
        for row in rows {
            if readsAnywaySwitch(app, row, before) {
                monitor.setReadAnyway(row.key, values.contains(row.key))
            } else if row.state != .skipped {
                monitor.setNetwork(row.key, of: app, reading: values.contains(row.key))
            }
        }
        return Set(monitor.mutedNetworks(for: app)) != Set(before.mutedNetworks(for: app))
            || Set(monitor.readsAnyway(app)) != Set(before.readsAnyway(app))
    }

    /// How much of a reply to speak: one picker for the island and
    /// Settings › General, so the two never drift.
    static func speakPicker(_ status: Status) -> [UIBlock] {
        picker(Block.speechLength, title: SettingsCatalog.Key.speechLength.label(),
               value: status.config.effectiveSpeechLength.rawValue,
               options: SettingsCatalog.speechLengthChoices.map { UIChoiceOption(value: $0.value, title: UIText.plain($0.label)) },
               choice: status.offersChoice)
    }

    /// How an agent's reply is worded and by which model, in one list (As
    /// written, then each rewording style once per model): one picker for
    /// the island and Settings › General. Both can take a Gemini key, so
    /// every row is listed.
    static func stylePicker(_ status: Status) -> [UIBlock] {
        picker(Block.announcementStyle, title: SettingsCatalog.Key.announcementStyle.label(),
               value: StyleChoice(config: status.config).value,
               options: SettingsCatalog.styleChoices().map { UIChoiceOption(value: $0.value, title: UIText.plain($0.label)) },
               choice: status.offersChoice)
    }

    /// The custom style's instruction, while Custom is chosen.
    static func customStyleBlocks(_ status: Status) -> [UIBlock] {
        guard SettingsCatalog.Key.customStylePrompt.shown(config: status.config) else { return [] }
        return [field(Block.customStylePrompt, title: UIText.plain(SettingsCatalog.Key.customStylePrompt.label()),
                      value: status.config.effectiveCustomStylePrompt, placeholder: UIText.plain(customStylePlaceholder))]
    }

    /// Local oMLX server URL and optional model id, while an oMLX style row is picked.
    static func omlxStyleBlocks(_ status: Status) -> [UIBlock] {
        var blocks: [UIBlock] = []
        if SettingsCatalog.Key.omlxURL.shown(config: status.config) {
            blocks.append(field(Block.omlxURL, title: UIText.plain(SettingsCatalog.Key.omlxURL.label()),
                                value: status.config.omlxURL ?? "",
                                placeholder: UIText.plain(SpeakerConfig.defaultOMLXURL)))
        }
        if SettingsCatalog.Key.omlxModel.shown(config: status.config) {
            blocks.append(field(Block.omlxModel, title: UIText.plain(SettingsCatalog.Key.omlxModel.label()),
                                value: status.config.omlxModel ?? "",
                                placeholder: "Auto-detect first chat model"))
        }
        return blocks
    }

    /// What speaks on this Mac.
    static func localEnginePicker(_ status: Status) -> [UIBlock] {
        let entry = SettingsCatalog(config: status.config).entry(.localEngine)
        var blocks = picker(Block.localEngine, title: entry.label,
                            value: status.config.effectiveLocalEngine.rawValue,
                            options: entry.choices.map { UIChoiceOption(value: $0.value, title: UIText.plain($0.label)) },
                            choice: status.offersChoice)
        if let note = entry.note { blocks.append(text(UIText.plain(note), style: .caption)) }
        return blocks
    }

    /// The AI voice: which voice, whether it is ready, and Prepare now. The
    /// same as the app's Settings.
    static func aiVoiceBlocks(_ status: Status) -> [UIBlock] {
        let entry = SettingsCatalog(config: status.config, aiVoices: AIVoiceOptions(saved: status.aiVoices)).entry(.aiVoice)
        var blocks = picker(Block.aiVoice, title: entry.label, value: status.config.effectiveAIVoice,
                            options: entry.choices.map { UIChoiceOption(value: $0.value, title: UIText.plain($0.label)) },
                            choice: status.offersChoice)
        let state = status.aiVoiceStatus ?? AIVoiceStatus(phase: .notInstalled)
        blocks.append(text(UIText.plain("Status: \(state.line)"), style: .caption))
        blocks.append(button(Block.prepareAIVoice, "Prepare now",
                             enabled: state.phase != .ready && state.phase != .preparing))
        if let help = entry.help { blocks.append(text(UIText.plain(help), style: .caption)) }
        let keep = SettingsCatalog(config: status.config, aiVoices: AIVoiceOptions(saved: status.aiVoices)).entry(.keepSpokenClips)
        blocks.append(toggle(Block.keepSpokenClips, UIText.plain(keep.label), isOn: status.config.effectiveKeepSpokenClips,
                             help: keep.help.map(UIText.plain)))
        return blocks
    }

    /// What speaks on the paired phone: the phone's own text-to-speech, or Gemini.
    static func phoneVoiceEngineBlocks(_ status: Status) -> [UIBlock] {
        let entry = SettingsCatalog(config: status.config, hasGeminiKey: status.chat.hasGeminiKey).entry(.phoneVoiceEngine)
        var blocks = picker(
            Block.phoneVoiceEngine,
            title: entry.label,
            value: status.config.effectivePhoneVoiceEngine.rawValue,
            options: entry.choices.map { UIChoiceOption(value: $0.value, title: UIText.plain($0.label)) },
            choice: status.offersChoice
        )
        if let help = entry.help {
            blocks.append(text(UIText.plain(help), style: .caption))
        }
        if let note = entry.note {
            blocks.append(text(UIText.plain(note), style: .caption))
        }
        return blocks
    }

    /// The Gemini voice, including cloned custom voices and any unknown active voice.
    static func geminiVoicePicker(_ status: Status) -> [UIBlock] {
        let current = status.config.effectiveGeminiVoice
        let options = SettingsCatalog.geminiVoiceChoices(for: status.config).map {
            UIChoiceOption(value: $0.value, title: UIText.plain($0.label))
        }
        return picker(Block.geminiVoice, title: SettingsCatalog.Key.geminiVoice.label(), value: current, options: options,
                      choice: status.offersChoice)
    }

    /// The Gemini API key, as Settings shows a token: the field, Save, and
    /// what is saved.
    static func geminiKeyBlocks(_ status: Status) -> [UIBlock] {
        let saved = status.chat.hasGeminiKey
        return UITree {
            field(Block.geminiApiKey, title: UIText.plain(geminiKeyTitle), value: "",
                  placeholder: saved ? "Paste a new key to replace it" : "Paste the key, then Save Key",
                  kind: .secret, help: help(geminiKeyHelp, true, status))
            button(Block.saveGeminiApiKey, UIText.plain(saveKeyButton), style: .prominent)
            if saved {
                row(nil, "Gemini API key saved", icon: "checkmark.circle.fill")
                button(Block.clearGeminiApiKey, "Clear Gemini Key")
            } else {
                row(nil, "No Gemini API key saved", icon: "exclamationmark.circle")
            }
            captionUnlessHelp(geminiKeyHelp, report: nil, status)
        }.blocks
    }

    /// Which Beeper messages are announced: one picker for the island and
    /// Settings › Chats.
    static func beeperAnnouncePicker(_ status: Status) -> [UIBlock] {
        announcePicker(.beeper, status)
    }

    /// The same for either app.
    static func announcePicker(_ app: ChatApp, _ status: Status) -> [UIBlock] {
        let key: SettingsCatalog.Key = app == .beeper ? .beeperAnnounce : .courierAnnounce
        return picker(Block.announce(app), title: key.label(), value: status.config.effectiveChatMonitor.announce(for: app).rawValue,
                      options: SettingsCatalog.chatAnnounceChoices.map {
                          UIChoiceOption(value: $0.value, title: UIText.plain($0.label))
                      },
                      choice: status.offersChoice)
    }

    /// Why the chat monitor, switched on, reads nothing: each problem, then
    /// where to fix it. Empty while every source is off. The extension is
    /// what reads chat, so there is no app to say is not running.
    public static func chatWarnings(_ status: Status) -> [String] {
        guard status.config.effectiveChatMonitor.anySourceEnabled else { return [] }
        return monitorProblemLines(status)
    }

    /// The setup problems, then what went wrong while the monitor ran, as
    /// the menu bar shows it. The running error is left out when it only
    /// repeats a setup problem.
    public static func monitorProblemLines(_ status: Status) -> [String] {
        var lines = monitorProblems(status).map(\.localizedDescription)
        if status.config.effectiveChatMonitor.anySourceEnabled, let error = status.chat.runtimeError,
           !lines.contains(where: { error.contains($0) }) {
            lines.append(error)
        }
        return lines
    }

    /// The chat warnings, then where to fix them: a button that opens
    /// Chats, for an app that can open Vitruvian Speaker's settings;
    /// otherwise where that is. An app that draws sections has no Section
    /// menu: Chats is on the one page.
    static func chatWarningBlocks(_ status: Status) -> [UIBlock] {
        let lines = chatWarnings(status)
        guard !lines.isEmpty else { return [] }
        return UITree {
            problemRows(lines)
            if status.opensSettings {
                button(Block.openChatSettings, UIText.plain(status.offersSections ? openSettingsButton : openChatSettingsButton))
            } else {
                text(UIText.plain(status.offersSections ? fixChatInSettingsOnOnePage : fixChatInSettings), style: .caption)
            }
        }.blocks
    }

    /// A warning row a line, with no id to tap.
    static func problemRows(_ lines: [String]) -> [UIBlock] {
        lines.map { row(nil, UIText.plain($0), icon: "exclamationmark.triangle.fill") }
    }

    /// The newest of the shared history, as the menu bar's Recent
    /// Broadcasts lists it. A tap on a row speaks it again (`Job.replay`),
    /// once Vitruvian Speaker can: installed, and not quiet for the other one.
    static func recentBroadcastBlocks(_ status: Status) -> [UIBlock] {
        let replays = status.installed
        return UITree {
            heading("Recent Broadcasts")
            if status.recentBroadcasts.isEmpty {
                text(UIText.plain(noRecentBroadcasts), style: .secondary)
            } else {
                for item in status.recentBroadcasts.prefix(maxRecentBroadcasts) {
                    row(replays ? Block.replayBroadcast(item.id) : nil, UIText.plain(item.text),
                        subtitle: UIText.plain(broadcastLine(item)), icon: "text.bubble",
                        trailing: replays ? UIText.plain(replayMark) : nil)
                }
                if replays { text(UIText.plain(replayHint), style: .caption) }
            }
            if status.hasSpokenClip {
                button(Block.soundedWrong, UIText.plain(soundedWrongButton))
                text(UIText.plain(soundedWrongHint), style: .caption)
            }
        }.blocks
    }

    /// The trailing mark on a row that replays.
    public static let replayMark = "↻"
    public static let replayHint = "Tap one to hear it again."
    /// A tap on a row whose broadcast has since left the history.
    public static let replayGone = "That announcement is no longer in the history"

    /// "Say · Kitchen + This Mac · 14 Oct 2026 at 9:41": who, where, when.
    public static func broadcastLine(_ item: BroadcastLogItem) -> String {
        [item.source, item.targetName, item.timestamp.formatted(date: .abbreviated, time: .shortened)]
            .filter { !$0.isEmpty }
            .joined(separator: " · ")
    }

    public static func busyLine(_ job: Job) -> String {
        switch job {
        case .say: return "Speaking…"
        case .replay: return "Speaking it again…"
        case .volume: return "Reading the volume…"
        case .setVolume(let level): return "Setting the volume to \(level) %…"
        case .mute: return "Muting…"
        case .unmute: return "Unmuting…"
        case .signIn: return "Finish signing in in your browser…"
        case .app(.signOut): return "Signing out…"
        case .app(.discover(save: false, _)): return "Listing your homes…"
        case .app(.discover(save: true, _)): return "Finding speakers…"
        case .app(.loginItem(.status)): return "Reading Open at Login…"
        case .app(.loginItem): return "Changing Open at Login…"
        case .app(.testMediaPause): return "Pausing what this Mac plays for 3 seconds…"
        }
    }

    public static func speakerRows(_ speakers: [(key: String, device: SpeakerDevice)], chosen: String) -> [UIListRow] {
        speakers.prefix(maxSpeakerRows).map { entry in
            UIListRow(id: Block.rowId(entry.key), title: UIText.plain(entry.device.displayLine),
                      icon: entry.device.isWholeHome ? "house" : "hifispeaker",
                      trailing: entry.key == chosen ? "✓" : nil)
        }
    }

    // MARK: - The settings panel

    // The captions that explain one control each. For an app that draws
    // every section on one page they are that control's help; otherwise
    // the caption under it, as before.
    /// "Announce at a set volume", while it is on.
    public static let announceVolumeHelp =
        "The speaker goes back to its own volume when the announcement ends, unless someone changes it in the meantime."
    /// "Pause media while announcing": what the switch does.
    public static let pauseMediaHelp =
        "Pauses what this Mac is playing while an announcement plays, then resumes it. Works with Chrome, Brave, Edge, Arc, Vivaldi, Safari, Music, Spotify and QuickTime; browsers need Allow JavaScript from Apple Events. Test pauses it for 3 seconds."
    /// Under Pause media's Test button, for an app without sections.
    public static let pauseMediaCaption =
        "Test pauses what this Mac is playing for 3 seconds, then resumes it. Works with Chrome, Brave, Edge, Arc, Vivaldi, Safari, Music, Spotify and QuickTime; browsers need Allow JavaScript from Apple Events."
    /// Under Sign In, signed out with no OAuth client, for an app that draws
    /// every section on one page: Google Cloud is further down the page.
    public static let signInNeedsCloudBelow =
        "Sign In needs a Google Cloud project of your own (Home API enabled) — a few minutes, once. Set it up under Google Cloud below."
    /// "Enable Quiet Hours".
    public static let quietHoursHelp = "Automated announcements are held during quiet hours. What you type yourself still plays."
    /// Settings › Chats' Slack token field.
    public static let slackTokenHelp =
        "Create a Slack app with the search:read user scope and paste its user token. The token is stored only on this Mac."

    /// The settings page. An app that draws sections gets every section at
    /// once, each under a heading that starts it, and no Section picker;
    /// any other gets the picker and the section picked.
    public static func settings(_ status: Status) -> UITree {
        UITree {
            if !status.offersSections {
                picker(Block.section, title: "Section", value: status.section.rawValue,
                       options: Section.allCases.map { UIChoiceOption(value: $0.rawValue, title: UIText.plain($0.title)) },
                       choice: status.offersChoice)
            }
            configProblemBlocks(status)
            if let busy = status.setupBusy { text(UIText.plain(busyLine(busy)), style: .caption) }
            if let notice = status.setupNotice { text(UIText.plain(notice), style: .caption) }
            if status.offersSections {
                for section in Section.allCases {
                    heading(UIText.plain(section.title), section: true)
                    blocks(of: section, status)
                }
            } else {
                blocks(of: status.section, status)
            }
        }
    }

    static func blocks(of section: Section, _ status: Status) -> [UIBlock] {
        switch section {
        case .general: return general(status)
        case .speakers: return speakers(status)
        case .monitor: return monitor(status)
        case .agents: return agents(status)
        case .googleCloud: return googleCloud(status)
        }
    }

    /// A `choice` where the app draws one, else a list whose picked row
    /// carries a tick. Both answer with the option's `Block.rowId`, which
    /// is the value itself for any value the protocol takes as a name: the
    /// choice as `PanelEvent.text`, the list as `PanelEvent.row`. Read it
    /// back with `Block.rowValue`.
    public static func picker(_ id: String, title: String, value: String, options: [UIChoiceOption], choice offersChoice: Bool) -> [UIBlock] {
        if offersChoice {
            // A value that is no option's is drawn as written, as before;
            // one too long for the protocol is left empty, not refused.
            let shown: String
            if options.contains(where: { $0.value == value }) {
                shown = Block.rowId(value)
            } else {
                shown = value.unicodeScalars.count <= UILimits.maxChoiceValueLength ? value : ""
            }
            return [choice(id, title: UIText.plain(title), value: shown, options: options.prefix(UILimits.maxChoiceOptions).map {
                UIChoiceOption(value: Block.rowId($0.value), title: $0.title)
            })]
        }
        return [
            text(UIText.plain(title), style: .secondary),
            list(id, options.prefix(UILimits.maxListRows).map {
                UIListRow(id: Block.rowId($0.value), title: $0.title, trailing: $0.value == value ? "✓" : nil)
            }),
        ]
    }

    static func general(_ status: Status) -> [UIBlock] {
        let config = status.config
        let canRun = status.installed && status.setupBusy == nil
        return UITree {
            doorCardBlocks(status)
            doorReportBlocks(status)
            whichBlocks(status)
            heading("Google Home Account")
            if status.account.isSignedIn {
                row(nil, UIText.plain(status.account.email ?? "Connected"), subtitle: "Signed in", icon: "checkmark.circle.fill")
                button(Block.signOut, "Sign Out", enabled: canRun)
                text("Sign Out also signs out of Google Chat and stops the Chat monitor.", style: .caption)
            } else {
                row(nil, "Not signed in", icon: "exclamationmark.triangle.fill")
                button(Block.signIn, "Sign In…", style: .prominent, enabled: canRun)
                if !status.account.hasOAuthClient {
                    // With every section on one page Google Cloud is
                    // further down: there is no section for Set up… to open.
                    if status.offersSections {
                        text(UIText.plain(signInNeedsCloudBelow), style: .caption)
                    } else {
                        text("Sign In needs a Google Cloud project of your own (Home API enabled) — a few minutes, once.", style: .caption)
                        button(Block.openGoogleCloud, "Set up…")
                    }
                }
                if status.account.hasAntigravityTokens {
                    button(Block.importAntigravity, "Import Antigravity login")
                    text("Reuses the Google Home sign-in from the Antigravity connector on this Mac.", style: .caption)
                }
            }

            heading("Broadcast Controls")
            toggle(Block.broadcasting, UIText.plain(SettingsCatalog.Key.enabled.label()), isOn: config.enabled)
            text(UIText.plain(DoorWords.runsWithVitruvian), style: .caption)
            speakPicker(status)
            // The style rewords coding agents' replies only: with every
            // agent off there is nothing for it to word.
            if SettingsCatalog.Key.announcementStyle.shown(config: config) {
                stylePicker(status)
                customStyleBlocks(status)
                omlxStyleBlocks(status)
                // A Gemini row's key, here unless Speakers › This Mac shows
                // it (one place at a time: every section can be on one page).
                if config.showsStyleGeminiKey {
                    geminiKeyBlocks(status)
                }
                captionUnlessHelp(config.effectiveAnnouncementStyle == .verbatim ? styleHelp : styleModelHelp,
                                  report: nil, status)
            }
            // Each switch's caption is its help for an app that draws help;
            // a report of what happened stays a caption. Announce volume's
            // only while it is on, as its caption was; Pause media's, which
            // says what the switch does, always. The set volume is the Home
            // speaker's, so it shows only while they speak.
            if config.showsHomeControls {
                toggle(Block.announceVolume, UIText.plain(SettingsCatalog.Key.announceVolumeEnabled.label()),
                       isOn: config.effectiveAnnounceVolumeEnabled,
                       help: help(announceVolumeHelp, config.effectiveAnnounceVolumeEnabled, status))
                if SettingsCatalog.Key.announceVolume.shown(config: config) {
                    field(Block.announceLevel, title: UIText.plain(SettingsCatalog.Key.announceVolume.label()),
                          value: String(config.effectiveAnnounceVolume),
                          kind: .number)
                    captionUnlessHelp(announceVolumeHelp, report: status.volumeRestoreReport, status)
                }
            }
            toggle(Block.pauseMedia, UIText.plain(SettingsCatalog.Key.pauseMedia.label()), isOn: config.effectivePauseMedia,
                   help: help(pauseMediaHelp, true, status))
            if SettingsCatalog.Key.pauseMediaExtraSeconds.shown(config: config) {
                field(Block.pauseExtra, title: UIText.plain(SettingsCatalog.Key.pauseMediaExtraSeconds.label()),
                      value: String(Int(config.effectivePauseMediaExtraSeconds)),
                      kind: .number)
                button(Block.testMediaPause, status.setupBusy == .app(.testMediaPause) ? "Paused…" : "Test", enabled: canRun)
                captionUnlessHelp(pauseMediaCaption, report: status.mediaPauseReport, status)
            }

            heading("Quiet Hours")
            toggle(Block.quiet, UIText.plain(SettingsCatalog.Key.quietHoursEnabled.label()),
                   isOn: config.quietHoursEnabled ?? false, help: help(quietHoursHelp, true, status))
            if SettingsCatalog.Key.quietHoursStart.shown(config: config) {
                quietHourBlocks(status)
            }
            captionUnlessHelp(quietHoursHelp, report: nil, status)

            heading("Snooze")
            let defaultMinutes = config.effectiveSnoozeDefaultMinutes
            let showCustomDefault = status.customDefaultSnoozeOpen || !SpeakerConfig.snoozePresets.contains(defaultMinutes)
            picker(Block.snoozeDefaultLength, title: SettingsCatalog.Key.snoozeDefaultMinutes.label(),
                   value: showCustomDefault ? "custom" : "\(defaultMinutes)",
                   options: snoozeOptions(custom: true), choice: status.offersChoice)
            if showCustomDefault {
                field(Block.snoozeDefaultCustom, title: "Custom snooze minutes (1-240)",
                      value: "\(defaultMinutes)", kind: .number)
            }
            toggle(Block.snoozeQueue, UIText.plain(SettingsCatalog.Key.snoozeQueue.label()),
                   isOn: config.effectiveSnoozeQueue)
        }.blocks
    }

    static func snoozeOptions(custom: Bool) -> [UIChoiceOption] {
        var options = SpeakerConfig.snoozePresets.map {
            UIChoiceOption(value: "\($0)", title: UIText.plain("\($0) min"))
        }
        if custom {
            options.append(UIChoiceOption(value: "custom", title: UIText.plain("Custom…")))
        }
        return options
    }

    /// `caption` as a control's help, for an app that draws help (it draws
    /// sections), while `shown`; nil otherwise.
    static func help(_ caption: String, _ shown: Bool, _ status: Status) -> UIText? {
        status.offersSections && shown ? UIText.plain(caption) : nil
    }

    /// The caption under a control: the report of what it last did, when
    /// there is one; else `caption`, unless the control carries it as help.
    static func captionUnlessHelp(_ caption: String, report: String?, _ status: Status) -> [UIBlock] {
        if let report { return [text(UIText.plain(report), style: .caption)] }
        return status.offersSections ? [] : [text(UIText.plain(caption), style: .caption)]
    }

    static func speakers(_ status: Status) -> [UIBlock] {
        let config = status.config
        let homes = status.homes ?? []
        return UITree {
            heading("Where to speak")
            toggle(Block.speakHome, UIText.plain(SettingsCatalog.Key.speakHome.label()), isOn: config.effectiveSpeakHome)
            if config.effectiveSpeakHome {
                // Casting needs the Gemini engine: offered once it is picked.
                if SettingsCatalog.Key.homeCastVoice.shown(config: config) {
                    toggle(Block.homeCastVoice, UIText.plain(SettingsCatalog.Key.homeCastVoice.label()),
                           isOn: config.effectiveHomeCastVoice,
                           help: help(homeCastVoiceHelp, true, status))
                    captionUnlessHelp(homeCastVoiceHelp, report: nil, status)
                }
                if !config.targets.isEmpty {
                    picker(Block.speakers, title: SettingsCatalog.Key.defaultTarget.label(),
                           value: config.defaultDevice == nil ? "" : Block.rowId(config.defaultTarget),
                           options: speakerOptions(status), choice: status.offersChoice)
                }
            }
            toggle(Block.speakLocal, UIText.plain(SettingsCatalog.Key.speakLocal.label()), isOn: config.effectiveSpeakLocal)
            toggle(Block.speakPhone, UIText.plain(SettingsCatalog.Key.speakPhone.label()), isOn: config.effectiveSpeakPhone)
            if SettingsCatalog.Key.localEngine.shown(config: config) {
                localEnginePicker(status)
                if SettingsCatalog.Key.aiVoice.shown(config: config) {
                    aiVoiceBlocks(status)
                }
            }
            if SettingsCatalog.Key.geminiVoice.shown(config: config) {
                geminiVoicePicker(status)
                geminiKeyBlocks(status)
            }
            if SettingsCatalog.Key.localVoice.shown(config: config) {
                // The Mac voice always: with Gemini it is what speaks when
                // Gemini cannot.
                picker(Block.voice, title: SettingsCatalog.Key.localVoice.label(config: config),
                       value: config.effectiveLocalVoice, options: voiceOptions(status), choice: status.offersChoice)
                button(Block.previewVoice, status.previewing ? "Speaking…" : "Preview", enabled: !status.previewing)
            }
            if SettingsCatalog.Key.phoneVoiceEngine.shown(config: config) {
                phoneVoiceEngineBlocks(status)
                toggle(Block.phonePauseMedia, UIText.plain(SettingsCatalog.Key.phonePauseMedia.label()),
                       isOn: config.effectivePhonePauseMedia)
                toggle(Block.phoneHeadphonesOnly, UIText.plain(SettingsCatalog.Key.phoneHeadphonesOnly.label()),
                       isOn: config.effectivePhoneHeadphonesOnly)
            }
            let footer = outputsFooter(config)
            if !footer.isEmpty { text(UIText.plain(footer), style: .caption) }

            // When Home speakers are enabled, show discovery and target management.
            // When Home speakers are off, hide them completely.
            if config.effectiveSpeakHome {
                heading("Discovery")
                if homes.count > 1 {
                    picker(Block.home, title: "Home", value: status.selectedHomeId ?? config.structureId,
                           options: homes.map { UIChoiceOption(value: $0.id, title: UIText.plain($0.name)) },
                           choice: status.offersChoice)
                } else if let name = config.structureName ?? homes.first?.name {
                    row(nil, UIText.plain(name), subtitle: "Home", icon: "house")
                }
                button(Block.discover, config.hasSpeakers ? "Refresh from Google Home" : "Find Speakers", style: .prominent,
                       enabled: status.installed && status.account.isSignedIn && status.setupBusy == nil)
                text(status.account.isSignedIn
                     ? "Lists every speaker and display in your home that can play announcements."
                     : "Sign in under General first.", style: .caption)

                heading("Speakers & Displays")
                if config.targets.isEmpty {
                    text("No speakers yet.", style: .secondary)
                } else {
                    list(Block.targets, targetRows(config, removing: status.removingSpeakers))
                    button(Block.editSpeakers, status.removingSpeakers ? "Done" : "Remove Speakers…")
                    text(status.removingSpeakers
                         ? "Tap a speaker to remove it. Refresh from Google Home brings back any still in the home."
                         : "Tap a speaker to make it the default. Aliases that point at the same device appear once in the menu bar picker.",
                         style: .caption)
                }
            }
        }.blocks
    }

    /// What the chat monitor does with messages, and where they go.
    public static func monitorPrivacyLine(_ config: SpeakerConfig) -> String {
        "Vitruvian Speaker reads new messages in the background while Slack, Google Chat, Beeper or Courier is on, "
            + "and announces them on your speakers. " + config.chatMessagesSentTo
    }

    /// Where the token comes from, and what is skipped.
    public static let beeperHelp = "In Beeper Desktop: Settings › Integrations, turn on the Desktop API, then + next to Approved connections. "
        + "Beeper Desktop must be running; Vitruvian Speaker only talks to it on this Mac. "
        + "Slack and Google Chat chats in Beeper are skipped while their own switches above are on."

    /// Where Courier's token comes from, what it does with Beeper on as
    /// well, and how it shares Slack: Vitruvian Speaker's own Settings' words, in
    /// two captions, since the app cuts a caption at four lines. Two, not
    /// one a sentence: a page may carry 200 blocks, and every network can
    /// be a switch of its own.
    public static let courierHelpLines = [
        "In Courier: Settings › Integrations › New connection…, then paste the token here. "
            + "Courier must be running; Vitruvian Speaker only talks to it on this Mac. "
            + "With Beeper on as well, a message that comes through both is read out once.",
        "Courier can't say which Slack workspace is which, so while the Slack switch above is on, Courier's Slack is left to it. "
            + "To hear another workspace through Courier, switch its Slack on here; messages from the workspace above may then be read twice.",
    ]
    /// The same, as one text.
    public static let courierHelp = courierHelpLines.joined(separator: " ")

    /// Why a source that is on cannot run, by the rules the chat monitor
    /// starts by. Nothing while every source is off.
    public static func monitorProblems(_ status: Status) -> [ChatMonitorError] {
        let monitor = status.config.effectiveChatMonitor
        guard monitor.anySourceEnabled else { return [] }
        return ChatMonitorService.setupProblems(config: monitor, hasSlackToken: status.chat.hasSlackToken,
                                                hasChatScopes: status.chat.hasChatAccess, gwsInstalled: status.chat.gwsPath != nil,
                                                hasBeeperToken: status.chat.hasBeeperToken,
                                                hasCourierToken: status.chat.hasCourierToken)
    }

    /// Chats, as Vitruvian Speaker's tab of that name: what reads the
    /// messages, the two sources and their credentials, and the options.
    /// The Slack token field is always empty: a token goes in, and only
    /// whether one is saved comes back out.
    static func monitor(_ status: Status) -> [UIBlock] {
        let monitor = status.config.effectiveChatMonitor
        let chat = status.chat
        let canRun = status.installed && status.setupBusy == nil
        return UITree {
            heading("Background Monitoring")
            if chat.ownerRunning {
                row(nil, "Vitruvian Speaker is running", icon: "bolt.fill")
            } else {
                row(nil, "Vitruvian Speaker is not running", icon: "moon.fill")
            }
            text(UIText.plain(monitorPrivacyLine(status.config)), style: .caption)
            if !chat.ownerRunning && monitor.anySourceEnabled {
                text(UIText.plain(notReadingLine(status.door.role)), style: .caption)
            }
            monitorRunBlocks(status)
            problemRows(monitorProblemLines(status))

            heading("Slack")
            toggle(Block.slackEnabled, UIText.plain(SettingsCatalog.Key.slackEnabled.label()), isOn: monitor.slackEnabled)
            if monitor.slackEnabled {
                field(Block.slackToken, title: UIText.plain(slackTokenTitle), value: "",
                      placeholder: chat.hasSlackToken ? "Paste a new token to replace it" : "Paste the token, then Save Token",
                      kind: .secret, help: help(slackTokenHelp, true, status))
                button(Block.saveSlackToken, UIText.plain(saveTokenButton), style: .prominent)
                if chat.hasSlackToken {
                    row(nil, "Slack token saved", icon: "checkmark.circle.fill")
                    button(Block.clearSlackToken, "Clear Slack Token")
                } else {
                    row(nil, "No Slack token saved", icon: "exclamationmark.circle")
                }
                captionUnlessHelp(slackTokenHelp, report: nil, status)
            }

            heading("Google Chat")
            toggle(Block.googleChatEnabled, UIText.plain(SettingsCatalog.Key.googleChatEnabled.label()), isOn: monitor.googleChatEnabled)
            if monitor.googleChatEnabled {
                picker(Block.chatSource, title: SettingsCatalog.Key.googleChatSource.label(), value: monitor.googleChatSource.rawValue,
                       options: SettingsCatalog.googleChatSourceChoices.map {
                           UIChoiceOption(value: $0.value, title: UIText.plain($0.label))
                       },
                       choice: status.offersChoice)
                if monitor.googleChatSource != .gws {
                    if chat.hasChatAccess {
                        row(nil, "Chat access granted", icon: "checkmark.circle.fill")
                        button(Block.disconnectChat, "Disconnect", enabled: canRun)
                    } else {
                        text("Google grants Chat access separately from Home — a second sign-in.", style: .caption)
                        button(Block.grantChat, "Grant…", enabled: canRun)
                    }
                }
                if monitor.googleChatSource != .api {
                    if let path = chat.gwsPath {
                        row(nil, "gws is installed", subtitle: UIText.plain(path), icon: "checkmark.circle.fill")
                        text("gws must be signed in: run gws auth login in Terminal.", style: .caption)
                        field(Block.gwsAccount, title: UIText.plain(SettingsCatalog.Key.gwsAccount.label()), value: monitor.gwsAccount)
                    } else {
                        text("gws is not installed. Install the Google Workspace CLI and run gws auth login to use it.", style: .caption)
                    }
                }
                text("Automatic uses the API when its permission is granted, otherwise gws if installed. “Skip messages I sent” needs your Google user id, which only an API sign-in provides.",
                     style: .caption)
            }

            heading("Beeper")
            toggle(Block.beeperEnabled, UIText.plain(SettingsCatalog.Key.beeperEnabled.label()), isOn: monitor.beeperEnabled)
            if monitor.beeperEnabled {
                beeperAnnouncePicker(status)
                beeperNetworkBlocks(status)
                field(Block.beeperToken, title: UIText.plain(beeperTokenTitle), value: "",
                      placeholder: chat.hasBeeperToken ? "Paste a new token to replace it" : "Paste the token, then Save Token",
                      kind: .secret, help: help(beeperHelp, true, status))
                button(Block.saveBeeperToken, UIText.plain(saveTokenButton), style: .prominent)
                if chat.hasBeeperToken {
                    row(nil, "Beeper token saved", icon: "checkmark.circle.fill")
                    button(Block.clearBeeperToken, "Clear Beeper Token")
                } else {
                    row(nil, "No Beeper token saved", icon: "exclamationmark.circle")
                }
                field(Block.beeperAddress, title: UIText.plain(SettingsCatalog.Key.beeperAddress.label()),
                      value: monitor.beeperAddress, placeholder: UIText.plain(ChatApp.beeper.defaultBaseURL.absoluteString))
                captionUnlessHelp(beeperHelp, report: nil, status)
            }

            courierSettings(status)

            heading("Options")
            toggle(Block.muteOwnMessages, UIText.plain(SettingsCatalog.Key.muteOwnMessages.label()), isOn: monitor.muteOwnMessages)
            field(Block.pollInterval, title: UIText.plain(SettingsCatalog.Key.pollIntervalSeconds.label()),
                  value: String(monitor.clampedPollInterval), kind: .number)
        }.blocks
    }

    /// Settings › Chats' Courier, as Vitruvian Speaker's own Settings has it: its
    /// switch, which stays off until a token is saved; while it is on, its
    /// Announce choice and its networks; its token while it is on or none
    /// is saved; and where the token comes from.
    static func courierSettings(_ status: Status) -> [UIBlock] {
        let monitor = status.config.effectiveChatMonitor
        let hasToken = status.chat.hasCourierToken
        let needsTokenFirst = !hasToken && !monitor.courierEnabled
        return UITree {
            heading("Courier")
            toggle(Block.courierEnabled, UIText.plain(SettingsCatalog.Key.courierEnabled.label()),
                   isOn: monitor.courierEnabled, enabled: !needsTokenFirst,
                   help: help(courierTokenFirst, needsTokenFirst, status))
            if monitor.courierEnabled {
                announcePicker(.courier, status)
                networkBlocks(.courier, status)
            }
            if monitor.courierEnabled || needsTokenFirst {
                field(Block.courierToken, title: UIText.plain(beeperTokenTitle), value: "",
                      placeholder: hasToken ? "Paste a new token to replace it" : "Paste the token, then Save Token",
                      kind: .secret, help: help(courierHelp, true, status))
                button(Block.saveCourierToken, UIText.plain(saveTokenButton), style: .prominent)
                if hasToken {
                    row(nil, "Courier token saved", icon: "checkmark.circle.fill")
                    button(Block.clearCourierToken, "Clear Courier Token")
                } else {
                    row(nil, "No Courier token saved", icon: "exclamationmark.circle")
                }
                if monitor.courierEnabled {
                    field(Block.courierAddress, title: UIText.plain(SettingsCatalog.Key.courierAddress.label()),
                          value: monitor.courierAddress, placeholder: UIText.plain(ChatApp.courier.defaultBaseURL.absoluteString))
                }
                if needsTokenFirst { captionUnlessHelp(courierTokenFirst, report: nil, status) }
                if !status.offersSections {
                    for line in courierHelpLines { text(UIText.plain(line), style: .caption) }
                }
            }
        }.blocks
    }

    /// The monitor itself, as the app's Settings shows it: Running or
    /// Stopped, Start or Stop while Vitruvian Speaker runs and a source is on, and
    /// while it runs, when it last polled, who Slack says we are, how
    /// Google Chat is read and which Beeper networks are read.
    static func monitorRunBlocks(_ status: Status) -> [UIBlock] {
        let chat = status.chat
        let running = chat.monitorRunning
        return UITree {
            row(nil, running ? "Chat monitor running" : "Chat monitor stopped",
                icon: running ? "dot.radiowaves.left.and.right" : "pause.circle")
            if chat.ownerRunning && status.config.effectiveChatMonitor.anySourceEnabled {
                if running {
                    button(Block.stopChatMonitor, "Stop")
                } else {
                    button(Block.startChatMonitor, "Start", style: .prominent)
                }
            }
            if running, let monitor = chat.monitor {
                if let polled = monitor.lastPollDate {
                    text(UIText.plain(polledLine(polled)), style: .caption)
                }
                if let who = monitor.slackIdentity, !who.isEmpty {
                    row(nil, UIText.plain("Signed in as \(who)"), subtitle: "Slack", icon: "person.crop.circle")
                }
                if let via = monitor.activeGoogleChatBackend, !via.isEmpty {
                    text(UIText.plain(readingViaLine(via)), style: .caption)
                }
                for app in ChatApp.allCases {
                    let networks = monitor.networks(for: app)
                    if let line = ChatMonitorService.readingLine(app, networks: networks.reading, skipped: networks.skipped) {
                        text(UIText.plain(line), style: .caption)
                    }
                }
            }
        }.blocks
    }

    /// "Polled at 9:41 AM".
    public static func polledLine(_ date: Date) -> String {
        "Polled at \(date.formatted(date: .omitted, time: .shortened))"
    }

    /// "Currently reading via the Google API", in the app's words.
    public static func readingViaLine(_ backend: String) -> String {
        let name: String
        switch backend {
        case "api": name = "the Google API"
        case "gws": name = "gws"
        default: name = backend
        }
        return "Currently reading via \(name)"
    }

    /// Under the agents' switches in Settings.
    public static let agentSwitchesHelp =
        "Each agent's announcements, under Enable Voice Broadcasting. Off, the hook or instruction stays as it is and nothing is spoken."

    /// What a hook says when it is there but Vitruvian Speaker, which it runs, is not.
    public static let hookWithoutVitruvianSpeaker = "Points at Vitruvian Speaker, which isn't installed — it can't speak"

    /// AI Agents, as Vitruvian Speaker's tab of that name: each coding agent's
    /// hook or instruction, and the 1.x launch agent to clean up. Reading
    /// state, removing and the instruction need no Vitruvian Speaker; installing
    /// a hook does, since a hook runs it.
    static func agents(_ status: Status) -> [UIBlock] {
        UITree {
            heading("Announcements")
            for agent in CodingAgent.allCases {
                toggle(Block.agentEnabled(agent), UIText.plain(SettingsCatalog.Key.forAgent(agent).label()),
                       isOn: status.config.announces(agent))
            }
            text(UIText.plain(agentSwitchesHelp), style: .caption)
            picker(Block.announceSource, title: SettingsCatalog.Key.announceSource.label(),
                   value: status.config.effectiveAnnounceSource.rawValue,
                   options: SettingsCatalog.announceSourceChoices.map { UIChoiceOption(value: $0.value, title: UIText.plain($0.label)) },
                   choice: status.offersChoice)
            text(UIText.plain(SourceLabel.settingHelp), style: .caption)
            for agent in status.agents.statuses {
                agentBlocks(agent, status)
            }
            if status.agents.legacyLaunchAgent {
                heading("Cleanup")
                row(nil, "Legacy chat-monitor launch agent", subtitle: "Installed by Vitruvian Speaker 1.x. Chat monitoring now runs inside the app.",
                    icon: "trash")
                button(Block.removeLegacyAgent, "Remove")
            }
        }.blocks
    }

    static func agentBlocks(_ st: AgentIntegration.AgentStatus, _ status: Status) -> [UIBlock] {
        let name = st.agent.displayName
        let file = st.agent.instructionFileName
        return UITree {
            heading(UIText.plain(name))
            switch st.section {
            case .notInstalled:
                row(nil, UIText.plain("\(name) \(st.agent.hookKind)"), subtitle: "Not installed on this Mac. Nothing to do here.", icon: "minus.circle")
            case .instructionDriven:
                if st.configuredByInstruction {
                    row(nil, UIText.plain("\(name) announcements"), subtitle: "Configured", icon: "checkmark.circle.fill")
                    text(UIText.plain("\(file) tells \(name) to speak each reply through Vitruvian Speaker's speaker settings."), style: .caption)
                } else {
                    row(nil, UIText.plain("\(name) announcements"), subtitle: "Not set up", icon: "exclamationmark.circle")
                    button(Block.agent(.addInstruction, st.agent), "Add Instruction", style: .prominent)
                    text(UIText.plain("Adds one line to \(file) asking \(name) to speak each reply."),
                         style: .caption)
                }
            case .hook:
                hookBlocks(st, status)
            }
            text(UIText.plain(st.agent.hookFootnote), style: .caption)
        }.blocks
    }

    /// An agent Vitruvian Speaker hooks: the "spoken twice" warning, the hook's
    /// state and what it runs. A hook left behind by a Vitruvian Speaker that is
    /// gone says so and offers Remove, never an update it cannot make.
    static func hookBlocks(_ st: AgentIntegration.AgentStatus, _ status: Status) -> [UIBlock] {
        let name = st.agent.displayName
        let title = UIText.plain("\(name) \(st.agent.hookKind)")
        let quiet = status.door.role.isQuiet
        return UITree {
            if let warning = st.speaksTwiceWarning {
                row(nil, UIText.plain(warning), icon: "exclamationmark.triangle.fill")
                button(Block.agent(.disableRival, st.agent), "Turn it off")
            }
            if let warning = st.disabledWarning {
                row(nil, UIText.plain(warning), icon: "exclamationmark.triangle.fill")
            }
            switch st.hook {
            case .installed where st.awaitingApprovalInAgent:
                row(nil, title, subtitle: "Installed, waiting for you to trust it in \(name)", icon: "exclamationmark.circle")
                button(Block.agent(.removeHook, st.agent), "Remove")
            case .installed:
                row(nil, title, subtitle: "Installed", icon: "checkmark.circle.fill")
                button(Block.agent(.removeHook, st.agent), "Remove")
            case .stale where !status.installed:
                row(nil, title, subtitle: UIText.plain(hookWithoutVitruvianSpeaker), icon: "exclamationmark.triangle.fill")
                button(Block.agent(.removeHook, st.agent), "Remove", enabled: true)
            case .stale where quiet:
                row(nil, title, subtitle: "Installed on the Vitruvian Speaker app", icon: "checkmark.circle")
            case .stale:
                row(nil, title, subtitle: "Needs update", icon: "arrow.triangle.2.circlepath")
                button(Block.agent(.installHook, st.agent), "Update Hook", style: .prominent)
            case .notInstalled:
                row(nil, title, subtitle: "Not installed", icon: "circle")
                if !quiet {
                    button(Block.agent(.installHook, st.agent), "Install Hook", style: .prominent, enabled: status.installed)
                }
                if !status.installed { text("Install Vitruvian Speaker first: the hook runs it.", style: .caption) }
            }
            text("Speaks a one-sentence summary of each reply when a turn finishes.", style: .caption)
            if status.installed, let command = status.agents.hookCommands[st.agent] {
                text(UIText.plain(command), style: .caption)
            }
            if st.agent == .claudeCode && st.usingSettingsFallback {
                text("Installed in ~/.claude/settings.json because the claude CLI was not found (skill and plugin bin require the claude CLI).", style: .caption)
            }
            if st.configuredByInstruction {
                text(UIText.plain(st.hook == .installed
                                  ? "Your \(st.agent.instructionFileName) also tells \(name) to broadcast on its own. With the hook installed, remove that instruction to avoid hearing replies twice."
                                  : "Already announcing: your \(st.agent.instructionFileName) tells \(name) to broadcast on its own. The hook is optional — it makes that deterministic and needs no model cooperation."),
                     style: .caption)
            }
        }.blocks
    }

    public static let cloudConsole = "https://console.cloud.google.com/apis/credentials"

    /// Google Cloud, as Vitruvian Speaker's tab of that name: the five steps to
    /// a project of one's own, the client pasted in and saved with one
    /// button, and where the files are. The secret field is always drawn
    /// empty; what is typed there is held until Save.
    static func googleCloud(_ status: Status) -> [UIBlock] {
        let account = status.account
        let canSave = !status.draftClientId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let secretHint: UIText
        if status.draftClientSecretTyped {
            secretHint = "Typed — press Save to keep it"
        } else if account.hasCustomOAuthClientSecret {
            secretHint = "Saved — type a new one to replace it"
        } else {
            secretHint = "Paste the client secret"
        }
        return UITree {
            heading("Your Google Cloud project")
            row(nil, "1 · Create or pick a project", subtitle: "console.cloud.google.com — use the Google account that owns your home.")
            row(nil, "2 · Enable the Home API",
                subtitle: "APIs & Services › Library › “Home API”. Also enable the Google Chat API if you want chat announcements.")
            row(nil, "3 · Configure the consent screen, then Publish",
                subtitle: "Google Auth Platform › Audience › External. Leave it on Testing and Google expires your login every 7 days.")
            row(nil, "4 · Create an OAuth client",
                subtitle: "Desktop app: nothing else to enter. Web application: add every callback below to Authorised redirect URIs.")
            text(UIText.plain(GoogleAuth.allRedirectURIs.joined(separator: "\n")), style: .caption)
            link("Open Google Cloud Console", url: cloudConsole)
            text(account.hasBundledOAuthClient
                 ? "This build also ships with a shared OAuth client. Fill in your own below to use your project instead; yours always wins."
                 : "One-time setup. Your client ID and secret never leave this Mac.", style: .caption)

            heading("Step 5 · Paste the client here")
            field(Block.oauthClientId, title: "Client ID", value: status.draftClientId, placeholder: "…apps.googleusercontent.com")
            field(Block.oauthClientSecret, title: "Client secret", value: "", placeholder: secretHint, kind: .secret)
            button(Block.saveOAuthClient, "Save", style: .prominent, enabled: canSave)
            if let id = account.customOAuthClientId {
                row(nil, "Your OAuth client is saved", subtitle: UIText.plain(id), icon: "checkmark.circle.fill")
                button(Block.clearOAuthClient, "Clear")
            }

            heading("Files")
            row(nil, "Settings", subtitle: UIText.plain(status.files.settings))
            row(nil, "Secrets", subtitle: UIText.plain(status.files.secrets))
            row(nil, "History", subtitle: UIText.plain(status.files.history))
            row(nil, "Tool version", subtitle: UIText.plain(status.files.toolVersion))
            if status.installed {
                row(nil, "Vitruvian Speaker version", subtitle: UIText.plain(status.files.vitruvianSpeakerVersion ?? "Unknown"))
            }
        }.blocks
    }

    /// Every alias, by its key: the device's name, the alias and room under
    /// it, and which is the default.
    public static func targetRows(_ config: SpeakerConfig, removing: Bool) -> [UIListRow] {
        config.targets.keys.sorted().prefix(UILimits.maxListRows).compactMap { key in
            guard let device = config.targets[key] else { return nil }
            var subtitle = "Alias: \(key)"
            if let room = device.room, !room.isEmpty { subtitle += " • Room: \(room)" }
            let trailing: UIText? = removing ? "Remove" : (key == config.defaultTarget ? "Default" : nil)
            return UIListRow(id: Block.rowId(key), title: UIText.plain(device.name), subtitle: UIText.plain(subtitle),
                             icon: device.isWholeHome ? "house" : "hifispeaker", trailing: trailing)
        }
    }

    /// The installed voices, and first, when the saved voice is not one of
    /// them, the saved voice under a label that says what plays instead: the
    /// picker never quietly changes it.
    public static func voiceOptions(_ status: Status) -> [UIChoiceOption] {
        SettingsCatalog.localVoiceChoices(config: status.config, systemVoices: status.voices).map {
            UIChoiceOption(value: $0.value, title: UIText.plain($0.label))
        }
    }

    public static func missingVoiceLabel(_ id: String, voices: [LocalVoice]) -> String {
        SettingsCatalog.missingVoiceLabel(id, voices: voices)
    }

    public static let homeCastVoiceHelp = "Casts the Gemini voice to your Home speakers over this Wi-Fi network. When the speaker can't be found, is playing something else, or the cast fails, Google Assistant Broadcast says it instead."

    /// What the outputs mean together, as Vitruvian Speaker's Settings says it.
    public static func outputsFooter(_ config: SpeakerConfig) -> String {
        config.outputsFooter
    }
}
