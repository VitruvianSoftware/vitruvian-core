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
import RemoteMenuCore
import VitruvianToolKit
import VitruvianToolProtocol

/// Pure UI state and Protocol 2 page builders for the Vitruvian Remote extension
/// (`dev.vitruvian.remote`).
public enum RemotePages {
    public enum SettingsSection: String, CaseIterable, Equatable, Sendable {
        case general
        case pairing
        case notifications
        case integrations

        public var blockID: String {
            switch self {
            case .general: return Block.tabGeneral
            case .pairing: return Block.tabPairing
            case .notifications: return Block.tabNotifications
            case .integrations: return Block.tabIntegrations
            }
        }

        public var title: String {
            switch self {
            case .general: return "General"
            case .pairing: return "Pairing & Bridge"
            case .notifications: return "Notifications"
            case .integrations: return "Integrations"
            }
        }
    }

    public struct ActiveQRSession: Equatable, Sendable {
        public var code: String
        public var address: String
        public var url: URL
        public var pngDataURL: String
        public var expiresAt: Date

        public init(code: String, address: String, url: URL, pngDataURL: String, expiresAt: Date) {
            self.code = code
            self.address = address
            self.url = url
            self.pngDataURL = pngDataURL
            self.expiresAt = expiresAt
        }
    }

    public struct SmsComposerAttachment: Equatable, Sendable {
        public var filename: String
        public var mime: String
        public var base64: String
        public var bytes: Int
        public var previewDataURL: String?

        public init(
            filename: String,
            mime: String,
            base64: String,
            bytes: Int,
            previewDataURL: String? = nil
        ) {
            self.filename = filename
            self.mime = mime
            self.base64 = base64
            self.bytes = bytes
            self.previewDataURL = previewDataURL ?? SmsImagePreview.makePreviewDataURL(mime: mime, base64: base64)
        }
    }

    public struct ChoiceConfirmationDraft: Equatable, Sendable {
        public var copyFromStandalone: Bool
        public var disableStandaloneAtLogin: Bool
        public var trashStandaloneApp: Bool

        public init(
            copyFromStandalone: Bool = true,
            disableStandaloneAtLogin: Bool = true,
            trashStandaloneApp: Bool = false
        ) {
            self.copyFromStandalone = copyFromStandalone
            self.disableStandaloneAtLogin = disableStandaloneAtLogin
            self.trashStandaloneApp = trashStandaloneApp
        }
    }

    public struct State: Equatable, Sendable {
        public var profile: RemoteProfile
        public var role: RemoteRole
        public var settings: RemoteSettings
        public var snapshot: StatusSnapshot
        public var tailscaleAddress: String?
        public var lanAddress: String?
        public var isPairedOnDisk: Bool
        public var notifyEnabled: Bool
        /// The switch for each kind of push, by ``NotifyKind/id``.
        public var notifyKinds: [String: Bool]
        public var hasNtfyToken: Bool
        public var hasPrometheusToken: Bool
        public var permissionHookInstalled: Bool
        public var section: SettingsSection
        public var activeQR: ActiveQRSession?
        public var pairCodeDraft: String
        public var confirmingUnpair: Bool
        public var confirmingUseExtension: Bool
        public var choiceDraft: ChoiceConfirmationDraft
        public var appSummary: RemoteSideSummary
        public var extensionSummary: RemoteSideSummary
        public var standaloneAppBundleExists: Bool
        public var notice: String?
        /// Whether the app draws sections (`ui.sections`): then the settings
        /// page holds every section at once, each under a section heading,
        /// and a caption that explains one control is that control's help.
        /// Without it the page is four tab buttons and one section.
        public var offersSections: Bool
        public var offersMessages: Bool
        public var offersComposer: Bool
        public var phoneNotifications: [PhoneNotificationItem]
        public var smsThreads: [SmsThreadItem]
        public var selectedSmsThreadId: String?
        public var smsMessages: [SmsMessageItem]
        public var contacts: [PhoneContactItem]
        public var contactQueryDraft: String
        public var smsRecipientDraft: String
        public var smsBodyDraft: String
        public var smsConfirmingSend: Bool
        public var smsAttachmentsByPartId: [String: SmsAttachmentItem]
        public var smsAttachmentDraft: SmsComposerAttachment?
        public var phoneMedia: PhoneMediaState
        public var phoneVolume: PhoneVolumeState
        public var macCommands: MacCommandsState
        public var phoneCommands: PhoneCommandsState
        public var phoneSafRoots: [PhoneSafRoot]
        public var selectedSafRootId: String?
        public var currentSafPath: String
        public var phoneSafEntries: [PhoneSafEntry]
        public var confirmingSafDeletePath: String?
        public var kdePeers: KdeConnectPeersState
        public var batteryAlert: BatteryAlertSettings
        public var batteryThresholdDraft: String
        public var appRules: AppRulesState
        public var rulePackageDraft: String
        public var ruleMirrorDraft: Bool
        public var rulePauseMediaDraft: Bool
        public var ruleMuteMacDraft: Bool
        /// Whether a phone-mirroring window is open (docs/phone-mirror.md).
        public var mirroring: Bool
        public var shareUrlDraft: String
        public var phoneKeyboardDraft: String

        public init(
            profile: RemoteProfile,
            role: RemoteRole = .activeAlone,
            settings: RemoteSettings = RemoteSettings(),
            snapshot: StatusSnapshot = StatusSnapshot(state: .down),
            tailscaleAddress: String? = nil,
            lanAddress: String? = nil,
            isPairedOnDisk: Bool = false,
            notifyEnabled: Bool = true,
            notifyKinds: [String: Bool] = Dictionary(uniqueKeysWithValues: NotifyKind.all.map { ($0.id, $0.defaultOn) }),
            hasNtfyToken: Bool = false,
            hasPrometheusToken: Bool = false,
            permissionHookInstalled: Bool = false,
            section: SettingsSection = .general,
            activeQR: ActiveQRSession? = nil,
            pairCodeDraft: String = "",
            confirmingUnpair: Bool = false,
            confirmingUseExtension: Bool = false,
            choiceDraft: ChoiceConfirmationDraft = ChoiceConfirmationDraft(),
            appSummary: RemoteSideSummary = RemoteSideSummary(door: .app),
            extensionSummary: RemoteSideSummary = RemoteSideSummary(door: .extension),
            standaloneAppBundleExists: Bool = false,
            notice: String? = nil,
            offersSections: Bool = false,
            offersMessages: Bool = false,
            offersComposer: Bool = false,
            phoneNotifications: [PhoneNotificationItem] = [],
            smsThreads: [SmsThreadItem] = [],
            selectedSmsThreadId: String? = nil,
            smsMessages: [SmsMessageItem] = [],
            contacts: [PhoneContactItem] = [],
            contactQueryDraft: String = "",
            smsRecipientDraft: String = "",
            smsBodyDraft: String = "",
            smsConfirmingSend: Bool = false,
            smsAttachmentsByPartId: [String: SmsAttachmentItem] = [:],
            smsAttachmentDraft: SmsComposerAttachment? = nil,
            phoneMedia: PhoneMediaState = PhoneMediaState(),
            phoneVolume: PhoneVolumeState = PhoneVolumeState(),
            macCommands: MacCommandsState = MacCommandsState(),
            phoneCommands: PhoneCommandsState = PhoneCommandsState(),
            phoneSafRoots: [PhoneSafRoot] = [],
            selectedSafRootId: String? = nil,
            currentSafPath: String = "",
            phoneSafEntries: [PhoneSafEntry] = [],
            confirmingSafDeletePath: String? = nil,
            kdePeers: KdeConnectPeersState = KdeConnectPeersState(),
            batteryAlert: BatteryAlertSettings = BatteryAlertSettings(),
            batteryThresholdDraft: String = "15",
            appRules: AppRulesState = AppRulesState(),
            rulePackageDraft: String = "",
            ruleMirrorDraft: Bool = true,
            rulePauseMediaDraft: Bool = false,
            ruleMuteMacDraft: Bool = false,
            mirroring: Bool = false,
            shareUrlDraft: String = "",
            phoneKeyboardDraft: String = ""
        ) {
            self.profile = profile
            self.role = role
            self.settings = settings
            self.snapshot = snapshot
            self.tailscaleAddress = tailscaleAddress
            self.lanAddress = lanAddress
            self.isPairedOnDisk = isPairedOnDisk
            self.notifyEnabled = notifyEnabled
            self.notifyKinds = notifyKinds
            self.hasNtfyToken = hasNtfyToken
            self.hasPrometheusToken = hasPrometheusToken
            self.permissionHookInstalled = permissionHookInstalled
            self.section = section
            self.activeQR = activeQR
            self.pairCodeDraft = pairCodeDraft
            self.confirmingUnpair = confirmingUnpair
            self.confirmingUseExtension = confirmingUseExtension
            self.choiceDraft = choiceDraft
            self.appSummary = appSummary
            self.extensionSummary = extensionSummary
            self.standaloneAppBundleExists = standaloneAppBundleExists
            self.notice = notice
            self.offersSections = offersSections
            self.offersMessages = offersMessages
            self.offersComposer = offersComposer
            self.phoneNotifications = phoneNotifications
            self.smsThreads = smsThreads
            self.selectedSmsThreadId = selectedSmsThreadId
            self.smsMessages = smsMessages
            self.contacts = contacts
            self.contactQueryDraft = contactQueryDraft
            self.smsRecipientDraft = smsRecipientDraft
            self.smsBodyDraft = smsBodyDraft
            self.smsConfirmingSend = smsConfirmingSend
            self.smsAttachmentsByPartId = smsAttachmentsByPartId
            self.smsAttachmentDraft = smsAttachmentDraft
            self.phoneMedia = phoneMedia
            self.phoneVolume = phoneVolume
            self.macCommands = macCommands
            self.phoneCommands = phoneCommands
            self.phoneSafRoots = phoneSafRoots
            self.selectedSafRootId = selectedSafRootId
            self.currentSafPath = currentSafPath
            self.phoneSafEntries = phoneSafEntries
            self.confirmingSafDeletePath = confirmingSafDeletePath
            self.kdePeers = kdePeers
            self.batteryAlert = batteryAlert
            self.batteryThresholdDraft = batteryThresholdDraft
            self.appRules = appRules
            self.rulePackageDraft = rulePackageDraft
            self.ruleMirrorDraft = ruleMirrorDraft
            self.rulePauseMediaDraft = rulePauseMediaDraft
            self.ruleMuteMacDraft = ruleMuteMacDraft
            self.mirroring = mirroring
            self.shareUrlDraft = shareUrlDraft
            self.phoneKeyboardDraft = phoneKeyboardDraft
        }
    }

