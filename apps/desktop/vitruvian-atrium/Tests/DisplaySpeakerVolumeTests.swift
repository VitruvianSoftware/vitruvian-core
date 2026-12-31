// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import CoreAudio
import CoreGraphics
import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices

/// The speakers built into a monitor: the pure rules in `BrightnessSupport`,
/// and the production `BrightnessService` discovering them, queueing changes
/// and routing the sound output, over a scripted desk whose monitor answers
/// the MCCS audio controls. No monitor or audio device is touched.
enum DisplaySpeakerVolumeTests {
    private typealias Rig = BrightnessRig
    private typealias Device = BrightnessService.SoundOutput.Device

    private static let id: CGDirectDisplayID = 7
    /// A started service with its speakers on, over one external monitor
    /// whose speakers sit at `level`. `muted` nil is a monitor without a
    /// mute control of its own.
    private static func desk(level: UInt16 = 40, maximum: UInt16 = 100, muted: Bool? = false,
                             unmutedReads: UInt16 = BrightnessSupport.audioUnmutedValue,
                             muteImageByte: UInt8 = 0, muteMaximum: UInt16 = 2,
                             mccsVersion: UInt16? = nil, behindConverter: Bool = false,
                             registryEntryID: UInt64? = 1, keys: Bool = false)
        -> (Rig.Desk, BrightnessService, Rig.Display, Rig.Monitor) {
        let desk = Rig.Desk()
        desk.defaults.set(true, forKey: DefaultsKey.displayVolumeEnabled)
        desk.defaults.set(keys, forKey: DefaultsKey.displayVolumeKeysEnabled)
        let monitor = Rig.Monitor(current: 50)
        monitor.speakerLevel = level
        monitor.speakerMaximum = maximum
        monitor.speakerMuted = muted
        monitor.speakerUnmutedReads = unmutedReads
        monitor.speakerMuteImageByte = muteImageByte
        monitor.speakerMuteMaximum = muteMaximum
        monitor.mccsVersion = mccsVersion
        monitor.behindConverter = behindConverter
        let display = Rig.Display(id: id, monitor: monitor)
        display.registryEntryID = registryEntryID
        desk.displays = [display]
        desk.screenNames = [id: "Monitor A"]
        let service = BrightnessService(environment: desk.environment)
        service.start()
        desk.drain()
        return (desk, service, display, monitor)
    }

    private static func audio(_ service: BrightnessService) -> BrightnessDisplay.Audio? {
        service.displays.first { $0.id == id }?.audio
    }

    private static func near(_ value: Double?, _ expected: Double) -> Bool {
        value.map { abs($0 - expected) < 0.0001 } ?? false
    }

    /// A monitor's speakers for `applySpeakerChange`: every read and write the
    /// transaction makes, against a level, a range and an optional mute.
    final class ScriptedSpeakers {
        var raw: UInt16
        var maximum: UInt16 = 100
        var muted: Bool?
        var ignoresLevel = false
        var levelOnUnmute: UInt16?
        /// What the mute control reads while unmuted: 2 by the standard, 0 on
        /// monitors such as the Samsung S34C65xT that latch silent at zero.
        let unmutedReads: UInt16
        var muteImageByte: UInt8 = 0
        var muteMaximum: UInt16 = 2
        var muteVersion: UInt16?
        var rejectUnmute = false
        var rejectMute = false
        /// Whether an unmute could be checked afterwards.
        var answersUnmuteCheck = true
        var writes: [String] = []
        /// An unmute still owed after leaving zero, as the service keeps it
        /// per connection between changes.
        var needsUnmute = false
        var confirmedZeroUnmute = false
        /// Read from the mute control when the monitor was found, as the
        /// service probes it.
        let hasNativeMute: Bool
        let unmutesLeavingZero: Bool

        init(raw: UInt16, maximum: UInt16 = 100, muted: Bool?, unmutedReads: UInt16 = 2,
             muteImageByte: UInt8 = 0, muteMaximum: UInt16 = 2, muteVersion: UInt16? = nil) {
            self.raw = raw
            self.maximum = maximum
            self.muted = muted
            self.unmutedReads = unmutedReads
            self.muteImageByte = muteImageByte
            self.muteMaximum = muteMaximum
            self.muteVersion = muteVersion
            let reply = muted.map { UInt16(muteImageByte) << 8 | ($0 ? BrightnessSupport.audioMutedValue : unmutedReads) }
            hasNativeMute = reply.flatMap {
                BrightnessSupport.muteReply(current: $0, maximum: muteMaximum, mccsVersion: muteVersion)
            } != nil
            unmutesLeavingZero = reply.map {
                BrightnessSupport.unmutesLeavingZero(muteReply: $0, maximum: muteMaximum, mccsVersion: muteVersion)
            } ?? false
        }

        @discardableResult
        func apply(_ change: BrightnessSupport.SpeakerChange,
                   settings: MonitorVolumeKeySettings = MonitorVolumeKeySettings(),
                   unmuteCeiling: ((UInt16) -> UInt16)? = nil)
            -> (level: BrightnessSupport.SpeakerLevel, muted: Bool?)? {
            BrightnessSupport.applySpeakerChange(change, hasNativeMute: hasNativeMute,
                unmutesLeavingZero: unmutesLeavingZero, muteVersion: muteVersion, keySettings: settings,
                unmuteCeiling: unmuteCeiling ?? settings.ceiling(for:),
                canVerifyUnmute: { self.answersUnmuteCheck }, needsUnmute: &needsUnmute,
                confirmedZeroUnmute: &confirmedZeroUnmute,
                read: { code in
                    if code == BrightnessSupport.audioVolumeCode { return (self.raw, self.maximum) }
                    guard let muted = self.muted else { return nil }
                    let audio = muted ? BrightnessSupport.audioMutedValue : self.unmutedReads
                    return (UInt16(self.muteImageByte) << 8 | audio, self.muteMaximum)
                }, write: { code, value in
                    if code == BrightnessSupport.audioMuteCode, value == BrightnessSupport.audioUnmutedValue,
                       self.rejectUnmute { return nil }
                    if code == BrightnessSupport.audioMuteCode, value == BrightnessSupport.audioMutedValue,
                       self.rejectMute { return nil }
                    if code == BrightnessSupport.audioVolumeCode {
                        self.writes.append("volume:\(value)")
                        if !self.ignoresLevel { self.raw = value }
                    } else {
                        self.writes.append(value == BrightnessSupport.audioMutedValue ? "mute:on" : "mute:off")
                        self.muted = value == BrightnessSupport.audioMutedValue
                        if self.muted == false, let restored = self.levelOnUnmute { self.raw = restored }
                    }
                    return value
                })
        }
    }

    static func run(_ suite: TestSuite) {
        replyChecks(suite)
        keyChecks(suite)
        rememberedPathChecks(suite)
        transactionChecks(suite)
        discoveryChecks(suite)
        muteDiscoveryChecks(suite)
        queueChecks(suite)
        sliderFeedbackChecks(suite)
        sliderEndpointChangeChecks(suite)
        routingChecks(suite)
        settingChecks(suite)
    }

    // MARK: - Pure rules