    public enum Block {
        // Coexistence / handoff
        public static let chooseExtension = "chooseExtension"
        public static let chooseStandaloneApp = "chooseStandaloneApp"
        public static let copyFromStandalone = "copyFromStandalone"
        public static let disableStandaloneAtLogin = "disableStandaloneAtLogin"
        public static let trashStandaloneApp = "trashStandaloneApp"
        public static let confirmUseExtension = "confirmUseExtension"
        public static let cancelChoiceStep = "cancelChoiceStep"
        public static let switchToExtension = "switchToExtension"
        public static let switchToStandaloneApp = "switchToStandaloneApp"
        public static let copyFromStandaloneNow = "copyFromStandaloneNow"

        // Status rows
        public static let statusAgent = "statusAgent"
        public static let statusPhone = "statusPhone"
        public static let statusPhoneTelemetry = "statusPhoneTelemetry"
        public static let statusTailnet = "statusTailnet"
        public static let statusPhoneUpdate = "statusPhoneUpdate"
        public static let statusNotifications = "statusNotifications"
        public static let statusClaudeHook = "statusClaudeHook"

        // Island actions
        public static let islandFindMacBanner = "islandFindMacBanner"
        public static let islandDismissFindMac = "islandDismissFindMac"
        public static let islandPingPhone = "islandPingPhone"
        public static let islandRingPhone = "islandRingPhone"
        public static let islandMirrorPhone = "islandMirrorPhone"
        public static let islandShowPhoneApps = "islandShowPhoneApps"
        public static let islandStopMirroring = "islandStopMirroring"
        public static let islandMirrorPairField = "islandMirrorPairField"
        public static let islandShareFile = "islandShareFile"
        public static let islandShareFinderOrClipboard = "islandShareFinderOrClipboard"
        public static let islandShareUrlField = "islandShareUrlField"
        public static let islandShareUrlSubmit = "islandShareUrlSubmit"
        public static let islandShareText = "islandShareText"
        public static let islandSelectPhonePrefix = "islandSelectPhone_"
        public static let islandPhoneKeyboardField = "islandPhoneKeyboardField"
        public static let islandPhoneKeyboardSend = "islandPhoneKeyboardSend"
        public static let islandPhoneKeyboardSendEnter = "islandPhoneKeyboardSendEnter"
        public static let islandPhoneKeyboardEnter = "islandPhoneKeyboardEnter"
        public static let islandPhoneKeyboardBackspace = "islandPhoneKeyboardBackspace"
        public static let islandPhoneKeyboardClear = "islandPhoneKeyboardClear"
        public static let islandPhoneNavBack = "islandPhoneNavBack"
        public static let islandPhoneNavHome = "islandPhoneNavHome"
        public static let islandPhoneNavRecents = "islandPhoneNavRecents"
        public static let islandPhoneNavNotifications = "islandPhoneNavNotifications"
        public static let islandPhoneNavQuickSettings = "islandPhoneNavQuickSettings"
        public static let islandOpenSMS = "islandOpenSMS"
        public static let islandToggleClipboardSync = "islandToggleClipboardSync"
        public static let islandCallBanner = "islandCallBanner"
        public static let islandCallMute = "islandCallMute"
        public static let islandCallDecline = "islandCallDecline"
        public static let islandCallDismiss = "islandCallDismiss"
        public static let islandCallReplyField = "islandCallReplyField"
        public static let islandRefreshNotifications = "islandRefreshNotifications"
        public static let islandNotifRowPrefix = "islandNotifRow_"
        public static let islandNotifDismissPrefix = "islandNotifDismiss_"
        public static let islandNotifReplyPrefix = "islandNotifReply_"
        public static let islandNotifOpenPrefix = "islandNotifOpen_"
        /// The block a click on a phone notification's macOS banner taps
        /// (`notify.notice.tap`), followed by the banner's number.
        public static let phoneBannerPrefix = "phoneBanner_"
        public static let islandToggleKeepAwake = "islandToggleKeepAwake"
        public static let islandLockPhone = "islandLockPhone"
        public static let islandRefreshPhoneMedia = "islandRefreshPhoneMedia"
        public static let islandPhoneMediaPrev = "islandPhoneMediaPrev"
        public static let islandPhoneMediaPlayPause = "islandPhoneMediaPlayPause"
        public static let islandPhoneMediaNext = "islandPhoneMediaNext"
        public static let islandRefreshPhoneVolume = "islandRefreshPhoneVolume"
        public static let islandPhoneVolDownPrefix = "islandPhoneVolDown_"
        public static let islandPhoneVolUpPrefix = "islandPhoneVolUp_"
        public static let islandPhoneVolMutePrefix = "islandPhoneVolMute_"
        public static let islandOpenPhoneFiles = "islandOpenPhoneFiles"
        public static let islandRefreshCommands = "islandRefreshCommands"
        public static let islandRunMacCommandPrefix = "islandRunMacCmd_"
        public static let islandRunPhoneCommandPrefix = "islandRunPhoneCmd_"
        public static let islandRefreshKdePeers = "islandRefreshKdePeers"
        public static let islandKdePairRequestPrefix = "islandKdePairReq_"
        public static let islandKdePairAcceptPrefix = "islandKdePairAccept_"
        public static let islandKdePairRejectPrefix = "islandKdePairReject_"
        public static let islandKdeUnpairPrefix = "islandKdeUnpair_"
        public static let islandKdePingPrefix = "islandKdePing_"
        public static let islandKdeRingPrefix = "islandKdeRing_"
        public static let islandKdeShareFilePrefix = "islandKdeShareFile_"
        public static let islandKdeShareUrlPrefix = "islandKdeShareUrl_"
        public static let islandKdePushClipboardPrefix = "islandKdePushClipboard_"

        // Phone Files (SAF) window panel
        public static let filesRefreshRoots = "filesRefreshRoots"
        public static let filesSelectRootPrefix = "filesSelectRoot_"
        public static let filesGoUp = "filesGoUp"
        public static let filesOpenDirPrefix = "filesOpenDir_"
        public static let filesDownloadPrefix = "filesDownload_"
        public static let filesAskDeletePrefix = "filesAskDelete_"
        public static let filesConfirmDeletePrefix = "filesConfirmDelete_"
        public static let filesCancelDelete = "filesCancelDelete"
        public static let filesUploadFile = "filesUploadFile"

        // SMS window panel
        public static let smsContactQuery = "smsContactQuery"
        public static let smsExportContactsVCard = "smsExportContactsVCard"
        public static let smsPickContactPrefix = "smsPickContact_"
        public static let smsRecipientField = "smsRecipientField"
        public static let smsRefreshThreads = "smsRefreshThreads"
        public static let smsSelectThreadPrefix = "smsSelectThread_"
        public static let smsComposerBody = "smsComposerBody"
        public static let smsAttachImage = "smsAttachImage"
        public static let smsClearAttachment = "smsClearAttachment"
        public static let smsReviewSend = "smsReviewSend"
        public static let smsConfirmSend = "smsConfirmSend"
        public static let smsCancelSend = "smsCancelSend"
        public static let islandToggleNotifications = "islandToggleNotifications"
        public static let islandTogglePermissionHook = "islandTogglePermissionHook"
        public static let islandRestartAgent = "islandRestartAgent"
        public static let islandPairWithQR = "islandPairWithQR"
        public static let islandDismissQR = "islandDismissQR"
        public static let islandPairCodeField = "islandPairCodeField"
        public static let islandPairWithCode = "islandPairWithCode"
        public static let islandAskUnpair = "islandAskUnpair"
        public static let islandConfirmUnpair = "islandConfirmUnpair"
        public static let islandCancelUnpair = "islandCancelUnpair"

        // Settings tabs
        public static let tabGeneral = "tabGeneral"
        public static let tabPairing = "tabPairing"
        public static let tabNotifications = "tabNotifications"
        public static let tabIntegrations = "tabIntegrations"

        // Settings > General
        public static let autoStartAgent = "autoStartAgent"
        public static let tailscaleEnabled = "tailscaleEnabled"
        public static let allowLan = "allowLan"
        public static let intervalSeconds = "intervalSeconds"
        public static let restartAgent = "restartAgent"
        public static let openLog = "openLog"

        // Settings > Pairing & Bridge
        public static let settingsPairWithQR = "settingsPairWithQR"
        public static let settingsDismissQR = "settingsDismissQR"
        public static let settingsPairCodeField = "settingsPairCodeField"
        public static let settingsPairWithCode = "settingsPairWithCode"
        public static let settingsAskUnpair = "settingsAskUnpair"
        public static let settingsConfirmUnpair = "settingsConfirmUnpair"
        public static let settingsCancelUnpair = "settingsCancelUnpair"
        public static let permissionHookToggle = "permissionHookToggle"
        public static let permissionWaitSeconds = "permissionWaitSeconds"
        public static let formWaitSeconds = "formWaitSeconds"
        public static let mcpBridgeStatus = "mcpBridgeStatus"
        public static let copyMCPCommand = "copyMCPCommand"

        // Settings > Notifications
        public static let notifyEnabledToggle = "notifyEnabledToggle"
        /// Followed by a ``NotifyKind/id``: the switch for that kind of push.
        public static let notifyKindTogglePrefix = "notifyKindToggle_"
        public static let ntfyURL = "ntfyURL"
        public static let ntfyTopic = "ntfyTopic"
        public static let ntfyTokenStatus = "ntfyTokenStatus"
        public static let ntfyTokenField = "ntfyTokenField"
        public static let clearNtfyToken = "clearNtfyToken"
        public static let batteryAlertToggle = "batteryAlertToggle"
        public static let batteryAlertThresholdField = "batteryAlertThresholdField"
        public static let saveBatteryAlertThreshold = "saveBatteryAlertThreshold"

        // Settings > Integrations
        public static let execDir = "execDir"
        public static let ghExtraRepos = "ghExtraRepos"
        public static let kubeconfig = "kubeconfig"
        public static let kubeContext = "kubeContext"
        public static let prometheusURL = "prometheusURL"
        public static let prometheusTokenStatus = "prometheusTokenStatus"
        public static let prometheusTokenField = "prometheusTokenField"
        public static let clearPrometheusToken = "clearPrometheusToken"
        public static let clipboardSyncToggle = "clipboardSyncToggle"
        public static let pauseOnCallToggle = "pauseOnCallToggle"
        public static let phoneBannersToggle = "phoneBannersToggle"
        public static let callMuteMacToggle = "callMuteMacToggle"
        public static let rulePackageField = "rulePackageField"
        public static let ruleMirrorToggle = "ruleMirrorToggle"
        public static let rulePauseMediaToggle = "rulePauseMediaToggle"
        public static let ruleMuteMacToggle = "ruleMuteMacToggle"
        public static let saveAppRule = "saveAppRule"
        public static let deleteRulePrefix = "deleteRule_"
        public static let kdeconnectLanToggle = "kdeconnectLanToggle"
        public static let commandsConfigPath = "commandsConfigPath"
        public static let settingsFilePath = "settingsFilePath"
        public static let configDirPath = "configDirPath"
        public static let logFilePath = "logFilePath"
    }

    // MARK: - Closed-Island Status Mark

    public struct StatusMark: Equatable, Sendable {
        public var state: StatusState
        public var text: String
        public var icon: String?

        public init(state: StatusState, text: String, icon: String? = nil) {
            self.state = state
            self.text = text
            self.icon = icon
        }
    }

    /// Computes the closed-island status mark for `state`.
    public static func statusMark(for state: State, now: Date = Date()) -> StatusMark {
        switch state.role {
        case .quietChosen:
            return StatusMark(state: .none, text: "")
        case .quietAsking:
            return StatusMark(
                state: .attention,
                text: "Both Vitruvian Remote and the extension are installed — choose one",
                icon: "exclamationmark.triangle"
            )
        case .activeAlone, .activeChosen, .activeAsking:
            break
        }

        switch state.snapshot.state {
        case .notInstalled, .down, .stale:
            return StatusMark(
                state: .failure,
                text: state.snapshot.agentLine,
                icon: "exclamationmark.triangle"
            )
        case .running:
            if state.snapshot.tailnetReachable == false {
                return StatusMark(
                    state: .failure,
                    text: "Phone can't reach this Mac over Tailscale",
                    icon: "wifi.exclamationmark"
                )
            }
            let paired = state.snapshot.health?.paired ?? state.isPairedOnDisk
            if !paired {
                return StatusMark(
                    state: .attention,
                    text: "No phone paired",
                    icon: "iphone.slash"
                )
            }
            if state.snapshot.findMac?.ringing == true {
                let msg = state.snapshot.findMac?.message.flatMap { $0.isEmpty ? nil : $0 } ?? "Find This Mac active"
                return StatusMark(
                    state: .attention,
                    text: msg,
                    icon: "bell.and.waves.left.and.right"
                )
            }
            if state.snapshot.phone?.connected == true {
                if let call = state.snapshot.phone?.callState, call.isActive {
                    let prefix = call.state.lowercased() == "ringing" ? "Incoming call" : "On call"
                    return StatusMark(
                        state: .attention,
                        text: "\(prefix): \(call.displayCaller)",
                        icon: "phone.fill"
                    )
                }
                let base = state.snapshot.phoneLine(now: now) ?? "Phone connected"
                let text: String
                if let telemetry = state.snapshot.phone?.telemetrySummary {
                    text = "\(base) · \(telemetry)"
                } else {
                    text = base
                }
                return StatusMark(
                    state: .ok,
                    text: text,
                    icon: "iphone.radiowaves.left.and.right"
                )
            }
            return StatusMark(
                state: .ok,
                text: "Phone paired · Mac helper running",
                icon: "iphone"
            )
        }
    }

    // MARK: - Dynamic Island Page