    private static func replyChecks(_ suite: TestSuite) {
        suite.expect(BrightnessSupport.audioReply(current: 50, maximum: 100) == 0.5
                     && BrightnessSupport.audioReply(current: 100, maximum: 100) == 1,
                     "a volume reply is read against its own maximum")
        suite.expect(BrightnessSupport.audioReply(current: 5, maximum: 0) == nil
                     && BrightnessSupport.audioReply(current: 255, maximum: 100) == nil,
                     "an empty or impossible range never becomes a usable volume")
        var rejected: [UInt8] = [0x6e, 0x88, 0x02, 0x01, 0x62, 0, 0, 100, 0, 80]
        rejected.append(rejected.reduce(UInt8(0x50)) { $0 ^ $1 })
        suite.expect(BrightnessSupport.parseReply(rejected, code: 0x62) == nil,
                     "an unsupported VCP reply cannot confirm a level even with a correct checksum")

        suite.expect(BrightnessSupport.muteReply(current: 1, maximum: 2) == true
                     && BrightnessSupport.muteReply(current: 2, maximum: 2) == false,
                     "only the two MCCS mute values read as muted or unmuted")
        suite.expect(BrightnessSupport.muteReply(current: 0, maximum: 2) == nil
                     && BrightnessSupport.muteReply(current: 3, maximum: 100) == nil
                     && BrightnessSupport.muteReply(current: 1, maximum: 1) == nil,
                     "any other mute value is not a mute control")
        suite.expect(BrightnessSupport.muteDeviceValue(true) == BrightnessSupport.audioMutedValue
                     && BrightnessSupport.muteDeviceValue(false) == BrightnessSupport.audioUnmutedValue,
                     "mute writes use the MCCS values")

        suite.expect(BrightnessSupport.isDisplayAudioTransport(kAudioDeviceTransportTypeHDMI)
                     && BrightnessSupport.isDisplayAudioTransport(kAudioDeviceTransportTypeDisplayPort)
                     && !BrightnessSupport.isDisplayAudioTransport(kAudioDeviceTransportTypeBuiltIn)
                     && !BrightnessSupport.isDisplayAudioTransport(kAudioDeviceTransportTypeBluetooth),
                     "only HDMI and DisplayPort outputs can belong to a monitor")
        suite.expect(BrightnessSupport.displayOwnsOutputVolume(
                        transport: kAudioDeviceTransportTypeHDMI, outputHasSettableVolume: false)
                     && !BrightnessSupport.displayOwnsOutputVolume(
                        transport: kAudioDeviceTransportTypeHDMI, outputHasSettableVolume: true)
                     && !BrightnessSupport.displayOwnsOutputVolume(
                        transport: kAudioDeviceTransportTypeBuiltIn, outputHasSettableVolume: false),
                     "keys reach a monitor only when its output cannot take macOS volume")
        typealias Mute = BrightnessSupport
        suite.expect(Mute.monitorMuteChange(from: 0.0625, muted: false, to: 0, raises: false) == true
                     && Mute.monitorMuteChange(from: 0, muted: true, to: 0, raises: false) == nil,
                     "reaching zero mutes a monitor once, as macOS does for its own outputs")
        suite.expect(Mute.monitorMuteChange(from: 0, muted: false, to: 0.0625, raises: true) == false,
                     "leaving zero unmutes even when the last reading said unmuted, for monitors that mute themselves")
        suite.expect(Mute.monitorMuteChange(from: 0.4, muted: true, to: 0.5, raises: true) == false
                     && Mute.monitorMuteChange(from: 0.4, muted: true, to: 0.3, raises: false) == nil
                     && Mute.monitorMuteChange(from: 0.4, muted: false, to: 0.5, raises: true) == nil,
                     "a raise lifts a chosen mute, a lower leaves it, and an audible step writes no mute")
        suite.expect(Mute.monitorMuteChange(from: 0.0625, muted: nil, to: 0, raises: false) == nil
                     && Mute.monitorMuteChange(from: 0, muted: nil, to: 0.0625, raises: true) == nil,
                     "a monitor without an MCCS mute control never gets a mute write")
        let monitors: [(id: UInt32, name: String)] = [(2, "LG HDR 4K"), (3, "DELL U2720Q")]
        suite.expect(BrightnessSupport.displayForAudioOutput(deviceName: "DELL U2720Q",
                        candidates: monitors) == 3
                     && BrightnessSupport.displayForAudioOutput(deviceName: "dell u2720q",
                        candidates: monitors) == 3,
                     "the sound device is matched to its display by name, ignoring case")
        suite.expect(BrightnessSupport.displayForAudioOutput(deviceName: "LG HDR 4K Audio",
                        candidates: monitors) == 2,
                     "a device name that extends the display name still matches it")
        suite.expect(BrightnessSupport.displayForAudioOutput(deviceName: "MacBook Pro Speakers",
                        candidates: monitors) == nil
                     && BrightnessSupport.displayForAudioOutput(deviceName: "",
                        candidates: monitors) == nil,
                     "sound from another device or with no name never routes keys to a display")
        let identical: [(id: UInt32, name: String)] = [(2, "LG HDR"), (3, "LG HDR")]
        suite.expect(BrightnessSupport.displayForAudioOutput(deviceName: "LG HDR", candidates: identical) == nil
                     && BrightnessSupport.displayForAudioOutput(deviceName: "LG HDR Audio", candidates: identical) == nil
                     && BrightnessSupport.displayForAudioOutput(deviceName: "Receiver", candidates: [(2, "LG HDR")]) == nil,
                     "neither duplicate names nor an unrelated single monitor identify the selected output")
        suite.expect(BrightnessSupport.speakerService(for: 1, scores: [(1, 7, 2), (2, 7, 2)]) == nil
                     && BrightnessSupport.speakerService(for: 1, scores: [(1, 7, 2), (1, 8, 2)]) == nil
                     && BrightnessSupport.speakerService(for: 1, scores: [(1, 7, 10), (2, 7, 2)]) == 7,
                     "a speaker service needs a unique display and endpoint, while a matched connection is usable")
        var screen = BrightnessSupport.DisplayIdentity()
        screen.ioDisplayLocation = "port-a"
        screen.serialNumber = 5
        var endpointIdentity = BrightnessSupport.ServiceIdentity()
        endpointIdentity.ioDisplayLocation = "port-a"
        endpointIdentity.serialNumber = 6
        suite.expect(BrightnessSupport.matchScore(service: endpointIdentity, display: screen, requireIdentity: true) == 0
                     && BrightnessSupport.matchScore(service: endpointIdentity, display: screen) > 0,
                     "a conflicting serial on a reused port rules out audio without changing brightness assignment")
    }

    private static func keyChecks(_ suite: TestSuite) {
        func keyData(_ code: Int, state: Int, repeatBit: Int = 0) -> Int {
            (code << 16) | (state << 8) | repeatBit
        }
        suite.expect(BrightnessSupport.volumeKeyEvent(subtype: 8, data1: keyData(0, state: 10))
                        == BrightnessSupport.VolumeKeyEvent(action: .step(direction: 1),
                                                            isKeyDown: true, isRepeat: false),
                     "the volume-up key press parses as one step up")
        suite.expect(BrightnessSupport.volumeKeyEvent(subtype: 8, data1: keyData(1, state: 11))
                        == BrightnessSupport.VolumeKeyEvent(action: .step(direction: -1),
                                                            isKeyDown: false, isRepeat: false),
                     "the volume-down key release parses as one step down")
        suite.expect(BrightnessSupport.volumeKeyEvent(subtype: 8, data1: keyData(7, state: 10))
                        == BrightnessSupport.VolumeKeyEvent(action: .toggleMute,
                                                            isKeyDown: true, isRepeat: false),
                     "the mute key press parses as a mute toggle")
        suite.expect(BrightnessSupport.volumeKeyEvent(subtype: 8,
                        data1: keyData(0, state: 10, repeatBit: 1))?.isRepeat == true,
                     "a held volume key is marked as a repeat")
        suite.expect(BrightnessSupport.volumeKeyEvent(subtype: 8, data1: keyData(2, state: 10)) == nil
                     && BrightnessSupport.volumeKeyEvent(subtype: 7, data1: keyData(0, state: 10)) == nil
                     && BrightnessSupport.volumeKeyEvent(subtype: 8, data1: keyData(0, state: 7)) == nil,
                     "brightness keys, other subtypes and other states are never volume keys")

        let settings = MonitorVolumeKeySettings()
        suite.expect(settings.requestedLevel(from: 0, direction: 1, fine: false) == 1.0 / 16.0
                     && settings.requestedLevel(from: 0, direction: -1, fine: true) == -1.0 / 100.0,
                     "default monitor keys move one sixteenth, or one percent with Option and Shift")
        suite.expect(BrightnessSupport.volumeKeyFineness(option: true, shift: true,
                        commandOrControl: false) == true
                     && BrightnessSupport.volumeKeyFineness(option: false, shift: false,
                        commandOrControl: false) == false
                     && BrightnessSupport.volumeKeyFineness(option: true, shift: false,
                        commandOrControl: false) == nil
                     && BrightnessSupport.volumeKeyFineness(option: true, shift: true,
                        commandOrControl: true) == nil,
                     "Option+Shift is the fine step, Option alone and Command or Control stay with macOS")
        suite.expect(BrightnessSupport.steppedLevel(0.95, delta: 0.1) == 1
                     && BrightnessSupport.steppedLevel(0.05, delta: -0.1) == 0
                     && BrightnessSupport.steppedLevel(0.5, delta: 0.25) == 0.75,
                     "a volume step stays between silent and full")
    }