    public static func islandPage(_ state: State, now: Date = Date()) -> UITree {
        var blocks: [UIBlock] = []
        if let notice = state.notice, !notice.isEmpty {
            blocks.append(text(.plain(notice), style: .caption))
            blocks.append(divider())
        }

        switch state.role {
        case .quietAsking:
            blocks += coexistenceAskingBlocks(state)
            return UITree(blocks: blocks)
        case .quietChosen:
            blocks += coexistenceQuietChosenBlocks()
            return UITree(blocks: blocks)
        case .activeAlone, .activeChosen, .activeAsking:
            break
        }

        if state.snapshot.findMac?.ringing == true {
            let msg = state.snapshot.findMac?.message.flatMap { $0.isEmpty ? nil : $0 }
                ?? "Your paired phone is ringing this Mac."
            blocks.append(
                row(
                    Block.islandFindMacBanner,
                    .plain("Find This Mac"),
                    subtitle: .plain(msg),
                    icon: "bell.and.waves.left.and.right"
                )
            )
            blocks.append(
                button(
                    Block.islandDismissFindMac,
                    .plain("Dismiss Find This Mac"),
                    style: .destructive
                )
            )
            blocks.append(divider())
        }

        blocks += liveStatusBlocks(state, now: now)
        blocks.append(divider())

        if state.snapshot.phone?.connected == true {
            if let call = state.snapshot.phone?.callState, call.isActive {
                let isRinging = call.state.lowercased() == "ringing"
                blocks.append(
                    row(
                        Block.islandCallBanner,
                        .plain(isRinging ? "Incoming Call" : "Active Call"),
                        subtitle: .plain(call.displayCaller),
                        icon: "phone.fill"
                    )
                )
                if isRinging {
                    blocks.append(button(Block.islandCallMute, .plain("Silence Ringer")))
                }
                blocks.append(
                    button(
                        Block.islandCallDecline,
                        .plain(isRinging ? "Decline Call" : "End Call"),
                        style: .destructive
                    )
                )
                blocks.append(button(Block.islandCallDismiss, .plain("Dismiss Call Banner")))
                if let num = call.number, !num.isEmpty {
                    blocks.append(
                        field(
                            Block.islandCallReplyField,
                            title: .plain("Quick SMS reply to \(call.displayCaller)"),
                            placeholder: .plain("I'll call you back shortly"),
                            submitTitle: state.offersComposer ? .plain("Send") : nil,
                            clearOnSubmit: state.offersComposer
                        )
                    )
                }
                blocks.append(divider())
            }
            if let devices = state.snapshot.phone?.devices, devices.count > 1 {
                blocks.append(heading(.plain("Active Phone")))
                let activeId = state.snapshot.phone?.device?.id
                for dev in devices {
                    guard let devId = dev.id, !devId.isEmpty else { continue }
                    let isSelected = activeId == devId
                    let namePart = (dev.name?.isEmpty == false ? dev.name : nil)
                        ?? (dev.model?.isEmpty == false ? dev.model : nil)
                        ?? devId
                    blocks.append(
                        row(
                            "\(Block.islandSelectPhonePrefix)\(devId)",
                            .plain(isSelected ? "● \(namePart)" : namePart),
                            subtitle: .plain(isSelected ? "Active primary device" : "Switch active phone"),
                            icon: isSelected ? "iphone.radiowaves.left.and.right" : "iphone"
                        )
                    )
                }
                blocks.append(divider())
            }
            blocks.append(button(Block.islandMirrorPhone, .plain(state.mirroring ? "Show Mirror Window" : "Mirror Phone")))
            if state.mirroring {
                blocks.append(button(Block.islandShowPhoneApps, .plain("Show Phone Apps")))
                blocks.append(button(Block.islandStopMirroring, .plain("Stop Mirroring")))
            } else {
                blocks.append(
                    field(
                        Block.islandMirrorPairField,
                        title: .plain("Pair for mirroring, once: on the phone, Wireless debugging → Pair device with pairing code"),
                        placeholder: .plain("192.168.1.20:37123 123456"),
                        submitTitle: state.offersComposer ? .plain("Pair") : nil,
                        clearOnSubmit: state.offersComposer
                    )
                )
            }
            blocks.append(
                button(
                    Block.islandPingPhone,
                    .plain("Ping Phone")
                )
            )
            blocks.append(
                button(
                    Block.islandRingPhone,
                    .plain("Ring Phone")
                )
            )
            blocks.append(
                button(
                    Block.islandShareFile,
                    .plain("Send File to Phone…")
                )
            )
            blocks.append(
                button(
                    Block.islandShareFinderOrClipboard,
                    .plain("Send Finder / Copied File")
                )
            )
            blocks.append(
                field(
                    Block.islandShareUrlField,
                    title: .plain("Open URL on Phone"),
                    value: state.shareUrlDraft,
                    placeholder: .plain("https://example.com"),
                    submitTitle: state.offersComposer ? .plain("Open URL") : nil,
                    clearOnSubmit: false
                )
            )
            blocks.append(
                button(
                    Block.islandShareUrlSubmit,
                    .plain("Open URL on Phone")
                )
            )
            blocks.append(
                button(
                    Block.islandShareText,
                    .plain("Send Copied Text to Phone")
                )
            )
            blocks.append(
                button(
                    Block.islandOpenSMS,
                    .plain("Messages (SMS)…")
                )
            )
            blocks.append(
                button(
                    Block.islandOpenPhoneFiles,
                    .plain("Phone Files (SAF)…")
                )
            )
            blocks.append(
                toggle(
                    Block.islandToggleClipboardSync,
                    .plain("Sync Mac clipboard to phone"),
                    isOn: state.settings.clipboardSyncEnabled
                )
            )
            blocks.append(
                button(
                    Block.islandLockPhone,
                    .plain("Lock Phone")
                )
            )
            blocks.append(divider())
            blocks.append(heading(.plain("Type on Phone")))
            blocks.append(
                field(
                    Block.islandPhoneKeyboardField,
                    title: .plain("Remote Keyboard"),
                    value: state.phoneKeyboardDraft,
                    placeholder: .plain("Type text into the focused phone field…"),
                    submitTitle: state.offersComposer ? .plain("Send") : nil,
                    clearOnSubmit: false
                )
            )
            blocks.append(button(Block.islandPhoneKeyboardSend, .plain("Send Text")))
            blocks.append(button(Block.islandPhoneKeyboardSendEnter, .plain("Send Text + Enter"), style: .prominent))
            blocks.append(button(Block.islandPhoneKeyboardEnter, .plain("Enter")))
            blocks.append(button(Block.islandPhoneKeyboardBackspace, .plain("Backspace")))
            blocks.append(button(Block.islandPhoneKeyboardClear, .plain("Clear Field")))
            blocks.append(divider())
            blocks.append(heading(.plain("Phone Navigation")))
            blocks.append(button(Block.islandPhoneNavBack, .plain("Back")))
            blocks.append(button(Block.islandPhoneNavHome, .plain("Home")))
            blocks.append(button(Block.islandPhoneNavRecents, .plain("Recents")))
            blocks.append(button(Block.islandPhoneNavNotifications, .plain("Notification Shade")))
            blocks.append(button(Block.islandPhoneNavQuickSettings, .plain("Quick Settings")))
            blocks.append(divider())
            blocks.append(heading(.plain("Phone Media")))
            blocks.append(
                button(
                    Block.islandRefreshPhoneMedia,
                    .plain("Refresh Phone Media")
                )
            )
            if let session = state.phoneMedia.primarySession {
                let title = session.title.isEmpty ? (session.app.isEmpty ? "Phone Media" : session.app) : session.title
                let sub = [session.artist, session.playing ? "Playing" : "Paused"]
                    .filter { !$0.isEmpty }
                    .joined(separator: " · ")
                if let artB64 = session.artworkBase64?.trimmingCharacters(in: .whitespacesAndNewlines),
                   !artB64.isEmpty,
                   artB64.count <= 128 * 1024
                {
                    let rawMime = session.artworkMime?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? "image/jpeg"
                    let mime = (rawMime == "image/png" || rawMime == "image/jpeg") ? rawMime : "image/jpeg"
                    let dataURL = artB64.hasPrefix("data:") ? artB64 : "data:\(mime);base64,\(artB64)"
                    blocks.append(
                        image(
                            dataURL,
                            alt: .plain("Album artwork for \(title)"),
                            height: 72
                        )
                    )
                }
                blocks.append(
                    row(
                        "islandPhoneMediaRow",
                        .plain(title),
                        subtitle: sub.isEmpty ? nil : .plain(sub),
                        icon: session.playing ? "play.circle.fill" : "pause.circle"
                    )
                )
                blocks.append(button(Block.islandPhoneMediaPrev, .plain("Previous Track")))
                blocks.append(
                    button(
                        Block.islandPhoneMediaPlayPause,
                        .plain(session.playing ? "Pause Phone Media" : "Play Phone Media"),
                        style: .prominent
                    )
                )
                blocks.append(button(Block.islandPhoneMediaNext, .plain("Next Track")))
            } else {
                blocks.append(
                    text(
                        .plain(state.phoneMedia.reason.isEmpty ? "No active phone media session." : state.phoneMedia.reason),
                        style: .caption
                    )
                )
            }
            blocks.append(divider())
            blocks.append(heading(.plain("Phone Volume")))
            blocks.append(
                button(
                    Block.islandRefreshPhoneVolume,
                    .plain("Refresh Phone Volume")
                )
            )
            if state.phoneVolume.streams.isEmpty {
                blocks.append(text(.plain("Tap Refresh Phone Volume to load streams."), style: .caption))
            } else {
                for stream in state.phoneVolume.streams {
                    let trailingText = stream.muted ? "Muted" : "\(stream.percent)%"
                    blocks.append(
                        row(
                            "islandPhoneVolRow_\(stream.stream)",
                            .plain(stream.displayLabel),
                            icon: stream.muted ? "speaker.slash" : "speaker.wave.2",
                            trailing: .plain(trailingText)
                        )
                    )
                    blocks.append(button("\(Block.islandPhoneVolDownPrefix)\(stream.stream)", .plain("\(stream.displayLabel) −10%")))
                    blocks.append(button("\(Block.islandPhoneVolUpPrefix)\(stream.stream)", .plain("\(stream.displayLabel) +10%")))
                    blocks.append(
                        button(
                            "\(Block.islandPhoneVolMutePrefix)\(stream.stream)",
                            .plain(stream.muted ? "Unmute \(stream.displayLabel)" : "Mute \(stream.displayLabel)")
                        )
                    )
                }
            }
            blocks.append(divider())
            blocks.append(heading(.plain("Phone Notifications")))
            blocks.append(
                button(
                    Block.islandRefreshNotifications,
                    .plain("Refresh Notifications")
                )
            )
            if state.phoneNotifications.isEmpty {
                blocks.append(
                    text(.plain("No mirrored phone notifications."), style: .caption)
                )
            } else {
                for (index, notif) in state.phoneNotifications.prefix(5).enumerated() {
                    let headingText = notif.app.isEmpty ? notif.title : "\(notif.app): \(notif.title)"
                    blocks.append(
                        row(
                            "\(Block.islandNotifRowPrefix)\(index)",
                            .plain(headingText.isEmpty ? notif.package : headingText),
                            subtitle: notif.text.isEmpty ? nil : .plain(notif.text),
                            icon: "bell"
                        )
                    )
                    blocks.append(
                        button(
                            "\(Block.islandNotifOpenPrefix)\(index)",
                            .plain("Open on Mac")
                        )
                    )
                    blocks.append(
                        button(
                            "\(Block.islandNotifDismissPrefix)\(index)",
                            .plain("Dismiss")
                        )
                    )
                    if notif.canReply {
                        blocks.append(
                            field(
                                "\(Block.islandNotifReplyPrefix)\(index)",
                                title: .plain("Reply to \(notif.app.isEmpty ? "notification" : notif.app)"),
                                placeholder: .plain("Write a reply…"),
                                submitTitle: state.offersComposer ? .plain("Reply") : nil,
                                clearOnSubmit: state.offersComposer
                            )
                        )
                    }
                }
            }
            blocks.append(divider())
            blocks.append(heading(.plain("Commands")))
            blocks.append(
                button(
                    Block.islandRefreshCommands,
                    .plain("Refresh Commands")
                )
            )
            for cmd in state.macCommands.commands.prefix(3) {
                blocks.append(
                    button(
                        "\(Block.islandRunMacCommandPrefix)\(cmd.id)",
                        .plain("Mac: \(cmd.name)")
                    )
                )
            }
            for cmd in state.phoneCommands.commands.prefix(3) {
                blocks.append(
                    button(
                        "\(Block.islandRunPhoneCommandPrefix)\(cmd.id)",
                        .plain("Phone: \(cmd.name)")
                    )
                )
            }
            blocks += kdeConnectLanBlocks(state)
            blocks.append(divider())
        }

        blocks.append(
            toggle(
                Block.islandToggleKeepAwake,
                .plain("Keep Mac awake (inhibit sleep)"),
                isOn: state.snapshot.inhibit?.active ?? false
            )
        )
        if state.settings.notificationsConfigured {
            blocks.append(
                toggle(
                    Block.islandToggleNotifications,
                    .plain("Push notifications"),
                    isOn: state.notifyEnabled
                )
            )
        }
        blocks.append(
            toggle(
                Block.islandTogglePermissionHook,
                .plain("Answer Claude Code prompts on phone"),
                isOn: state.permissionHookInstalled
            )
        )
        blocks.append(
            button(
                Block.islandRestartAgent,
                .plain(state.snapshot.state.isHealthy ? "Restart Mac Helper" : "Start Mac Helper")
            )
        )

        blocks.append(divider())
        blocks += pairingBlocks(
            state,
            qrButtonID: Block.islandPairWithQR,
            dismissQRButtonID: Block.islandDismissQR,
            codeFieldID: Block.islandPairCodeField,
            codeButtonID: Block.islandPairWithCode,
            askUnpairID: Block.islandAskUnpair,
            confirmUnpairID: Block.islandConfirmUnpair,
            cancelUnpairID: Block.islandCancelUnpair
        )

        return UITree(blocks: blocks)
    }

    // MARK: - Settings Page

    public static func settingsPage(_ state: State, now: Date = Date()) -> UITree {
        var blocks: [UIBlock] = []
        if let notice = state.notice, !notice.isEmpty {
            blocks.append(text(.plain(notice), style: .caption))
            blocks.append(divider())
        }

        switch state.role {
        case .quietAsking:
            blocks += coexistenceAskingBlocks(state)
            return UITree(blocks: blocks)
        case .quietChosen:
            blocks += coexistenceQuietChosenBlocks()
            return UITree(blocks: blocks)
        case .activeAlone, .activeChosen, .activeAsking:
            break
        }

        // An app that draws sections gets every section at once, each under
        // its own section heading, and no tabs.
        if state.offersSections {
            for sec in SettingsSection.allCases {
                blocks.append(heading(.plain(sec.title), section: true))
                blocks += sectionBlocks(sec, state, now: now)
            }
            return UITree(blocks: blocks)
        }

        // Section tabs
        for sec in SettingsSection.allCases {
            blocks.append(
                button(
                    sec.blockID,
                    .plain(sec.title),
                    style: state.section == sec ? .prominent : nil
                )
            )
        }
        blocks.append(divider())

        blocks += sectionBlocks(state.section, state, now: now)

        return UITree(blocks: blocks)
    }

    private static func sectionBlocks(_ section: SettingsSection, _ state: State, now: Date) -> [UIBlock] {
        switch section {
        case .general:
            return generalSectionBlocks(state, now: now)
        case .pairing:
            return pairingSectionBlocks(state)
        case .notifications:
            return notificationsSectionBlocks(state)
        case .integrations:
            return integrationsSectionBlocks(state)
        }
    }

    // MARK: - Coexistence Blocks