    private static func rememberedPathChecks(_ suite: TestSuite) {
        suite.expect(BrightnessSupport.updatedRememberedPaths(["a", "b"], path: "c",
                        remembered: true, limit: 2) == ["b", "c"]
                     && BrightnessSupport.updatedRememberedPaths(["a", "b"], path: "a",
                        remembered: false) == ["b"],
                     "a silent-speaker path is remembered newest and forgotten when it changes")
        suite.expect(!BrightnessSupport.shouldProbe(pathKey: "a", rememberedPaths: ["a"])
                     && BrightnessSupport.shouldProbe(pathKey: "b", rememberedPaths: ["a"])
                     && BrightnessSupport.shouldProbe(pathKey: nil, rememberedPaths: ["a"]),
                     "a remembered silent path is not probed again, and an unknown path always is")
        suite.expect(BrightnessSupport.shouldProbeLuminance(pathKey: "a", writeOnlyPaths: ["a"],
                        probesAudio: true, recheckedPaths: [])
                     && !BrightnessSupport.shouldProbeLuminance(pathKey: "a", writeOnlyPaths: ["a"],
                        probesAudio: true, recheckedPaths: ["a"])
                     && !BrightnessSupport.shouldProbeLuminance(pathKey: "a", writeOnlyPaths: ["a"],
                        probesAudio: false, recheckedPaths: [])
                     && BrightnessSupport.shouldProbeLuminance(pathKey: "b", writeOnlyPaths: ["a"],
                        probesAudio: false, recheckedPaths: [])
                     && BrightnessSupport.shouldProbeLuminance(pathKey: nil, writeOnlyPaths: ["a"],
                        probesAudio: false, recheckedPaths: []),
                     "a remembered write-only path is read again once while speakers are wanted, then trusted")
        let retryDelays = (1...3).map {
            BrightnessSupport.ddcRetryDelay(attempt: $0, probesAudio: true, repliedThisSession: true) ?? 0
        }
        suite.expect(retryDelays.allSatisfy { $0 > 0 }
                     && zip(retryDelays, retryDelays.dropFirst()).allSatisfy { $0 < $1 },
                     "a monitor that answered before is read again three times, each wait longer than the last, "
                     + "found \(retryDelays)")
        suite.expect(BrightnessSupport.ddcRetryDelay(attempt: 4, probesAudio: true, repliedThisSession: true) == nil,
                     "the write-only answer stands once the third retry fails")
        suite.expect(BrightnessSupport.ddcRetryDelay(attempt: 1, probesAudio: false, repliedThisSession: true) == nil
                     && BrightnessSupport.ddcRetryDelay(attempt: 1, probesAudio: true, repliedThisSession: false) == nil,
                     "a failed read is retried only while speakers are wanted and the monitor answered this session")
        suite.expect(BrightnessSupport.rescansForVolumeKey(hasTarget: false, displayOwnsOutput: true,
                        now: 100, lastRescan: nil)
                     && !BrightnessSupport.rescansForVolumeKey(hasTarget: true, displayOwnsOutput: true,
                        now: 100, lastRescan: nil)
                     && !BrightnessSupport.rescansForVolumeKey(hasTarget: false, displayOwnsOutput: false,
                        now: 100, lastRescan: nil),
                     "an unclaimed volume key rescans only while a monitor output has no target")
        suite.expect(!BrightnessSupport.rescansForVolumeKey(hasTarget: false, displayOwnsOutput: true,
                        now: 109, lastRescan: 100)
                     && BrightnessSupport.rescansForVolumeKey(hasTarget: false, displayOwnsOutput: true,
                        now: 110, lastRescan: 100),
                     "volume keys rescan at most once every 10 seconds")
        suite.expect(BrightnessSupport.needsAudioScan(wanted: true, scanned: false, queued: nil)
                     && !BrightnessSupport.needsAudioScan(wanted: true, scanned: false, queued: true)
                     && !BrightnessSupport.needsAudioScan(wanted: true, scanned: true, queued: nil)
                     && BrightnessSupport.needsAudioScan(wanted: false, scanned: true, queued: true)
                     && BrightnessSupport.needsAudioScan(wanted: false, scanned: false, queued: true)
                     && !BrightnessSupport.needsAudioScan(wanted: false, scanned: true, queued: false),
                     "a speaker scan is forced once per setting change, not again while one is queued")
    }

    /// Monitors whose mute reads 0 while unmuted: they take no MCCS mute, but
    /// leaving zero still has to tell them to unmute.
    private static func latchedAtZeroChecks(_ suite: TestSuite) {
        var speakers = ScriptedSpeakers(raw: 80, muted: false, unmutedReads: 0)
        _ = speakers.apply(.set(volume: 0, muted: nil))
        let result = speakers.apply(.set(volume: 0.8, muted: nil))
        suite.expect(!speakers.hasNativeMute && speakers.writes == ["volume:0", "volume:80", "mute:off"]
                        && result != nil && result?.muted != true,
                     "a mute that reads 0 is volume-only, but leaving zero still unmutes a monitor latched silent there")
        speakers = ScriptedSpeakers(raw: 0, muted: false, unmutedReads: 0)
        speakers.rejectUnmute = true
        suite.expect(speakers.apply(.set(volume: 0.05, muted: nil)) == nil,
                     "a rejected unmute cannot confirm a positive volume")
        speakers = ScriptedSpeakers(raw: 4, muted: true, unmutedReads: 0)
        let released = speakers.apply(.set(volume: 0.05, muted: nil))
        suite.expect(released?.muted == false && speakers.muted == false,
                     "a monitor discovered while muted can confirm release with zero")
        let keys = MonitorVolumeKeySettings(stepPercent: 1, maximumPercent: 5)
        speakers = ScriptedSpeakers(raw: 0, muted: false, unmutedReads: 0)
        speakers.levelOnUnmute = 80
        let loud = speakers.apply(.step(levels: [{ keys.requestedLevel(from: $0, direction: 1, fine: false) }],
                                        raises: true), settings: keys)
        suite.expect(loud == nil && speakers.muted == true
                        && speakers.writes == ["volume:1", "mute:off", "mute:on"],
                     "a nonstandard unmute that restores a loud volume is silenced and reports nothing")
        speakers = ScriptedSpeakers(raw: 0, muted: false, unmutedReads: 0)
        speakers.answersUnmuteCheck = false
        suite.expect(speakers.apply(.set(volume: 0.05, muted: nil)) == nil && speakers.writes.isEmpty,
                     "a monitor that could not be checked afterwards is never unmuted")
        suite.expect(BrightnessSupport.unmutesLeavingZero(muteReply: 0, maximum: 2)
                        && !BrightnessSupport.unmutesLeavingZero(muteReply: 2, maximum: 2)
                        && !BrightnessSupport.unmutesLeavingZero(muteReply: 0, maximum: 1),
                     "only a mute that reads 0 and accepts the unmuted value latches at zero")
    }

    /// `applySpeakerChange` against a scripted monitor: what a slider, a key
    /// or the mute button does to the speakers, read for read and write for
    /// write. Upstream checks these through its mixer stand-in; here they run
    /// on the production transaction directly.
    private static func transactionChecks(_ suite: TestSuite) {
        latchedAtZeroChecks(suite)
        var speakers = ScriptedSpeakers(raw: 80, muted: true)
        var result = speakers.apply(.set(volume: 0.05, muted: nil))
        suite.expect(speakers.writes == ["volume:5", "mute:off"] && result?.level.raw == 5 && result?.muted == false,
                     "a verified low volume can safely lift a native mute")

        speakers = ScriptedSpeakers(raw: 80, muted: true)
        speakers.ignoresLevel = true
        result = speakers.apply(.step(levels: [{ _ in 0.05 }], raises: true))
        suite.expect(result == nil && speakers.writes == ["volume:5"] && speakers.raw == 80 && speakers.muted == true,
                     "an acknowledged-but-ignored level never unmutes the old high volume")

        speakers = ScriptedSpeakers(raw: 80, muted: true)
        speakers.levelOnUnmute = 80
        result = speakers.apply(.set(volume: 0.05, muted: nil))
        suite.expect(result == nil && speakers.writes == ["volume:5", "mute:off", "mute:on"] && speakers.muted == true,
                     "firmware that restores the old high level on unmute is muted again")
        speakers = ScriptedSpeakers(raw: 80, muted: true)
        speakers.levelOnUnmute = 80
        speakers.rejectMute = true
        result = speakers.apply(.set(volume: 0.05, muted: nil))
        suite.expect(result == nil && speakers.writes == ["volume:5", "mute:off", "volume:5"] && speakers.raw == 5,
                     "a loud unmute whose re-mute is rejected falls back to the last verified positive level")

        speakers = ScriptedSpeakers(raw: 80, muted: nil)
        suite.expect(speakers.apply(.toggleMute) == nil
                     && speakers.apply(.set(volume: 0, muted: true)) == nil
                     && speakers.writes.isEmpty,
                     "a volume-only monitor offers no mute and rejects an explicit mute request")
        result = speakers.apply(.set(volume: 0, muted: nil))
        suite.expect(result?.level.raw == 0 && result?.muted == nil && speakers.writes == ["volume:0"],
                     "a volume-only slider confirms the zero setting without claiming silence")
        suite.expect(speakers.apply(.set(volume: nil, muted: false)) == nil
                     && speakers.writes == ["volume:0"],
                     "a volume-only monitor rejects an unsupported unmute request")

        speakers = ScriptedSpeakers(raw: 0, muted: nil)
        suite.expect(speakers.apply(.toggleMute) == nil && speakers.writes.isEmpty,
                     "zero on a volume-only monitor cannot unmute to a guessed volume")
        result = speakers.apply(.step(levels: [{ $0 + 0.01 }], raises: true))
        suite.expect(speakers.raw == 1 && result?.level.raw == 1,
                     "a fine raise at zero remains available on a volume-only monitor")

        speakers = ScriptedSpeakers(raw: 1, muted: false)
        speakers.maximum = 20
        _ = speakers.apply(.step(levels: [{ $0 + 0.01 }], raises: true))
        result = speakers.apply(.step(levels: [{ $0 + 0.01 }, { $0 + 0.01 }], raises: true))
        suite.expect(speakers.writes == ["volume:2", "volume:4"] && near(result?.level.volume, 0.2),
                     "each fine press advances one representable step and repeats share a confirmed write")

        let replaced = BrightnessSupport.SpeakerChange.set(volume: 0.7, muted: nil)
            .replacing(.set(volume: 0.5, muted: nil))
        var replacedVolume: Double?
        if case let .set(volume, _)? = replaced { replacedVolume = volume }
        suite.expect(replacedVolume == 0.7, "a newer slider level replaces one still waiting")
        suite.expect(BrightnessSupport.SpeakerChange.toggleMute.replacing(.toggleMute) == nil
                     && BrightnessSupport.SpeakerChange.step(levels: [{ $0 }], raises: false)
                        .replacing(.step(levels: [{ $0 }], raises: true)) == nil,
                     "a toggle or a change of direction keeps its place in the queue")
    }

    // MARK: - The production service

    private static func discoveryChecks(_ suite: TestSuite) {
        do {
            let (desk, service, display, _) = desk(level: 40, muted: false)
            defer { desk.tearDown() }
            let found = audio(service)
            suite.expect(near(found?.volume, 0.4) && found?.muted == false
                         && found?.target.displayID == id && found?.target.path == display.pathKey,
                         "a monitor that answers the audio controls gets its speakers' level and mute")
        }
        do {
            let (desk, service, _, _) = desk(level: 30, muted: nil)
            defer { desk.tearDown() }
            suite.expect(near(audio(service)?.volume, 0.3) && audio(service)?.muted == nil,
                         "a monitor with volume but no mute control is offered without a mute state")
        }
        do {
            let (desk, service, display, _) = desk(level: 0, maximum: 0)
            defer { desk.tearDown() }
            suite.expect(audio(service) == nil
                         && desk.defaults.stringArray(forKey: DefaultsKey.displayAudioSilentPaths) == [display.pathKey],
                         "a monitor answering with an empty range has no speakers, and its connection is remembered")
        }
        do {
            let (desk, service, _, monitor) = desk(level: 255, maximum: 100)
            defer { desk.tearDown() }
            suite.expect(audio(service) == nil
                         && desk.defaults.stringArray(forKey: DefaultsKey.displayAudioSilentPaths) == nil
                         && monitor.speakerWrites.isEmpty,
                         "an impossible reading does not permanently classify a connection as silent")
        }
        do {
            let desk = Rig.Desk()
            defer { desk.tearDown() }
            let monitor = Rig.Monitor(current: 50)
            monitor.speakerLevel = 40
            monitor.speakerMuted = false
            desk.displays = [Rig.Display(id: id, monitor: monitor)]
            let service = BrightnessService(environment: desk.environment)
            service.start()
            desk.drain()
            suite.expect(audio(service) == nil && service.displays.count == 1,
                         "with the speaker setting off, no monitor is asked about its speakers")
            desk.defaults.set(true, forKey: DefaultsKey.displayVolumeEnabled)
            service.syncSpeakers()
            desk.drain()
            suite.expect(near(audio(service)?.volume, 0.4),
                         "switching the speakers on scans the monitors without a display change")
        }
    }