    private static func coexistenceAskingBlocks(_ state: State) -> [UIBlock] {
        var blocks: [UIBlock] = [
            heading(.plain("Choose One Vitruvian Remote")),
            text(
                .plain("Both the standalone Vitruvian Remote setup and the Vitruvian extension are installed on this Mac. Only one should run the Mac helper on port 7411."),
                style: .caption
            ),
            row(
                "summaryStandalone",
                .plain("Standalone setup"),
                subtitle: .plain(state.appSummary.summaryLine),
                icon: "macwindow"
            ),
            row(
                "summaryExtension",
                .plain("Vitruvian extension"),
                subtitle: .plain(state.extensionSummary.summaryLine),
                icon: "puzzlepiece.extension"
            ),
        ]

        if state.confirmingUseExtension {
            blocks.append(divider())
            blocks.append(
                toggle(
                    Block.copyFromStandalone,
                    .plain("Copy pairing, tokens, and settings from the standalone setup"),
                    isOn: state.choiceDraft.copyFromStandalone
                )
            )
            blocks.append(
                toggle(
                    Block.disableStandaloneAtLogin,
                    .plain("Stop the standalone LaunchAgent at login"),
                    isOn: state.choiceDraft.disableStandaloneAtLogin
                )
            )
            if state.standaloneAppBundleExists {
                blocks.append(
                    toggle(
                        Block.trashStandaloneApp,
                        .plain("Move VitruvianRemote.app to the Trash"),
                        isOn: state.choiceDraft.trashStandaloneApp
                    )
                )
            }
            blocks.append(
                button(
                    Block.confirmUseExtension,
                    .plain("Switch to the Extension"),
                    style: .prominent
                )
            )
            blocks.append(
                button(
                    Block.cancelChoiceStep,
                    .plain("Back")
                )
            )
        } else {
            blocks.append(
                button(
                    Block.chooseExtension,
                    .plain("Use the Vitruvian Extension"),
                    style: .prominent
                )
            )
            blocks.append(
                button(
                    Block.chooseStandaloneApp,
                    .plain("Keep Using the Standalone App")
                )
            )
        }
        return blocks
    }

    private static func coexistenceQuietChosenBlocks() -> [UIBlock] {
        [
            heading(.plain("Standalone App in Use")),
            text(
                .plain("Vitruvian Remote is running through the standalone app. This extension is quiet so the two never conflict on port 7411."),
                style: .caption
            ),
            button(
                Block.switchToExtension,
                .plain("Use the Vitruvian Extension Instead"),
                style: .prominent
            ),
        ]
    }

    private static func kdeConnectLanBlocks(_ state: State) -> [UIBlock] {
        guard state.settings.kdeconnectLanEnabled || state.kdePeers.enabled else {
            return []
        }
        var blocks: [UIBlock] = [
            divider(),
            heading(.plain("KDE Connect LAN")),
            button(
                Block.islandRefreshKdePeers,
                .plain("Refresh LAN Peers")
            ),
        ]
        if state.kdePeers.peers.isEmpty {
            blocks.append(
                text(.plain("No KDE Connect LAN peers discovered yet."), style: .caption)
            )
            return blocks
        }
        for peer in state.kdePeers.peers.prefix(3) {
            var parts = ["\(peer.address):\(peer.tcpPort)", peer.state]
            if let bat = peer.batteryPercent {
                let chg = peer.batteryCharging == true ? "⚡" : ""
                parts.append("\(bat)%\(chg)")
            }
            if let conn = peer.connectivityType, !conn.isEmpty {
                parts.append(conn)
            }
            if !peer.verificationKey.isEmpty {
                parts.append("Key \(peer.verificationKey)")
            }
            blocks.append(
                row(
                    "islandKdePeer_\(peer.deviceId)",
                    .plain(peer.name),
                    subtitle: .plain(parts.joined(separator: " · ")),
                    icon: peer.trusted ? "checkmark.shield" : "desktopcomputer"
                )
            )
            switch peer.state {
            case "paired":
                blocks.append(
                    button("\(Block.islandKdePingPrefix)\(peer.deviceId)", .plain("Ping \(peer.name)"))
                )
                blocks.append(
                    button("\(Block.islandKdeRingPrefix)\(peer.deviceId)", .plain("Ring \(peer.name)"))
                )
                blocks.append(
                    button("\(Block.islandKdeShareFilePrefix)\(peer.deviceId)", .plain("Send File to \(peer.name)…"))
                )
                blocks.append(
                    button("\(Block.islandKdeShareUrlPrefix)\(peer.deviceId)", .plain("Send Copied URL to \(peer.name)"))
                )
                blocks.append(
                    button("\(Block.islandKdePushClipboardPrefix)\(peer.deviceId)", .plain("Push Clipboard to \(peer.name)"))
                )
                blocks.append(
                    button("\(Block.islandKdeUnpairPrefix)\(peer.deviceId)", .plain("Unpair \(peer.name)"))
                )
            case "requested_by_peer":
                blocks.append(
                    button(
                        "\(Block.islandKdePairAcceptPrefix)\(peer.deviceId)",
                        .plain("Accept \(peer.name)"),
                        style: .prominent
                    )
                )
                blocks.append(
                    button("\(Block.islandKdePairRejectPrefix)\(peer.deviceId)", .plain("Reject \(peer.name)"))
                )
            default:
                blocks.append(
                    button("\(Block.islandKdePairRequestPrefix)\(peer.deviceId)", .plain("Pair \(peer.name)"))
                )
            }
        }
        return blocks
    }

    // MARK: - Live Status Blocks

    private static func liveStatusBlocks(_ state: State, now: Date) -> [UIBlock] {
        var blocks: [UIBlock] = []
        let agentSubtitle: String
        switch (state.tailscaleAddress, state.settings.allowLan ? state.lanAddress : nil) {
        case (let ts?, let lan?):
            agentSubtitle = "Tailscale \(ts):7411 · LAN \(lan):7411"
        case (let ts?, nil):
            agentSubtitle = "Tailscale \(ts):7411"
        case (nil, let lan?):
            agentSubtitle = "LAN \(lan):7411 · Tailscale not connected"
        case (nil, nil):
            agentSubtitle = "Loopback 127.0.0.1:7411 · Tailscale not connected"
        }
        blocks.append(
            row(
                Block.statusAgent,
                .plain(state.snapshot.agentLine),
                subtitle: .plain(agentSubtitle),
                icon: state.snapshot.state.isHealthy ? "waveform.path.ecg" : "exclamationmark.triangle"
            )
        )

        let paired = state.snapshot.health?.paired ?? state.isPairedOnDisk
        let phoneTitle = state.snapshot.phoneLine(now: now)
            ?? (paired ? "Phone paired (Mac helper offline)" : "No phone paired")
        let phoneSubtitle: String?
        if let tools = state.snapshot.phone?.tools, state.snapshot.phone?.connected == true {
            phoneSubtitle = tools.isEmpty
                ? "Phone bridge connected"
                : "\(tools.count) phone tool\(tools.count == 1 ? "" : "s") ready on /mcp/phone"
        } else {
            phoneSubtitle = nil
        }
        let phoneIcon: String
        if state.snapshot.phone?.connected == true {
            phoneIcon = "iphone.radiowaves.left.and.right"
        } else if paired {
            phoneIcon = "iphone"
        } else {
            phoneIcon = "iphone.slash"
        }
        blocks.append(
            row(
                Block.statusPhone,
                .plain(phoneTitle),
                subtitle: phoneSubtitle.map(UIText.plain),
                icon: phoneIcon
            )
        )

        if state.snapshot.phone?.connected == true,
           let telemetry = state.snapshot.phone?.telemetrySummary
        {
            blocks.append(
                row(
                    Block.statusPhoneTelemetry,
                    .plain("Phone battery & network"),
                    subtitle: .plain(telemetry),
                    icon: state.snapshot.phone?.battery?.charging == true ? "battery.100percent.bolt" : "battery.100percent"
                )
            )
        }

        if let update = state.snapshot.phoneUpdateLine {
            blocks.append(
                row(
                    Block.statusPhoneUpdate,
                    .plain(update),
                    icon: "arrow.down.circle"
                )
            )
        }

        if let tailnetWarning = state.snapshot.tailnetLine {
            blocks.append(
                row(
                    Block.statusTailnet,
                    .plain(tailnetWarning),
                    icon: "wifi.exclamationmark"
                )
            )
        }

        let notifyTitle: String
        if let line = state.snapshot.notificationsLine {
            notifyTitle = line
        } else if state.settings.notificationsConfigured {
            notifyTitle = state.notifyEnabled ? "Push notifications on" : "Push notifications off"
        } else {
            notifyTitle = "Push notifications not set up"
        }
        let notifySubtitle = state.settings.notificationsConfigured
            ? "Topic: \(state.settings.ntfyTopic)"
            : nil
        blocks.append(
            row(
                Block.statusNotifications,
                .plain(notifyTitle),
                subtitle: notifySubtitle.map(UIText.plain),
                icon: state.notifyEnabled && state.settings.notificationsConfigured ? "bell.badge" : "bell.slash"
            )
        )

        blocks.append(
            row(
                Block.statusClaudeHook,
                .plain(
                    state.permissionHookInstalled
                        ? "Claude Code permission prompts go to phone"
                        : "Claude Code permission hook off"
                ),
                subtitle: .plain("Waits up to \(state.settings.clampedPermissionWaitSeconds)s before Mac dialog"),
                icon: state.permissionHookInstalled ? "checkmark.shield" : "shield.slash"
            )
        )

        return blocks
    }

    // MARK: - Pairing Blocks (Shared by Island and Settings)