    private static func muteDiscoveryChecks(_ suite: TestSuite) {
        let chip = BrightnessSupport.chipAddress
        for (version, maximum): (UInt16, UInt16) in [
            (0x0200, 65535), (0x0201, 100), (0x0201, 65535), (0x0201, 0), (0x0300, 65535)
        ] {
            let (desk, service, _, monitor) = desk(muted: true, muteMaximum: maximum, mccsVersion: version)
            defer { desk.tearDown() }
            guard let target = audio(service)?.target else {
                suite.expect(false, "scalar monitor speakers are discovered")
                continue
            }
            suite.expect(audio(service)?.muted == true && monitor.versionReadAttempts == 1,
                         "one version read identifies a scalar mute regardless of its reported maximum")
            service.requestSpeakers(.toggleMute, target: target)
            desk.drain()
            suite.expect(audio(service)?.muted == false && monitor.speakerWrites == ["mute:off"]
                         && monitor.speakerLevel == 40,
                         "the unmute command confirms scalar state two at the original volume")
            service.requestSpeakers(.toggleMute, target: target)
            desk.drain()
            suite.expect(monitor.speakerWrites == ["mute:off", "mute:on"] && monitor.versionReadAttempts == 1
                         && audio(service)?.muted == true && monitor.speakerLevel == 40,
                         "both mute commands use scalar readback without querying the version on each key")
        }

        for (version, maximum): (UInt16?, UInt16) in [
            (nil, 100), (nil, 65535), (0x0202, 0), (0x0202, 100), (0x0202, 65535), (0x0202, 0x0200),
            (0x0203, 65535), (0x0301, 65535), (0x0400, 65535)
        ] {
            let (desk, service, _, monitor) = desk(muted: true, muteMaximum: maximum, mccsVersion: version)
            defer { desk.tearDown() }
            let target = audio(service)!.target
            service.requestSpeakers(.toggleMute, target: target)
            service.requestSpeakers(.set(volume: 0.55, muted: nil), target: target)
            desk.drain()
            suite.expect(monitor.speakerWrites == ["volume:55"] && audio(service)?.muted == nil
                         && monitor.versionReadAttempts == 1,
                         "an ambiguous reply requires a recognized scalar version and leaves ordinary volume available")
        }

        for version: UInt16 in [0x0200, 0x0201, 0x0300] {
            let (desk, service, display, firstMonitor) = desk(muted: false, muteMaximum: 65535, mccsVersion: version)
            defer { desk.tearDown() }
            let target = audio(service)!.target
            let refreshed = Rig.Monitor(current: 50)
            refreshed.speakerLevel = 40
            refreshed.speakerMuted = false
            refreshed.speakerMuteMaximum = 65535
            refreshed.mccsVersion = version
            display.monitor = refreshed
            service.refresh(force: true)
            desk.drain()
            suite.expect(firstMonitor.versionReadAttempts == 1 && refreshed.versionReadAttempts == 0
                         && audio(service)?.muted == false,
                         "a new wrapper for the same registry endpoint reuses its reported MCCS version")
            display.registryEntryID = 2
            service.requestSpeakers(.toggleMute, target: target)
            desk.drain()
            suite.expect(refreshed.speakerWrites.isEmpty,
                         "a removed endpoint's version cannot authorize native mute")
            let replacement = Rig.Monitor(current: 50)
            replacement.speakerLevel = 40
            replacement.speakerMuted = false
            replacement.speakerMuteMaximum = 65535
            replacement.mccsVersion = 0x0202
            display.registryEntryID = 3
            display.monitor = replacement
            service.refresh(force: true)
            desk.drain()
            suite.expect(replacement.versionReadAttempts == 1 && audio(service)?.muted == nil,
                         "a replacement at the same port must supply its own version")
        }

        do {
            let (desk, service, display, monitor) = desk(muted: false, muteMaximum: 65535, mccsVersion: 0x0201)
            defer { desk.tearDown() }
            display.registryEntryID = 2
            let replacement = Rig.Monitor(current: 50)
            replacement.speakerLevel = 40
            replacement.speakerMuted = false
            replacement.speakerMuteMaximum = 65535
            replacement.mccsVersion = 0x0201
            replacement.onSpeakerRead = { code in
                if code == BrightnessSupport.mccsVersionCode { display.registryEntryID = 3 }
            }
            display.monitor = replacement
            service.refresh(force: true)
            desk.drain()
            suite.expect(monitor.versionReadAttempts == 1 && audio(service) == nil,
                         "unplugging during the optional version read cannot publish a stale mute route")
        }

        for (version, image, readback, maximum): (UInt16, UInt8, UInt16, UInt16) in [
            (0x0201, 1, 2, 0x0202), (0x0201, 0, 0, 65535),
            (0x0200, 0, 0, 2), (0x0201, 0, 0, 2), (0x0300, 0, 0, 2)
        ] {
            let (desk, service, _, monitor) = desk(muted: true, muteMaximum: 65535, mccsVersion: version)
            defer { desk.tearDown() }
            monitor.afterUnmute = {
                monitor.speakerMuteImageByte = image
                monitor.speakerUnmutedReads = readback
                monitor.speakerMuteMaximum = maximum
            }
            var accepted: Bool?
            service.requestSpeakers(.set(volume: nil, muted: false), target: audio(service)!.target) { accepted = $0 }
            desk.drain()
            suite.expect(accepted == false && monitor.speakerWrites == ["mute:off", "mute:on"]
                         && monitor.versionReadAttempts == 1,
                         "a scalar transaction rejects reserved or combined unmute readback and attempts to re-mute")
        }

        do {
            let (desk, service, _, monitor) = desk(muted: true, muteImageByte: 1, muteMaximum: 0x0202,
                                                   mccsVersion: 0x0202)
            defer { desk.tearDown() }
            suite.expect(monitor.versionReadAttempts == 0 && audio(service)?.muted == true,
                         "combined control is recognized at discovery without a version read")
            monitor.afterUnmute = {
                monitor.speakerMuteImageByte = 0
                monitor.speakerMuteMaximum = 100
            }
            var accepted: Bool?
            service.requestSpeakers(.set(volume: nil, muted: false), target: audio(service)!.target) { accepted = $0 }
            desk.drain()
            suite.expect(accepted == false && monitor.speakerWrites == ["mute:off", "mute:on"]
                         && audio(service)?.muted == nil,
                         "a combined control requires audio support at readback and never falls back to guessing a scalar")
        }

        for version: UInt16 in [0x0200, 0x0201, 0x0202, 0x0300] {
            let (desk, service, _, monitor) = desk(level: 0, muted: false, unmutedReads: 2,
                                                   muteMaximum: 65535, mccsVersion: version)
            defer { desk.tearDown() }
            monitor.speakerUnmutedReads = 0
            monitor.speakerMuteMaximum = 2
            service.refresh(force: true)
            desk.drain()
            service.requestSpeakers(.set(volume: 0.05, muted: nil), target: audio(service)!.target)
            desk.drain()
            let release = version == 0x0202 ? ["mute:off"] : []
            suite.expect(monitor.speakerWrites == ["volume:5"] + release && near(audio(service)?.volume, 0.05)
                         && audio(service)?.muted == nil && monitor.versionReadAttempts == 1,
                         "a zero reply preserves the 2.2 latch release and leaves scalar volume independent of mute")
        }

        for (entryID, behindConverter, location): (UInt64?, Bool, String) in [
            (1, false, "port-7"), (2, false, "port-7"), (nil, false, "port-7"),
            (1, true, "port-7"), (1, false, "port-b")
        ] {
            let (desk, service, display, monitor) = desk(muted: true, unmutedReads: 0, registryEntryID: 1)
            defer { desk.tearDown() }
            service.requestSpeakers(.toggleMute, target: audio(service)!.target)
            desk.drain()
            suite.expect(monitor.speakerWrites == ["mute:off"] && audio(service)?.muted == false,
                         "an accepted native unmute verifies the monitor's scalar zero encoding")
            display.registryEntryID = entryID
            display.location = location
            monitor.behindConverter = behindConverter
            monitor.forgetWrites()
            service.refresh(force: true)
            desk.drain()
            let same = entryID == 1 && !behindConverter && location == "port-7"
            suite.expect(audio(service)?.muted == (same ? false : nil),
                         "rediscovery binds the proven zero encoding to the physical endpoint")
            service.requestSpeakers(.toggleMute, target: audio(service)!.target)
            desk.drain()
            suite.expect(monitor.speakerWrites == (same ? ["mute:on"] : [])
                         && audio(service)?.muted == (same ? true : nil),
                         "only the original endpoint retains native mute after the rescan")
            if entryID == 2 {
                display.registryEntryID = 1
                service.refresh(force: true)
                desk.drain()
                suite.expect(audio(service)?.muted == nil,
                             "a replacement on the same path invalidates the previous endpoint's proof")
            }
        }

        do {
            let (desk, service, display, monitor) = desk(muted: true, unmutedReads: 0, registryEntryID: 1)
            defer { desk.tearDown() }
            service.requestSpeakers(.toggleMute, target: audio(service)!.target)
            desk.drain()
            display.registryEntryID = 2
            monitor.forgetWrites()
            service.requestSpeakers(.toggleMute, target: audio(service)!.target)
            desk.drain()
            suite.expect(monitor.speakerWrites.isEmpty,
                         "an unplugged endpoint's proven zero cannot authorize I/O before the next scan")
        }

        do {
            let (desk, service, _, monitor) = desk(muted: true, unmutedReads: 0, registryEntryID: 1)
            defer { desk.tearDown() }
            monitor.levelOnUnmute = 90
            service.requestSpeakers(.set(volume: 0.45, muted: nil), target: audio(service)!.target)
            desk.drain()
            monitor.speakerMuted = false
            service.refresh(force: true)
            desk.drain()
            suite.expect(monitor.speakerWrites == ["volume:45", "mute:off", "mute:on"]
                         && audio(service)?.muted == nil,
                         "a zero read during a failed unmute cannot establish native mute at the next scan")
        }

        for startsMuted in [false, true] {
            let (desk, service, _, monitor) = desk(
                muted: startsMuted,
                muteImageByte: startsMuted ? 0xFF : 1,
                muteMaximum: startsMuted ? 0xFF02 : 0x0202)
            defer { desk.tearDown() }
            suite.expect(audio(service)?.muted == startsMuted && monitor.versionReadAttempts == 0,
                         "discovery reads the audio state from a combined mute and blanking reply")
            monitor.onSpeakerWrite = { monitor.speakerMuteImageByte = 2 }
            service.requestSpeakers(.toggleMute, target: audio(service)!.target)
            desk.drain()
            suite.expect(monitor.speakerWrites == [startsMuted ? "mute:off" : "mute:on"]
                         && audio(service)?.muted == !startsMuted && monitor.speakerLevel == 40,
                         "the mute button changes only audio and confirms it independently of the picture")
        }

        for (audioBits, image, maximum): (UInt16, UInt8, UInt16) in [
            (2, 1, 0x0200), (1, 1, 0x0201), (2, 1, 0x0203), (3, 1, 0x0202),
            (2, 0, 0xFF), (1, 1, 100), (2, 0, 0x0264), (0, 0, 100)
        ] {
            let (desk, service, _, monitor) = desk(unmutedReads: audioBits, muteImageByte: image,
                                                   muteMaximum: maximum)
            defer { desk.tearDown() }
            service.requestSpeakers(.set(volume: nil, muted: true), target: audio(service)!.target)
            desk.drain()
            suite.expect(near(audio(service)?.volume, 0.4) && audio(service)?.muted == nil
                         && monitor.speakerWrites.isEmpty,
                         "an unsupported or reserved audio reply cannot authorize mute")
        }

        for (image, maximum): (UInt8, UInt16) in [(1, 2), (0, 0x0200), (0, 0xFFFF)] {
            let (desk, service, _, monitor) = desk(level: 0, unmutedReads: 0, muteImageByte: image,
                                                   muteMaximum: maximum)
            defer { desk.tearDown() }
            service.requestSpeakers(.set(volume: 0.02, muted: nil), target: audio(service)!.target)
            desk.drain()
            suite.expect(monitor.speakerWrites == ["volume:2"] && near(audio(service)?.volume, 0.02)
                         && audio(service)?.muted == nil && monitor.versionReadAttempts == 0,
                         "an unrelated zero reply cannot opt a monitor into unmute when leaving zero")
        }
        _ = chip
    }