    private static func pairingBlocks(
        _ state: State,
        qrButtonID: String,
        dismissQRButtonID: String,
        codeFieldID: String,
        codeButtonID: String,
        askUnpairID: String,
        confirmUnpairID: String,
        cancelUnpairID: String
    ) -> [UIBlock] {
        let canQRPair = state.tailscaleAddress != nil || (state.settings.allowLan && state.lanAddress != nil)
        var blocks: [UIBlock] = [
            heading(.plain("Pair a Phone")),
            button(
                qrButtonID,
                .plain(state.activeQR != nil ? "New QR Code" : "Pair with QR Code"),
                style: .prominent,
                enabled: canQRPair
            ),
        ]

        if !canQRPair {
            let msg = state.settings.allowLan
                ? "Connect Tailscale or Wi-Fi on this Mac to pair with a QR code, or enter the 6-digit code shown on the phone below."
                : "Connect Tailscale on this Mac (or enable LAN mode in General) to pair with a QR code, or enter the 6-digit code shown on the phone below."
            blocks.append(
                text(
                    .plain(msg),
                    style: .caption
                )
            )
        }

        if let qr = state.activeQR {
            blocks.append(
                image(
                    qr.pngDataURL,
                    alt: .plain("Pairing QR code for \(qr.url.absoluteString)"),
                    height: 200
                )
            )
            blocks.append(
                text(
                    .plain("Scan with your phone's camera (\(qr.address) · code \(qr.code)). Open the link, tap Open in Vitruvian Remote, then confirm on the phone."),
                    style: .caption
                )
            )
            blocks.append(
                button(
                    dismissQRButtonID,
                    .plain("Hide QR Code")
                )
            )
        }

        blocks.append(
            field(
                codeFieldID,
                title: .plain("Or enter the 6-digit code shown on the phone"),
                value: state.pairCodeDraft,
                placeholder: .plain("482917")
            )
        )
        blocks.append(
            button(
                codeButtonID,
                .plain("Pair with 6-Digit Code")
            )
        )

        let paired = (state.snapshot.health?.paired == true) || state.isPairedOnDisk
        if paired {
            if state.confirmingUnpair {
                blocks.append(
                    text(
                        .plain("Unpairing issues a new bearer token so every previously paired phone must pair again."),
                        style: .caption
                    )
                )
                blocks.append(
                    button(
                        confirmUnpairID,
                        .plain("Unpair All Phones"),
                        style: .destructive
                    )
                )
                blocks.append(
                    button(
                        cancelUnpairID,
                        .plain("Cancel")
                    )
                )
            } else {
                blocks.append(
                    button(
                        askUnpairID,
                        .plain("Unpair All Phones…")
                    )
                )
            }
        }

        return blocks
    }

    // MARK: - Settings Sections

    private static func generalSectionBlocks(_ state: State, now: Date) -> [UIBlock] {
        var blocks: [UIBlock] = []
        if state.role == .activeChosen {
            blocks.append(heading(.plain("Which Vitruvian Remote")))
            blocks.append(
                row(
                    "activeDoorRow",
                    .plain("Using the Vitruvian extension"),
                    subtitle: .plain("The standalone setup is quiet so only one Mac helper runs on port 7411."),
                    icon: "puzzlepiece.extension"
                )
            )
            blocks.append(
                button(
                    Block.copyFromStandaloneNow,
                    .plain("Copy Settings & Pairing from Standalone Setup")
                )
            )
            blocks.append(
                button(
                    Block.switchToStandaloneApp,
                    .plain("Use the Standalone App Instead")
                )
            )
            blocks.append(divider())
            blocks.append(heading(.plain("Commands")))
            blocks.append(
                button(
                    Block.islandRefreshCommands,
                    .plain("Refresh Commands")
                )
            )
            for cmd in state.macCommands.commands.prefix(3) {
                blocks.append(
                    button(
                        "\(Block.islandRunMacCommandPrefix)\(cmd.id)",
                        .plain("Mac: \(cmd.name)")
                    )
                )
            }
            for cmd in state.phoneCommands.commands.prefix(3) {
                blocks.append(
                    button(
                        "\(Block.islandRunPhoneCommandPrefix)\(cmd.id)",
                        .plain("Phone: \(cmd.name)")
                    )
                )
            }
            blocks += kdeConnectLanBlocks(state)
            blocks.append(divider())
        }

        blocks.append(heading(.plain("Mac Helper & Network")))
        blocks += liveStatusBlocks(state, now: now)
        blocks.append(
            toggle(
                Block.autoStartAgent,
                .plain("Keep the Mac helper running while Vitruvian is open"),
                isOn: state.settings.autoStartAgent
            )
        )
        blocks.append(
            toggle(
                Block.tailscaleEnabled,
                .plain("Listen on Tailscale IPv4 (100.64.0.0/10)"),
                isOn: state.settings.tailscale
            )
        )
        blocks.append(
            toggle(
                Block.allowLan,
                .plain("Allow local Wi-Fi / LAN connections (--lan)"),
                isOn: state.settings.allowLan
            )
        )
        blocks.append(
            field(
                Block.intervalSeconds,
                title: .plain("Metrics refresh interval (1–60 seconds)"),
                value: "\(state.settings.clampedIntervalSeconds)",
                placeholder: .plain("2")
            )
        )
        blocks.append(
            button(
                Block.restartAgent,
                .plain(state.snapshot.state.isHealthy ? "Restart Mac Helper" : "Start Mac Helper"),
                style: .prominent
            )
        )
        blocks.append(
            button(
                Block.openLog,
                .plain("Open Mac Helper Log")
            )
        )
        return blocks
    }

    private static func pairingSectionBlocks(_ state: State) -> [UIBlock] {
        var blocks = pairingBlocks(
            state,
            qrButtonID: Block.settingsPairWithQR,
            dismissQRButtonID: Block.settingsDismissQR,
            codeFieldID: Block.settingsPairCodeField,
            codeButtonID: Block.settingsPairWithCode,
            askUnpairID: Block.settingsAskUnpair,
            confirmUnpairID: Block.settingsConfirmUnpair,
            cancelUnpairID: Block.settingsCancelUnpair
        )

        blocks.append(divider())
        blocks.append(heading(.plain("Claude Code Permission Prompts")))
        blocks.append(
            toggle(
                Block.permissionHookToggle,
                .plain("Send Claude Code permission prompts to paired phone"),
                isOn: state.permissionHookInstalled
            )
        )
        blocks.append(
            field(
                Block.permissionWaitSeconds,
                title: .plain("Phone wait timeout before Mac dialog (5–140 seconds)"),
                value: "\(state.settings.clampedPermissionWaitSeconds)",
                placeholder: .plain("120")
            )
        )
        blocks.append(
            field(
                Block.formWaitSeconds,
                title: .plain("Screen wait for MCP forms and links before the Mac (10–140 seconds)"),
                value: "\(state.settings.clampedFormWaitSeconds)",
                placeholder: .plain("90")
            )
        )

        blocks.append(divider())
        blocks.append(heading(.plain("Phone MCP Bridge (/mcp/phone)")))
        let mcpSubtitle: String
        if let tools = state.snapshot.phone?.tools, state.snapshot.phone?.connected == true {
            mcpSubtitle = tools.isEmpty
                ? "Phone connected (no tools advertised)"
                : "Exposed tools: \(tools.joined(separator: ", "))"
        } else {
            mcpSubtitle = "Loopback HTTP MCP endpoint on http://127.0.0.1:7411/mcp/phone"
        }
        blocks.append(
            row(
                Block.mcpBridgeStatus,
                .plain(
                    state.snapshot.phone?.connected == true
                        ? "\(state.snapshot.phone?.device?.model ?? "Phone") bridge connected"
                        : "Phone bridge waiting for phone link"
                ),
                subtitle: .plain(mcpSubtitle),
                icon: "cable.connector.horizontal"
            )
        )
        blocks.append(
            text(.plain(state.profile.mcpAddCommand), style: .caption)
        )
        blocks.append(
            button(
                Block.copyMCPCommand,
                .plain("Copy Claude Code MCP Setup Command")
            )
        )
        return blocks
    }

    private static func notificationsSectionBlocks(_ state: State) -> [UIBlock] {
        // What the toggle turns on: its help on an app that draws help, a
        // caption above it on one that does not.
        let explained = UIText.plain(
            "Publishes high-priority push notifications to your ntfy topic when Claude Code waits on a permission prompt or an agent task needs attention."
        )
        var blocks: [UIBlock] = [heading(.plain("Push Notifications (ntfy)"))]
        if !state.offersSections {
            blocks.append(text(explained, style: .caption))
        }
        blocks += [
            toggle(
                Block.notifyEnabledToggle,
                .plain("Enable push notifications"),
                isOn: state.notifyEnabled,
                enabled: state.settings.notificationsConfigured,
                help: state.offersSections ? explained : nil
            ),
        ]
        blocks += NotifyKind.all.map { kind in
            toggle(
                Block.notifyKindTogglePrefix + kind.id,
                .plain(kind.title),
                isOn: state.notifyKinds[kind.id] ?? kind.defaultOn,
                enabled: state.settings.notificationsConfigured && state.notifyEnabled
            )
        }
        blocks += [
            field(
                Block.ntfyURL,
                title: .plain("ntfy server URL (--ntfy-url)"),
                value: state.settings.ntfyURL,
                placeholder: .plain("https://ntfy.example.dev")
            ),
            field(
                Block.ntfyTopic,
                title: .plain("ntfy topic (--ntfy-topic)"),
                value: state.settings.ntfyTopic,
                placeholder: .plain("vitruvian-remote")
            ),
            row(
                Block.ntfyTokenStatus,
                .plain(
                    state.hasNtfyToken
                        ? "ntfy bearer token saved (0600)"
                        : "No ntfy bearer token saved"
                ),
                icon: state.hasNtfyToken ? "key.fill" : "key"
            ),
            field(
                Block.ntfyTokenField,
                title: .plain("Save or replace ntfy bearer token (optional)"),
                value: "",
                placeholder: .plain("tk_..."),
                kind: .secret
            ),
        ]
        if state.hasNtfyToken {
            blocks.append(
                button(
                    Block.clearNtfyToken,
                    .plain("Clear ntfy Token"),
                    style: .destructive
                )
            )
        }
        blocks.append(divider())
        blocks.append(heading(.plain("Phone Battery Alerts")))
        blocks.append(
            toggle(
                Block.batteryAlertToggle,
                .plain("Alert on Mac when paired phone battery is low"),
                isOn: state.batteryAlert.enabled
            )
        )
        blocks.append(
            field(
                Block.batteryAlertThresholdField,
                title: .plain("Low battery threshold (5–50%)"),
                value: state.batteryThresholdDraft,
                placeholder: .plain("15")
            )
        )
        blocks.append(
            button(
                Block.saveBatteryAlertThreshold,
                .plain("Save Battery Threshold")
            )
        )
        return blocks
    }