    private static func queueChecks(_ suite: TestSuite) {
        do {
            let (desk, service, _, monitor) = desk(level: 40, muted: false)
            defer { desk.tearDown() }
            guard let target = audio(service)?.target else {
                suite.expect(false, "the monitor's speakers are found")
                return
            }
            var done: Bool?
            service.requestSpeakers(.set(volume: 0.7, muted: nil), target: target) { done = $0 }
            suite.expect(done == nil && monitor.speakerWrites.isEmpty && near(audio(service)?.volume, 0.4),
                         "queueing a monitor change does not report a write or predict a level")
            desk.drain()
            suite.expect(done == true && monitor.speakerWrites == ["volume:70"] && near(audio(service)?.volume, 0.7),
                         "a panel slider writes the monitor and shows the level it read back")
        }
        do {
            let (desk, service, _, monitor) = desk(level: 80, muted: true)
            defer { desk.tearDown() }
            let target = audio(service)!.target
            var first: Bool?
            var last: Bool?
            monitor.onSpeakerWrite = {
                monitor.onSpeakerWrite = nil
                MainActor.assumeIsolated {
                    service.requestSpeakers(.set(volume: 0.05, muted: nil), target: target) { last = $0 }
                }
            }
            service.requestSpeakers(.set(volume: 0.7, muted: nil), target: target) { first = $0 }
            desk.drain()
            suite.expect(first == false && last == true
                         && monitor.speakerWrites == ["volume:70", "volume:5", "mute:off"]
                         && monitor.speakerMuted == false && near(audio(service)?.volume, 0.05),
                         "a superseded level cannot unmute while a lower slider setting waits for the bus")
        }
        do {
            let (desk, service, _, monitor) = desk(level: 1, maximum: 20, muted: false)
            defer { desk.tearDown() }
            let target = audio(service)!.target
            var results: [Bool] = []
            for _ in 0..<3 {
                service.requestSpeakers(.step(levels: [{ $0 + 0.01 }], raises: true), target: target) {
                    results.append($0)
                }
            }
            desk.drain()
            suite.expect(monitor.speakerWrites == ["volume:2", "volume:4"] && near(audio(service)?.volume, 0.2)
                         && results.count == 3 && results.filter { $0 }.count == 2,
                         "presses waiting behind one transaction share the next confirmed write")
        }
        do {
            let (desk, service, _, monitor) = desk()
            defer { desk.tearDown() }
            let target = audio(service)!.target
            service.requestSpeakers(.set(volume: 0.6, muted: nil), target: target)
            desk.defaults.set(false, forKey: DefaultsKey.displayVolumeEnabled)
            desk.drain()
            suite.expect(monitor.speakerWrites.isEmpty, "turning speakers off invalidates an already queued panel change")
        }
        do {
            let (desk, service, _, monitor) = desk()
            defer { desk.tearDown() }
            let target = audio(service)!.target
            var refused: Bool?
            service.requestSpeakers(.set(volume: 0.6, muted: nil), target: target, requiresKeys: true) { refused = $0 }
            desk.drain()
            suite.expect(refused == false && monitor.speakerWrites.isEmpty,
                         "a key change is refused while the volume keys are not given to the monitor")
        }
    }