    private static func integrationsSectionBlocks(_ state: State) -> [UIBlock] {
        var blocks: [UIBlock] = [
            heading(.plain("Command Execution & GitHub")),
            field(
                Block.execDir,
                title: .plain("Working directory for /v1/exec commands (--exec-dir)"),
                value: state.settings.execDir,
                placeholder: .plain("~/Workspace/vitruvian-core")
            ),
            field(
                Block.ghExtraRepos,
                title: .plain("Extra GitHub repositories for /v1/prs (--gh-extra-repos)"),
                value: state.settings.ghExtraRepos,
                placeholder: .plain("owner/repo1,owner/repo2")
            ),
            divider(),
            heading(.plain("Kubernetes & Prometheus")),
            field(
                Block.kubeconfig,
                title: .plain("Kubeconfig file for /v1/k8s (--kubeconfig)"),
                value: state.settings.kubeconfig,
                placeholder: .plain("~/.kube/cluster.yaml")
            ),
            field(
                Block.kubeContext,
                title: .plain("Kubeconfig context (--kube-context)"),
                value: state.settings.kubeContext,
                placeholder: .plain("default")
            ),
            field(
                Block.prometheusURL,
                title: .plain("Prometheus base URL for /v1/promql (--prometheus-url)"),
                value: state.settings.prometheusURL,
                placeholder: .plain("https://grafana.example.dev/api/datasources/proxy/uid/Prometheus")
            ),
            row(
                Block.prometheusTokenStatus,
                .plain(
                    state.hasPrometheusToken
                        ? "Prometheus bearer token saved (0600)"
                        : "No Prometheus bearer token saved"
                ),
                icon: state.hasPrometheusToken ? "key.fill" : "key"
            ),
            field(
                Block.prometheusTokenField,
                title: .plain("Save or replace Prometheus bearer token (optional)"),
                value: "",
                placeholder: .plain("glsa_..."),
                kind: .secret
            ),
        ]
        if state.hasPrometheusToken {
            blocks.append(
                button(
                    Block.clearPrometheusToken,
                    .plain("Clear Prometheus Token"),
                    style: .destructive
                )
            )
        }
        blocks.append(divider())
        blocks.append(heading(.plain("Continuity")))
        blocks.append(
            toggle(
                Block.clipboardSyncToggle,
                .plain("Auto-sync Mac clipboard to paired phone"),
                isOn: state.settings.clipboardSyncEnabled
            )
        )
        blocks.append(
            toggle(
                Block.phoneBannersToggle,
                .plain("Show phone notifications on this Mac; clicking one opens it in the phone mirror"),
                isOn: state.settings.phoneBanners
            )
        )
        blocks.append(
            toggle(
                Block.pauseOnCallToggle,
                .plain("Pause Mac media on incoming phone call (--pause-on-call)"),
                isOn: state.settings.pauseOnCall
            )
        )
        blocks.append(
            toggle(
                Block.callMuteMacToggle,
                .plain("Mute Mac audio on incoming phone call"),
                isOn: state.appRules.callMuteMac
            )
        )
        blocks.append(
            toggle(
                Block.kdeconnectLanToggle,
                .plain("KDE Connect LAN interop (opt-in, --kdeconnect-lan)"),
                isOn: state.settings.kdeconnectLanEnabled
            )
        )
        blocks.append(divider())
        blocks.append(heading(.plain("Per-App Auto-Rules")))
        if state.appRules.rules.isEmpty {
            blocks.append(
                text(
                    .plain("No per-app rules configured yet. Add an Android package name below to suppress mirroring, auto-pause Mac media, or mute Mac audio."),
                    style: .caption
                )
            )
        } else {
            for rule in state.appRules.rules {
                let flags = [
                    rule.mirror ? "Mirror" : "Suppressed",
                    rule.pauseMacMedia ? "Pause media" : nil,
                    rule.muteMac ? "Mute Mac" : nil,
                ]
                .compactMap { $0 }
                .joined(separator: " · ")
                blocks.append(
                    row(
                        "ruleRow_\(rule.package)",
                        .plain(rule.package),
                        subtitle: .plain(flags),
                        icon: rule.mirror ? "app.badge" : "bell.slash"
                    )
                )
                blocks.append(
                    button(
                        "\(Block.deleteRulePrefix)\(rule.package)",
                        .plain("Remove \(rule.package)"),
                        style: .destructive
                    )
                )
            }
        }
        blocks.append(
            field(
                Block.rulePackageField,
                title: .plain("Android package name"),
                value: state.rulePackageDraft,
                placeholder: .plain("com.slack")
            )
        )
        blocks.append(
            toggle(
                Block.ruleMirrorToggle,
                .plain("Mirror notifications to Mac"),
                isOn: state.ruleMirrorDraft
            )
        )
        blocks.append(
            toggle(
                Block.rulePauseMediaToggle,
                .plain("Pause Mac media when notification arrives"),
                isOn: state.rulePauseMediaDraft
            )
        )
        blocks.append(
            toggle(
                Block.ruleMuteMacToggle,
                .plain("Mute Mac audio when notification arrives"),
                isOn: state.ruleMuteMacDraft
            )
        )
        blocks.append(
            button(
                Block.saveAppRule,
                .plain("Save App Rule"),
                style: .prominent
            )
        )
        blocks.append(divider())
        blocks.append(heading(.plain("Files")))
        blocks.append(
            row(
                Block.commandsConfigPath,
                .plain("Allow-listed commands config"),
                trailing: .plain(
                    state.profile.configDirURL
                        .appendingPathComponent("commands.json")
                        .path
                )
            )
        )
        blocks.append(
            row(
                Block.settingsFilePath,
                .plain("Settings file"),
                trailing: .plain(state.profile.settingsURL.path)
            )
        )
        blocks.append(
            row(
                Block.configDirPath,
                .plain("Credentials & pairing directory"),
                trailing: .plain(state.profile.configDirURL.path)
            )
        )
        blocks.append(
            row(
                Block.logFilePath,
                .plain("Mac helper log file"),
                trailing: .plain(state.profile.logURL.path)
            )
        )
        return blocks
    }

    // MARK: - SMS Window Panel

    public static func parseSmsRecipients(_ raw: String) -> [String] {
        var seen = Set<String>()
        var out: [String] = []
        for piece in raw.split(whereSeparator: { $0 == "," || $0 == ";" }) {
            let trimmed = piece.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty, seen.insert(trimmed).inserted {
                out.append(trimmed)
            }
        }
        return out
    }

    public static func smsPage(_ state: State) -> UITree {
        var blocks: [UIBlock] = []
        if let notice = state.notice, !notice.isEmpty {
            blocks.append(text(.plain(notice), style: .caption))
            blocks.append(divider())
        }
        guard state.snapshot.phone?.connected == true else {
            blocks.append(heading(.plain("Messages (SMS)")))
            blocks.append(
                text(
                    .plain("Connect your paired phone over Phone Bridge to view threads, search contacts, and send SMS."),
                    style: .caption
                )
            )
            blocks.append(button(Block.smsRefreshThreads, .plain("Refresh")))
            return UITree(blocks: blocks)
        }

        blocks.append(heading(.plain("Recipient & Contacts")))
        let composerPreview = state.smsAttachmentDraft?.previewDataURL
        let reservedComposerBytes = min(composerPreview?.utf8.count ?? 0, SmsImagePreview.maxPreviewBase64Bytes + 64)
        var remainingMessageImageBytes = max(0, SmsImagePreview.maxPageInlineImageBytes - reservedComposerBytes)
        var imageBlockFallbacks: [(index: Int, label: String)] = []
        blocks.append(
            field(
                Block.smsContactQuery,
                title: .plain("Search contacts"),
                value: state.contactQueryDraft,
                placeholder: .plain("Name or phone number…"),
                submitTitle: state.offersComposer ? .plain("Search") : nil
            )
        )
        blocks.append(button(Block.smsExportContactsVCard, .plain("Export Contacts (.vcf)")))
        for (index, contact) in state.contacts.prefix(4).enumerated() {
            let numberLabel = contact.numbers.first ?? ""
            blocks.append(
                row(
                    "\(Block.smsPickContactPrefix)\(index)",
                    .plain(contact.name),
                    subtitle: numberLabel.isEmpty ? nil : .plain(numberLabel),
                    icon: "person.circle"
                )
            )
        }
        blocks.append(
            field(
                Block.smsRecipientField,
                title: .plain("To (phone number, comma-separated for group MMS)"),
                value: state.smsRecipientDraft,
                placeholder: .plain("+15551234567, +15559876543")
            )
        )
        let parsedRecipients = parseSmsRecipients(state.smsRecipientDraft)
        if parsedRecipients.count > 1 {
            blocks.append(
                text(
                    .plain("Group MMS: \(parsedRecipients.count) recipients (\(parsedRecipients.joined(separator: ", ")))"),
                    style: .caption
                )
            )
        }

        blocks.append(divider())
        blocks.append(heading(.plain("Recent Threads")))
        blocks.append(button(Block.smsRefreshThreads, .plain("Refresh Threads")))
        if state.smsThreads.isEmpty {
            blocks.append(text(.plain("No SMS threads loaded yet."), style: .caption))
        } else {
            for (index, thread) in state.smsThreads.prefix(6).enumerated() {
                let isSelected = state.selectedSmsThreadId == thread.threadId
                let title = isSelected ? "● \(thread.displayTitle)" : thread.displayTitle
                let badgeText: UIText? = thread.unreadCount > 0 ? .plain("\(thread.unreadCount)") : nil
                blocks.append(
                    row(
                        "\(Block.smsSelectThreadPrefix)\(index)",
                        .plain(title),
                        subtitle: thread.snippet.isEmpty ? nil : .plain(thread.snippet),
                        icon: "bubble.left.and.bubble.right",
                        trailing: badgeText
                    )
                )
            }
        }

        if let selectedId = state.selectedSmsThreadId {
            let selectedThread = state.smsThreads.first(where: { $0.threadId == selectedId })
            let title = selectedThread?.displayTitle ?? "Conversation"
            blocks.append(divider())
            blocks.append(heading(.plain(title)))
            if let addrs = selectedThread?.resolvedAddresses, addrs.count > 1 {
                blocks.append(
                    text(.plain("Group participants: \(addrs.joined(separator: ", "))"), style: .caption)
                )
            }
            if state.smsMessages.isEmpty {
                blocks.append(text(.plain("No messages in this thread."), style: .caption))
            } else {
                for msg in state.smsMessages.suffix(12) {
                    let senderLabel: String
                    if msg.isOutgoing {
                        senderLabel = "You"
                    } else if !msg.address.isEmpty {
                        senderLabel = msg.address
                    } else {
                        senderLabel = title.isEmpty ? "Sender" : title
                    }
                    let displayBody = msg.body.isEmpty && !(msg.mmsParts ?? []).isEmpty ? "[MMS]" : msg.body
                    if state.offersMessages {
                        blocks.append(
                            message(
                                sender: .plain(senderLabel),
                                text: .plain(displayBody),
                                timestamp: msg.date.isEmpty ? nil : .plain(msg.date),
                                outgoing: msg.isOutgoing
                            )
                        )
                    } else {
                        blocks.append(
                            row(
                                nil,
                                .plain("\(senderLabel): \(displayBody)"),
                                subtitle: msg.date.isEmpty ? nil : .plain(msg.date)
                            )
                        )
                    }
                    for part in msg.mmsParts ?? [] {
                        if part.isImage {
                            if let partId = part.partId,
                               let attachment = state.smsAttachmentsByPartId[partId]
                            {
                                if let preview = attachment.previewDataURL,
                                   preview.utf8.count <= remainingMessageImageBytes
                                {
                                    let idx = blocks.count
                                    blocks.append(
                                        image(
                                            preview,
                                            alt: .plain("MMS image from \(senderLabel)"),
                                            height: 140
                                        )
                                    )
                                    imageBlockFallbacks.append(
                                        (idx, "Image attachment (\(part.mime)) (preview omitted for panel size)")
                                    )
                                    remainingMessageImageBytes -= preview.utf8.count
                                } else {
                                    blocks.append(
                                        text(.plain("Image attachment (\(part.mime)) (preview omitted for panel size)"), style: .caption)
                                    )
                                }
                            } else {
                                blocks.append(
                                    text(.plain("Image attachment (\(part.mime))"), style: .caption)
                                )
                            }
                        } else if part.mime != "text/plain" && part.mime != "application/smil" {
                            blocks.append(
                                text(.plain("Attachment: \(part.mime)"), style: .caption)
                            )
                        }
                    }
                }
            }
        }

        blocks.append(divider())
        blocks.append(heading(.plain("Compose SMS / MMS")))
        blocks.append(
            field(
                Block.smsComposerBody,
                title: .plain("Message"),
                value: state.smsBodyDraft,
                placeholder: .plain("Write a text message…"),
                submitTitle: state.offersComposer ? .plain("Review") : nil
            )
        )
        blocks.append(button(Block.smsAttachImage, .plain("Attach Image…")))
        if let attachment = state.smsAttachmentDraft {
            if let preview = attachment.previewDataURL,
               preview.utf8.count <= SmsImagePreview.maxPreviewBase64Bytes + 64
            {
                let idx = blocks.count
                blocks.append(
                    image(
                        preview,
                        alt: .plain("Attached image \(attachment.filename)"),
                        height: 100
                    )
                )
                imageBlockFallbacks.append((idx, "Attached image preview omitted (\(attachment.mime))"))
            } else {
                blocks.append(
                    text(.plain("Attached image preview unavailable (\(attachment.mime))"), style: .caption)
                )
            }
            blocks.append(
                text(
                    .plain("Attached: \(attachment.filename) (\(attachment.bytes) bytes · \(attachment.mime))"),
                    style: .caption
                )
            )
            blocks.append(button(Block.smsClearAttachment, .plain("Remove Attached Image"), style: .destructive))
        }
        if state.smsConfirmingSend {
            let targets = parsedRecipients.isEmpty
                ? [state.smsRecipientDraft.trimmingCharacters(in: .whitespacesAndNewlines)].filter { !$0.isEmpty }
                : parsedRecipients
            let targetLabel = targets.joined(separator: ", ")
            let trimmedBody = state.smsBodyDraft.trimmingCharacters(in: .whitespacesAndNewlines)
            let preview = trimmedBody.isEmpty ? "[image attachment]" : String(trimmedBody.prefix(80))
            let kindLabel = (targets.count > 1 || state.smsAttachmentDraft != nil) ? "MMS" : "SMS"
            let mediaNote = state.smsAttachmentDraft.map { " + \($0.filename)" } ?? ""
            blocks.append(
                text(
                    .plain("Confirm sending \(kindLabel) to \(targetLabel): \"\(preview)\"\(mediaNote) (phone approval or open trust window required)."),
                    style: .caption
                )
            )
            blocks.append(button(Block.smsConfirmSend, .plain("Send \(kindLabel) Now"), style: .prominent))
            blocks.append(button(Block.smsCancelSend, .plain("Cancel")))
        } else {
            blocks.append(button(Block.smsReviewSend, .plain("Review & Send…"), style: .prominent))
        }

        let tree = UITree(blocks: blocks)
        let treeEncoder = JSONEncoder()
        treeEncoder.outputFormatting = [.withoutEscapingSlashes]
        if !imageBlockFallbacks.isEmpty,
           let encoded = try? treeEncoder.encode(tree),
           encoded.count > UILimits.maxTreeBytes
        {
            var trimmed = blocks
            for fallback in imageBlockFallbacks {
                trimmed[fallback.index] = text(.plain(fallback.label), style: .caption)
                let candidate = UITree(blocks: trimmed)
                if let data = try? treeEncoder.encode(candidate), data.count <= UILimits.maxTreeBytes {
                    return candidate
                }
            }
            return UITree(blocks: trimmed)
        }
        return tree
    }

    // MARK: - Phone Files (SAF) Window Panel

    public static func phoneFilesPage(_ state: State) -> UITree {
        var blocks: [UIBlock] = []
        if let notice = state.notice, !notice.isEmpty {
            blocks.append(text(.plain(notice), style: .caption))
            blocks.append(divider())
        }
        guard state.snapshot.phone?.connected == true else {
            blocks.append(heading(.plain("Phone Files (SAF)")))
            blocks.append(
                text(
                    .plain("Connect your paired phone over Phone Bridge to browse shared SAF folders."),
                    style: .caption
                )
            )
            blocks.append(button(Block.filesRefreshRoots, .plain("Refresh")))
            return UITree(blocks: blocks)
        }

        blocks.append(heading(.plain("Shared Folders (SAF)")))
        blocks.append(button(Block.filesRefreshRoots, .plain("Refresh Shared Folders")))
        if state.phoneSafRoots.isEmpty {
            blocks.append(
                text(
                    .plain("No phone folders shared yet. Open Settings -> Phone Bridge on your phone to grant a folder via SAF."),
                    style: .caption
                )
            )
            return UITree(blocks: blocks)
        }

        for root in state.phoneSafRoots.prefix(6) {
            let selected = state.selectedSafRootId == root.rootId
            blocks.append(
                row(
                    "\(Block.filesSelectRootPrefix)\(root.rootId)",
                    .plain(selected ? "● \(root.displayName)" : root.displayName),
                    subtitle: .plain(root.writable ? "Read & write · \(root.rootId)" : "Read only · \(root.rootId)"),
                    icon: "folder"
                )
            )
        }

        if let activeRootId = state.selectedSafRootId,
           let activeRoot = state.phoneSafRoots.first(where: { $0.rootId == activeRootId })
        {
            blocks.append(divider())
            let locationLabel = state.currentSafPath.isEmpty
                ? activeRoot.displayName
                : "\(activeRoot.displayName)/\(state.currentSafPath)"
            blocks.append(heading(.plain(locationLabel)))
            if !state.currentSafPath.isEmpty {
                blocks.append(button(Block.filesGoUp, .plain("Up One Folder")))
            }
            if activeRoot.writable {
                blocks.append(button(Block.filesUploadFile, .plain("Upload File to Folder…"), style: .prominent))
            }
            if state.phoneSafEntries.isEmpty {
                blocks.append(text(.plain("This folder is empty."), style: .caption))
            } else {
                for entry in state.phoneSafEntries.prefix(12) {
                    let relPath = state.currentSafPath.isEmpty
                        ? entry.name
                        : "\(state.currentSafPath)/\(entry.name)"
                    if entry.isDir {
                        blocks.append(
                            row(
                                "\(Block.filesOpenDirPrefix)\(entry.name)",
                                .plain(entry.name),
                                subtitle: .plain("Folder"),
                                icon: "folder.fill"
                            )
                        )
                    } else {
                        blocks.append(
                            row(
                                nil,
                                .plain(entry.name),
                                subtitle: .plain("\(entry.size) bytes · \(entry.mime)"),
                                icon: "doc"
                            )
                        )
                        blocks.append(
                            button("\(Block.filesDownloadPrefix)\(entry.name)", .plain("Save Copy to Downloads"))
                        )
                        if activeRoot.writable {
                            if state.confirmingSafDeletePath == relPath {
                                blocks.append(
                                    button(
                                        "\(Block.filesConfirmDeletePrefix)\(entry.name)",
                                        .plain("Confirm Delete \(entry.name)"),
                                        style: .destructive
                                    )
                                )
                                blocks.append(button(Block.filesCancelDelete, .plain("Cancel")))
                            } else {
                                blocks.append(
                                    button(
                                        "\(Block.filesAskDeletePrefix)\(entry.name)",
                                        .plain("Delete \(entry.name)"),
                                        style: .destructive
                                    )
                                )
                            }
                        }
                    }
                }
            }
        }

        return UITree(blocks: blocks)
    }
}