    private static func sliderFeedbackChecks(_ suite: TestSuite) {
        func connect(level: UInt16 = 40, maximum: UInt16 = 100, muted: Bool? = false,
                     unmutedReads: UInt16 = BrightnessSupport.audioUnmutedValue, keys: Bool = false)
            -> (Rig.Desk, BrightnessService, Rig.Display, Rig.Monitor, BrightnessSupport.SpeakerTarget) {
            let desk = Rig.Desk()
            desk.defaults.set(true, forKey: DefaultsKey.displayVolumeEnabled)
            desk.defaults.set(keys, forKey: DefaultsKey.displayVolumeKeysEnabled)
            let monitor = Rig.Monitor(current: 50)
            monitor.speakerLevel = level
            monitor.speakerMaximum = maximum
            monitor.speakerMuted = muted
            monitor.speakerUnmutedReads = unmutedReads
            let display = Rig.Display(id: id, monitor: monitor)
            desk.displays = [display]
            desk.screenNames = [id: "Monitor A"]
            desk.soundOutput = Device(id: 31, name: "Monitor A", transport: kAudioDeviceTransportTypeHDMI)
            let service = BrightnessService(environment: desk.environment)
            service.start()
            desk.drain()
            let target = audio(service)!.target
            return (desk, service, display, monitor, target)
        }
        func set(_ service: BrightnessService, _ target: BrightnessSupport.SpeakerTarget,
                 _ feedback: SpeakerSliderFeedback, _ volume: Double,
                 completion: @escaping (Bool) -> Void = { _ in }) {
            service.requestSpeakers(.set(volume: volume, muted: nil), target: target,
                                    sliderFeedback: feedback.request(), completion: completion)
        }

        let feedback = SpeakerSliderFeedback()
        for releaseFirst in [false, true] {
            for (muted, unmutedReads): (Bool?, UInt16) in [
                (true, BrightnessSupport.audioUnmutedValue),
                (nil, BrightnessSupport.audioUnmutedValue),
                (false, 0),
            ] {
                let (desk, service, _, monitor, target) = connect(
                    level: 0, muted: muted, unmutedReads: unmutedReads, keys: releaseFirst)
                defer { desk.tearDown() }
                desk.defaults.set(5, forKey: DefaultsKey.ddcVolumeMaximum)
                feedback.editingChanged(true)
                set(service, target, feedback, 0.6)
                if releaseFirst { feedback.editingChanged(false) } else { desk.drain() }
                suite.expect(desk.speakerFeedbackClicks == 0,
                             "the speaker slider waits for both release and confirmation")
                // Only the selected output changed. This row still controls the same monitor.
                desk.playThrough(Device(id: 32, name: "Other", transport: kAudioDeviceTransportTypeHDMI))
                if releaseFirst { desk.drain() } else { feedback.editingChanged(false) }
                feedback.editingChanged(false)
                suite.expect(monitor.speakerLevel == 60 && desk.speakerFeedbackClicks == 1,
                             "native mute, volume-only and zero-latched monitors click once on a manual adjustment")
            }
        }

        for (level, raw): (Double, UInt16) in [(0, 0), (1, 10), (0.41, 4)] {
            let (desk, service, _, monitor, target) = connect(level: raw, maximum: 10, muted: nil)
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            set(service, target, feedback, level)
            feedback.editingChanged(false)
            desk.drain()
            suite.expect(monitor.speakerWrites.isEmpty && desk.speakerFeedbackClicks == 0,
                         "an endpoint or a rounded value already on the monitor makes no sound")
        }

        do {
            let (desk, service, _, monitor, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            feedback.editingChanged(false)
            suite.expect(desk.speakerFeedbackClicks == 0, "releasing without setting any volume stays silent")
            set(service, target, feedback, 0.7)
            desk.drain()
            suite.expect(monitor.speakerLevel == 70 && desk.speakerFeedbackClicks == 1,
                         "a keyboard or accessibility adjustment without drag callbacks clicks after confirmation")
        }

        do {
            let (desk, service, _, monitor, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            var replaced: [Bool] = []
            set(service, target, feedback, 0.5)
            set(service, target, feedback, 0.6) { replaced.append($0) }
            set(service, target, feedback, 0.7)
            suite.expect(replaced == [false] && desk.speakerFeedbackClicks == 0,
                         "a coalesced setter completes synchronously")
            feedback.editingChanged(false)
            desk.drain()
            suite.expect(monitor.speakerWrites == ["volume:70"] && desk.speakerFeedbackClicks == 1,
                         "the newest setter survives the superseded callback without writing again on release")
            feedback.editingChanged(true)
            set(service, target, feedback, 0.8)
            desk.drain()
            set(service, target, feedback, 0.801)
            feedback.editingChanged(false)
            desk.drain()
            suite.expect(desk.speakerFeedbackClicks == 2 && monitor.speakerWrites.count == 2,
                         "a final setter on the same hardware step preserves the drag's single confirmed change")
        }

        for (beforeReadback, rejectFinalRead) in [(false, false), (true, false), (false, true)] {
            let (desk, service, _, monitor, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            if beforeReadback {
                monitor.onSpeakerWrite = {
                    monitor.onSpeakerWrite = nil
                    MainActor.assumeIsolated { set(service, target, feedback, 0.801) }
                }
            }
            set(service, target, feedback, 0.8)
            if !desk.work.pending.isEmpty { desk.work.pending.removeFirst()() }
            if !beforeReadback { set(service, target, feedback, 0.801) }
            monitor.answersSpeakerVolumeRead = !rejectFinalRead
            feedback.editingChanged(false)
            desk.drain()
            suite.expect(desk.speakerFeedbackClicks == (rejectFinalRead ? 0 : 1) && monitor.speakerLevel == 80
                         && monitor.speakerWrites == ["volume:80"],
                         "an in-flight change requires the last setter's readback (before readback: \(beforeReadback), read fails: \(rejectFinalRead))")
        }

        do {
            let (desk, service, _, monitor, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            set(service, target, feedback, 0.7)
            desk.drain()
            service.requestSpeakers(.set(volume: 0.8, muted: nil), target: target)
            desk.drain()
            set(service, target, feedback, 0.801)
            feedback.editingChanged(false)
            desk.drain()
            suite.expect(desk.speakerFeedbackClicks == 0 && monitor.speakerWrites == ["volume:70", "volume:80"],
                         "a final no-op cannot borrow an earlier drag change superseded by another control")
        }

        do {
            let (desk, service, _, monitor, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            set(service, target, feedback, 0.5)
            desk.drain()
            desk.defaults.set(false, forKey: DefaultsKey.displayVolumeEnabled)
            service.syncSpeakers()
            desk.drain()
            var refused: Bool?
            set(service, target, feedback, 0.7) { refused = $0 }
            desk.defaults.set(true, forKey: DefaultsKey.displayVolumeEnabled)
            service.syncSpeakers()
            desk.drain()
            feedback.editingChanged(false)
            suite.expect(refused == false && desk.speakerFeedbackClicks == 0 && monitor.speakerWrites.count == 1,
                         "a synchronously refused final setter revokes the earlier success before release")
        }

        for invalidate: (Rig.Desk, BrightnessService, Rig.Display) -> Void in [
            { desk, service, _ in desk.displays = []; service.refresh(force: true); desk.drain() },
            { _, _, display in display.fingerprint = "another-monitor" },
            { _, _, display in display.asleep = true },
            { _, service, _ in service.requestSpeakers(.set(volume: nil, muted: true), target: audio(service)!.target) },
            { _, _, _ in feedback.cancel() },
        ] {
            let (desk, service, display, _, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            set(service, target, feedback, 0.7)
            desk.drain()
            invalidate(desk, service, display)
            feedback.editingChanged(false)
            desk.drain()
            suite.expect(desk.speakerFeedbackClicks == 0,
                         "a removed target, cancelled edit or newer intent revokes a waiting click")
        }

        do {
            let (desk, service, _, _, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            set(service, target, feedback, 0.7)
            feedback.editingChanged(false)
            feedback.editingChanged(true)
            desk.drain()
            feedback.editingChanged(false)
            suite.expect(desk.speakerFeedbackClicks == 0,
                         "starting another drag invalidates a released edit awaiting its readback")
        }

        for interrupt: (Rig.Desk, BrightnessService, Rig.Monitor) -> Void in [
            { _, _, monitor in monitor.rejectsSpeakerVolume = true },
            { _, _, monitor in monitor.ignoresSpeakerLevel = true },
            { _, _, monitor in monitor.speakerMaximum = 0 },
            { desk, service, _ in desk.defaults.set(false, forKey: DefaultsKey.displayVolumeEnabled); service.syncSpeakers() },
            { desk, service, _ in desk.displays = []; service.refresh(force: true) },
            { _, _, _ in feedback.cancel() },
        ] {
            let (desk, service, _, monitor, target) = connect()
            defer { desk.tearDown() }
            feedback.editingChanged(true)
            set(service, target, feedback, 0.5)
            desk.drain()
            set(service, target, feedback, 0.7)
            feedback.editingChanged(false)
            interrupt(desk, service, monitor)
            desk.drain()
            suite.expect(desk.speakerFeedbackClicks == 0,
                         "a failed or cancelled final level stays silent even after an earlier level succeeded")
        }

        do {
            let (desk, service, _, monitor, target) = connect(level: 0, muted: false, unmutedReads: 0)
            defer { desk.tearDown() }
            monitor.rejectsSpeakerUnmute = true
            feedback.editingChanged(true)
            set(service, target, feedback, 0.5)
            feedback.editingChanged(false)
            desk.drain()
            suite.expect(monitor.speakerLevel == 50 && desk.speakerFeedbackClicks == 0,
                         "accepting the new volume but failing to release the zero latch cannot sound a click")
        }
    }

    private static func sliderEndpointChangeChecks(_ suite: TestSuite) {
        enum Rescan { case beforeFinalRequest, beforeFinalRead, beforeRelease }
        let chip = BrightnessSupport.ddcChipAddress(epicProviderClass: nil)
        let converterChip = BrightnessSupport.ddcChipAddress(
            epicProviderClass: BrightnessSupport.hdmiConverterProviderClass)
        let routes: [(firstID: UInt64?, scannedID: UInt64?, address: UInt32)] = [
            (1, 2, chip), (1, 1, chip), (nil, nil, chip), (1, 1, converterChip),
        ]
        func makeDesk(registryEntryID: UInt64?) -> (Rig.Desk, BrightnessService, Rig.Display, Rig.Monitor) {
            let desk = Rig.Desk()
            desk.defaults.set(true, forKey: DefaultsKey.displayVolumeEnabled)
            let monitor = Rig.Monitor(current: 50)
            monitor.speakerLevel = 40
            monitor.speakerMuted = false
            let display = Rig.Display(id: id, monitor: monitor)
            display.registryEntryID = registryEntryID
            desk.displays = [display]
            desk.screenNames = [id: "Monitor A"]
            let service = BrightnessService(environment: desk.environment)
            service.start()
            desk.drain()
            return (desk, service, display, monitor)
        }
        func rescan(_ desk: Rig.Desk, _ service: BrightnessService, _ display: Rig.Display,
                    id: UInt64?, address: UInt32) -> Rig.Monitor {
            let replacement = Rig.Monitor(current: 50)
            replacement.speakerLevel = 80
            replacement.speakerMuted = false
            replacement.behindConverter = address != chip
            display.monitor = replacement
            display.registryEntryID = id
            service.refresh(force: true)
            desk.drain()
            return replacement
        }

        for timing in [Rescan.beforeFinalRequest, .beforeFinalRead, .beforeRelease] {
            for (firstID, scannedID, address) in routes {
                let (desk, service, display, firstMonitor) = makeDesk(registryEntryID: firstID)
                defer { desk.tearDown() }
                let feedback = SpeakerSliderFeedback()
                func currentTarget() -> BrightnessSupport.SpeakerTarget { audio(service)!.target }
                func set(_ value: Double) {
                    service.requestSpeakers(.set(volume: value, muted: nil), target: currentTarget(),
                                            sliderFeedback: feedback.request())
                }
                feedback.editingChanged(true)
                set(0.8)
                desk.drain()
                if timing == .beforeFinalRequest {
                    _ = rescan(desk, service, display, id: scannedID, address: address)
                }
                if timing == .beforeFinalRead {
                    _ = rescan(desk, service, display, id: scannedID, address: address)
                }
                set(0.801)
                desk.drain()
                if timing == .beforeRelease {
                    _ = rescan(desk, service, display, id: scannedID, address: address)
                }
                feedback.editingChanged(false)
                let sameEndpoint = firstID != nil && firstID == scannedID && address == chip
                suite.expect(firstMonitor.speakerWrites == ["volume:80"]
                             && desk.speakerFeedbackClicks == (sameEndpoint ? 1 : 0),
                             "a rounded final read can confirm only its original endpoint (\(firstID as Any) -> \(scannedID as Any), address \(address), \(timing))")
                if timing == .beforeFinalRequest, scannedID == 2 {
                    let priorClicks = desk.speakerFeedbackClicks
                    let secondMonitor = display.monitor!
                    feedback.editingChanged(true)
                    set(0.65)
                    feedback.editingChanged(false)
                    desk.drain()
                    suite.expect(secondMonitor.speakerWrites == ["volume:65"]
                                 && desk.speakerFeedbackClicks == priorClicks + 1,
                                 "the replacement monitor can confirm and sound its own slider write")
                }
            }
        }

        let feedback = SpeakerSliderFeedback()
        for (roundedFinalValue, freshWrapper) in [(false, false), (true, false), (false, true)] {
            let (desk, service, display, monitor) = makeDesk(registryEntryID: nil)
            defer { desk.tearDown() }
            let target = audio(service)!.target
            feedback.editingChanged(true)
            service.requestSpeakers(.set(volume: 0.8, muted: nil), target: target, sliderFeedback: feedback.request())
            desk.drain()
            if roundedFinalValue {
                service.requestSpeakers(.set(volume: 0.801, muted: nil), target: target, sliderFeedback: feedback.request())
                desk.drain()
            }
            if freshWrapper {
                _ = rescan(desk, service, display, id: nil, address: chip)
            }
            feedback.editingChanged(false)
            suite.expect(monitor.speakerWrites == ["volume:80"] && desk.speakerFeedbackClicks == 1,
                         "a confirmed write still clicks without a registry entry ID (rounded final: \(roundedFinalValue), fresh wrapper: \(freshWrapper))")
        }

        do {
            let (desk, service, display, monitor) = makeDesk(registryEntryID: 1)
            defer { desk.tearDown() }
            let target = audio(service)!.target
            feedback.editingChanged(true)
            service.requestSpeakers(.set(volume: 0.8, muted: nil), target: target, sliderFeedback: feedback.request())
            desk.drain()
            display.registryEntryID = 2
            feedback.editingChanged(false)
            suite.expect(monitor.speakerWrites == ["volume:80"] && desk.speakerFeedbackClicks == 0,
                         "unplugging the confirmed endpoint before the route refresh revokes the release click")
        }

        let releaseRoutes: [(first: UInt64?, current: UInt64?, lookup: UInt64?, matches: Bool)] = [
            (nil, nil, nil, true), (nil, 2, 2, true), (1, nil, 1, true), (1, 0, 1, true),
            (1, 1, 1, true), (1, 2, nil, false),
        ]
        for (first, current, lookup, matches) in releaseRoutes {
            for connected in [false, true] {
                let (desk, service, display, firstMonitor) = makeDesk(registryEntryID: first)
                defer { desk.tearDown() }
                let target = audio(service)!.target
                feedback.editingChanged(true)
                service.requestSpeakers(.set(volume: 0.8, muted: nil), target: target, sliderFeedback: feedback.request())
                desk.drain()
                let replacement = rescan(desk, service, display, id: current, address: chip)
                // Keep the original `firstMonitor` object on `(nil, 2)`? No: `rescan` only keeps
                // `fallbackService ===` when `replacement === firstMonitor` if `id == nil` on the old route!
                // Actually `fallbackService === live.fallbackService` is only checked when `first == nil` and
                // `live` ALSO has `id == nil`? No, if `first == nil` and `current == 2`, `liveID == 2`,
                // so `matches` returns `confirmedOwnWrite` (`true`)!
                _ = replacement
                display.registryEntryID = connected ? (lookup ?? current ?? 1) : 0
                let eventsBefore = desk.events.count
                let lookupsBefore = desk.endpointLookups
                feedback.editingChanged(false)
                desk.drain()
                let plays = matches && (lookup == nil || connected)
                suite.expect((desk.endpointLookups - lookupsBefore) == (lookup == nil ? 0 : 1)
                             && desk.speakerFeedbackClicks == (plays ? 1 : 0)
                             && firstMonitor.speakerWrites == ["volume:80"]
                             && desk.events.count == eventsBefore,
                             "release validates the available registry ID without DDC (\(first as Any) -> \(current as Any), connected: \(connected))")
            }
        }
    }

    private static func routingChecks(_ suite: TestSuite) {
        let (desk, service, _, monitor) = desk(level: 40, muted: false, keys: true)
        defer { desk.tearDown() }
        let speakers = Device(id: 31, name: "Monitor A", transport: kAudioDeviceTransportTypeHDMI)
        desk.soundOutput = speakers
        service.syncSpeakers()
        desk.drain()
        let output = service.monitorSpeakerOutput()
        suite.expect(desk.isWatchingSoundOutput && output?.target.displayID == id && output?.target.deviceID == 31
                     && near(output?.volume, 0.4) && service.wantsMonitorVolumeKeys,
                     "sound leaving through the monitor's own cable points the volume keys at its speakers")

        desk.soundOutputSettable = true
        desk.playThrough(speakers)
        desk.drain()
        suite.expect(service.monitorSpeakerOutput() == nil,
                     "an output macOS can set keeps its own volume, even through a display cable")
        desk.soundOutputSettable = false
        desk.playThrough(Device(id: 40, name: "MacBook Pro Speakers", transport: kAudioDeviceTransportTypeBuiltIn))
        desk.drain()
        suite.expect(service.monitorSpeakerOutput() == nil, "built-in speakers never route keys to a display")

        desk.playThrough(speakers)
        desk.drain()
        guard let keyTarget = service.monitorSpeakerOutput()?.target else {
            suite.expect(false, "the monitor carries the sound again")
            return
        }
        var keyResult: Bool?
        service.requestSpeakers(.step(levels: [{ $0 + 0.01 }], raises: true), target: keyTarget,
                                requiresKeys: true) { keyResult = $0 }
        desk.soundOutput = Device(id: 32, name: "Monitor A", transport: kAudioDeviceTransportTypeHDMI)
        desk.drain()
        suite.expect(keyResult == false && monitor.speakerWrites.isEmpty,
                     "a selected output change before queued work cannot transfer a key")

        desk.playThrough(speakers)
        desk.drain()
        service.requestSpeakers(.set(volume: 0.07, muted: nil), target: audio(service)!.target)
        desk.playThrough(Device(id: 32, name: "Other", transport: kAudioDeviceTransportTypeHDMI))
        desk.drain()
        suite.expect(monitor.speakerWrites == ["volume:7"],
                     "a display's own slider still addresses it when another output is selected")

        desk.playThrough(speakers)
        let namesake = Rig.Display(id: 8, monitor: Rig.Monitor(current: 50))
        desk.displays.append(namesake)
        desk.screenNames[8] = "Monitor A"
        service.refresh(force: true)
        desk.drain()
        suite.expect(service.monitorSpeakerOutput() == nil,
                     "a namesake without speakers of its own still makes key routing ambiguous")

        desk.defaults.set(false, forKey: DefaultsKey.displayVolumeEnabled)
        service.syncSpeakers()
        desk.drain()
        var refused: Bool?
        service.requestSpeakers(.set(volume: 1, muted: nil), target: keyTarget) { refused = $0 }
        suite.expect(audio(service) == nil && !desk.isWatchingSoundOutput && refused == false
                     && !service.wantsMonitorVolumeKeys,
                     "switching the speakers off drops what was found, stops watching the output and refuses changes")
    }

    private static func settingChecks(_ suite: TestSuite) {
        let monitor = BrightnessSupport.MonitorSpeakerOutput(
            target: BrightnessSupport.SpeakerTarget(displayID: id, path: "port-a"), volume: 0.4, muted: nil)
        let shown = AppVolumeMixer.presentedOutput(monitor: monitor, coreAudioVolume: 0.2, coreAudioMuted: false)
        let back = AppVolumeMixer.presentedOutput(monitor: nil, coreAudioVolume: 0.2, coreAudioMuted: false)
        suite.expect(shown.volume == 0.4 && shown.muted == nil && back.volume == 0.2 && back.muted == false,
                     "the mixer shows the monitor's level while it carries the sound, and CoreAudio's after")

        suite.expect(SettingsBackupSupport.exportKeys().contains(DefaultsKey.displayVolumeEnabled)
                     && SettingsBackupSupport.exportKeys().contains(DefaultsKey.displayVolumeKeysEnabled),
                     "the speaker volume switches travel in a settings backup")
        suite.expect(SettingsBackupSupport.machineStateKeys.contains(DefaultsKey.displayAudioSilentPaths)
                     && !SettingsBackupSupport.exportKeys().contains(DefaultsKey.displayAudioSilentPaths),
                     "a monitor's silent-speaker memory stays on this Mac")
    }
}
