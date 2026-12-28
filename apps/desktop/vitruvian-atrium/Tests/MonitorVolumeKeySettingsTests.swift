// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import CoreAudio
import CoreGraphics
import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices

/// The step, floor and ceiling of the monitor volume keys: each press the
/// key handler builds from `MonitorVolumeKeySettings`, run through the
/// production speaker transaction against a scripted monitor, and the
/// production service reading the settings when a key's turn comes.
enum MonitorVolumeKeySettingsTests {
    private typealias Speakers = DisplaySpeakerVolumeTests.ScriptedSpeakers
    private typealias Rig = BrightnessRig

    /// One press as the key handler queues it.
    private static func press(_ direction: Int, fine: Bool = false,
                              _ settings: MonitorVolumeKeySettings) -> BrightnessSupport.SpeakerChange {
        .step(levels: [{ settings.requestedLevel(from: $0, direction: direction, fine: fine) }],
              raises: direction > 0)
    }

    static func run(_ suite: TestSuite) {
        transactionChecks(suite)
        serviceChecks(suite)
        preferenceChecks(suite)
    }

    private static func transactionChecks(_ suite: TestSuite) {
        let onePercent = MonitorVolumeKeySettings(stepPercent: 1, maximumPercent: 5)
        let limits = MonitorVolumeKeySettings(stepPercent: 10, minimumPercent: 20, maximumPercent: 70)

        var speakers = Speakers(raw: 2, muted: false)
        speakers.apply(press(-1, onePercent), settings: onePercent)
        suite.expect(speakers.writes == ["volume:1"], "a quiet monitor goes from two to one percent")
        speakers = Speakers(raw: 0, muted: false)
        speakers.apply(press(-1, onePercent), settings: onePercent)
        suite.expect(speakers.writes == ["mute:on"], "down at zero can still silence native speakers")
        speakers = Speakers(raw: 2, maximum: 0, muted: false)
        suite.expect(speakers.apply(press(-1, onePercent), settings: onePercent) == nil && speakers.writes.isEmpty,
                     "a missing range cannot seed a key or report a write")

        speakers = Speakers(raw: 2, muted: false)
        speakers.apply(press(1, onePercent), settings: onePercent)
        speakers.apply(press(1, onePercent), settings: onePercent)
        speakers.apply(.toggleMute, settings: onePercent)
        suite.expect(speakers.writes == ["volume:3", "volume:4", "mute:on"] && speakers.muted == true,
                     "one-percent presses step one unit each, and a later mute still mutes")

        speakers = Speakers(raw: 2, muted: false)
        let below = speakers.apply(press(-1, limits), settings: limits)
        suite.expect(speakers.writes.isEmpty && speakers.raw == 2 && below?.level.raw == 2,
                     "down below the floor cannot turn the volume up")
        speakers.apply(press(1, fine: true, limits), settings: limits)
        suite.expect(speakers.writes == ["volume:3"], "a fine raise below the floor still moves just one percent")
        speakers = Speakers(raw: 40, muted: false)
        speakers.apply(press(1, limits), settings: limits)
        suite.expect(speakers.writes == ["volume:50"], "a plain key uses the configured ten-percent grid")
        let twoPercent = MonitorVolumeKeySettings(stepPercent: 2)
        speakers = Speakers(raw: 29, muted: false)
        speakers.apply(press(-1, twoPercent), settings: twoPercent)
        suite.expect(speakers.writes == ["volume:28"], "an exact half-step on the monitor rejoins the nearest grid point")

        speakers = Speakers(raw: 1, maximum: 3, muted: false)
        speakers.apply(press(1, fine: true, limits), settings: limits)
        speakers.apply(press(1, limits), settings: limits)
        suite.expect(speakers.writes == ["volume:2"], "a coarse monitor moves one unit but cannot round past its ceiling")
        let narrow = MonitorVolumeKeySettings(stepPercent: 1, minimumPercent: 34, maximumPercent: 60)
        speakers = Speakers(raw: 1, maximum: 3, muted: false)
        speakers.apply(press(1, narrow), settings: narrow)
        speakers.apply(press(-1, narrow), settings: narrow)
        suite.expect(speakers.writes.isEmpty, "keys leave an unrepresentable range alone")

        speakers = Speakers(raw: 4, muted: false)
        speakers.apply(press(1, onePercent), settings: MonitorVolumeKeySettings(stepPercent: 1, maximumPercent: 3))
        suite.expect(speakers.writes.isEmpty, "a key at or above the ceiling leaves the monitor alone")
        speakers.apply(.set(volume: 0.8, muted: nil))
        suite.expect(speakers.raw == 80, "the explicit monitor slider still reaches its full range")

        for (initial, target): (UInt16, UInt16) in [(40, 5), (0, 1)] {
            speakers = Speakers(raw: initial, muted: true)
            speakers.apply(.toggleMute, settings: onePercent)
            suite.expect(speakers.writes == ["volume:\(target)", "mute:off"] && speakers.muted == false,
                         "a capped unmute confirms a positive level even when the original level was zero")
        }
        speakers = Speakers(raw: 0, maximum: 10, muted: true)
        speakers.apply(.toggleMute, settings: onePercent)
        suite.expect(speakers.writes.isEmpty && speakers.muted == true,
                     "a ceiling below one hardware unit leaves native mute engaged")
        speakers = Speakers(raw: 0, muted: true)
        speakers.apply(.toggleMute)
        suite.expect(speakers.writes == ["mute:off"] && speakers.muted == false && speakers.raw == 0,
                     "without a ceiling the mute key can release native mute independently of a zero level")
        speakers = Speakers(raw: 40, muted: true)
        speakers.ignoresLevel = true
        suite.expect(speakers.apply(.toggleMute, settings: onePercent) == nil
                     && speakers.writes == ["volume:5"] && speakers.muted == true,
                     "an ignored level write cannot release mute at the old loud level")
        for restored: UInt16 in [0, 40] {
            speakers = Speakers(raw: 40, muted: true)
            speakers.levelOnUnmute = restored
            suite.expect(speakers.apply(.toggleMute, settings: onePercent) == nil
                         && speakers.writes == ["volume:5", "mute:off", "mute:on"] && speakers.muted == true,
                         "firmware that restores a loud or default level cannot confirm capped unmute")
        }
        speakers = Speakers(raw: 40, muted: true)
        suite.expect(speakers.apply(.toggleMute, settings: onePercent, unmuteCeiling: { _ in 3 }) == nil
                     && speakers.writes == ["volume:5", "mute:off", "mute:on"] && speakers.muted == true,
                     "a ceiling lowered during the unmute silences a level that is now above it")
    }

    /// The production service reads the settings at each key's transaction:
    /// a ceiling lowered while the key waits, or while its write waits for
    /// the bus, stops the write.
    private static func serviceChecks(_ suite: TestSuite) {
        func makeDesk(level: UInt16 = 4, muted: Bool = false) -> (Rig.Desk, BrightnessService, Rig.Monitor, BrightnessSupport.SpeakerTarget?) {
            let desk = Rig.Desk()
            desk.defaults.set(true, forKey: DefaultsKey.displayVolumeEnabled)
            desk.defaults.set(true, forKey: DefaultsKey.displayVolumeKeysEnabled)
            desk.defaults.set(1.0, forKey: DefaultsKey.ddcVolumeStep)
            desk.defaults.set(5, forKey: DefaultsKey.ddcVolumeMaximum)
            let monitor = Rig.Monitor(current: 50)
            monitor.speakerLevel = level
            monitor.speakerMuted = muted
            desk.displays = [Rig.Display(id: 7, monitor: monitor)]
            desk.screenNames = [7: "Monitor A"]
            desk.soundOutput = BrightnessService.SoundOutput.Device(id: 31, name: "Monitor A",
                                                                     transport: kAudioDeviceTransportTypeHDMI)
            let service = BrightnessService(environment: desk.environment)
            service.start()
            service.syncSpeakers()
            desk.drain()
            return (desk, service, monitor, service.monitorSpeakerOutput()?.target)
        }
        func key(_ service: BrightnessService, _ target: BrightnessSupport.SpeakerTarget) {
            let settings = service.monitorVolumeKeySettings
            service.requestSpeakers(.step(levels: [{ settings.requestedLevel(from: $0, direction: 1, fine: false) }],
                                          raises: true), target: target, requiresKeys: true)
        }
        do {
            let (desk, service, monitor, target) = makeDesk()
            defer { desk.tearDown() }
            suite.expect(target != nil && service.monitorVolumeKeySettings
                            == MonitorVolumeKeySettings(stepPercent: 1, maximumPercent: 5),
                         "the service reads the key step and limits from the preferences")
            if let target {
                key(service, target)
                desk.drain()
                suite.expect(monitor.speakerWrites == ["volume:5"], "a key moves the monitor within its ceiling")
                key(service, target)
                desk.defaults.set(3, forKey: DefaultsKey.ddcVolumeMaximum)
                desk.drain()
                suite.expect(monitor.speakerWrites == ["volume:5"],
                             "the ceiling in effect at write time also protects an already queued key")
            }
        }
        do {
            let (desk, service, monitor, target) = makeDesk()
            defer { desk.tearDown() }
            if let target {
                desk.beforePause = {
                    desk.beforePause = nil
                    desk.defaults.set(3, forKey: DefaultsKey.ddcVolumeMaximum)
                }
                key(service, target)
                desk.drain()
                suite.expect(monitor.speakerWrites.isEmpty && monitor.speakerLevel == 4,
                             "a ceiling lowered after the key's settings were read cancels the paced write")
            } else {
                suite.expect(false, "the monitor carries the sound")
            }
        }
        // Once the monitor took an unmute, its restored level is still
        // checked and a loud one silenced, whoever the keys belong to now.
        func unmute(restoring level: UInt16, maximum: UInt16 = 100, ignoresMute: Bool = false,
                    rejectsMute: Bool = false,
                    then change: @escaping (Rig.Desk, BrightnessService) -> Void) -> Rig.Monitor {
            let (desk, service, monitor, target) = makeDesk(level: min(40, maximum), muted: true)
            defer { desk.tearDown() }
            monitor.speakerMaximum = maximum
            suite.expect(target != nil, "a muted monitor carries the sound")
            guard let target else { return monitor }
            monitor.levelOnUnmute = level
            monitor.ignoresMute = ignoresMute
            monitor.rejectsSpeakerMute = rejectsMute
            monitor.afterUnmute = { [unowned desk, unowned service] in change(desk, service) }
            service.requestSpeakers(.toggleMute, target: target, requiresKeys: true)
            desk.drain()
            monitor.afterUnmute = nil
            return monitor
        }
        let keysOff: (Rig.Desk, BrightnessService) -> Void = { desk, _ in
            desk.defaults.set(false, forKey: DefaultsKey.displayVolumeKeysEnabled)
        }
        let quiet = unmute(restoring: 5, then: keysOff)
        suite.expect(quiet.speakerWrites == ["volume:5", "mute:off"] && quiet.speakerMuted == false,
                     "keys disabled just after an unmute leave a quiet monitor open, found \(quiet.speakerWrites)")
        let loud = unmute(restoring: 80, then: keysOff)
        suite.expect(loud.speakerWrites == ["volume:5", "mute:off", "mute:on"] && loud.speakerMuted == true,
                     "keys disabled just after an unmute still silence a restored loud level, found \(loud.speakerWrites)")
        let lowered = unmute(restoring: 5, then: { desk, _ in
            desk.defaults.set(3, forKey: DefaultsKey.ddcVolumeMaximum)
        })
        suite.expect(lowered.speakerWrites == ["volume:5", "mute:off", "mute:on"] && lowered.speakerMuted == true,
                     "a ceiling lowered just after an unmute silences a monitor still above it, "
                     + "found \(lowered.speakerWrites)")
        let elsewhere = unmute(restoring: 80, ignoresMute: true, then: { desk, _ in
            desk.soundOutput = BrightnessService.SoundOutput.Device(id: 32, name: "Monitor B",
                                                               transport: kAudioDeviceTransportTypeHDMI)
        })
        suite.expect(elsewhere.speakerWrites == ["volume:5", "mute:off", "mute:on", "volume:5"]
                        && elsewhere.speakerLevel == 5,
                     "after the output changes, an ignored re-mute falls back to the safe level on the original monitor, "
                     + "found \(elsewhere.speakerWrites)")
        let replaced = unmute(restoring: 80, then: { desk, _ in desk.displays[0].fingerprint = "replacement" })
        suite.expect(replaced.speakerWrites == ["volume:5", "mute:off"],
                     "a monitor that replaced the original never receives its re-mute, found \(replaced.speakerWrites)")

        for maximum: UInt16 in [20, 100] {
            let monitor = unmute(restoring: maximum, maximum: maximum, rejectsMute: true) { desk, _ in
                desk.defaults.set(3, forKey: DefaultsKey.ddcVolumeMaximum)
            }
            let expected = ["volume:\(maximum / 20)", "mute:off"] + (maximum == 100 ? ["volume:3"] : [])
            suite.expect(monitor.speakerWrites == expected && monitor.speakerLevel == (maximum == 100 ? 3 : maximum),
                         "the latest ceiling bounds the recovery level and a ceiling below one unit prevents the write, found \(monitor.speakerWrites)")
        }

        for (maximum, ignoresWrite): (UInt16, Bool) in [(100, false), (100, true), (20, false)] {
            let restored = min(80, maximum)
            let (desk, service, monitor, target) = makeDesk(level: min(40, maximum), muted: true)
            defer { desk.tearDown() }
            monitor.speakerMaximum = maximum
            monitor.levelOnUnmute = restored
            monitor.rejectsSpeakerMute = true
            monitor.afterUnmute = {
                monitor.onSpeakerRead = { code in
                    guard code == BrightnessSupport.audioVolumeCode,
                          monitor.speakerSendAttempts.last == "mute:on" else { return }
                    monitor.onSpeakerRead = nil
                    desk.beforePause = {
                        desk.beforePause = nil
                        desk.defaults.set(3, forKey: DefaultsKey.ddcVolumeMaximum)
                        monitor.ignoresSpeakerLevel = ignoresWrite
                    }
                }
            }
            service.requestSpeakers(.toggleMute, target: target!, requiresKeys: true)
            desk.drain()
            let recovery = maximum == 100 ? ["volume:3"] : []
            let expectedWrites = ["volume:\(maximum / 20)", "mute:off"] + recovery
            suite.expect(monitor.speakerWrites == expectedWrites
                         && monitor.speakerSendAttempts.contains("mute:on")
                         && monitor.speakerSendAttempts.filter { $0 == "volume:3" } == recovery
                         && monitor.speakerLevel == (maximum == 100 && !ignoresWrite ? 3 : restored),
                         "a ceiling lowered during recovery pacing sets a representable live level once, found \(monitor.speakerWrites)")
        }

        // Turning the speaker controls off, or display control itself, lets
        // an accepted unmute finish its check and nothing else.
        let speakersOff: (Rig.Desk, BrightnessService) -> Void = { desk, service in
            desk.defaults.set(false, forKey: DefaultsKey.displayVolumeEnabled)
            service.syncSpeakers()
        }
        for (name, turnOff) in [("speaker controls", speakersOff),
                                ("display control", { $1.stop(disablingControls: true) })] {
            let quiet = unmute(restoring: 5, then: turnOff)
            suite.expect(quiet.speakerWrites == ["volume:5", "mute:off"] && quiet.speakerMuted == false,
                         "turning off \(name) leaves a quiet unmute alone, found \(quiet.speakerWrites)")
            let loud = unmute(restoring: 80, then: turnOff)
            suite.expect(loud.speakerWrites == ["volume:5", "mute:off", "mute:on"] && loud.speakerMuted == true,
                         "turning off \(name) still silences a restored loud level, found \(loud.speakerWrites)")
            let deaf = unmute(restoring: 80, ignoresMute: true, then: turnOff)
            suite.expect(deaf.speakerWrites == ["volume:5", "mute:off", "mute:on", "volume:5"] && deaf.speakerLevel == 5,
                         "turning off \(name) still recovers to the verified level when mute is ignored, found \(deaf.speakerWrites)")
        }
        let losses: [(String, (Rig.Desk, BrightnessService) -> Void)] = [
            ("sleep", { desk, _ in desk.displays[0].asleep = true }),
            ("a replacement display", { desk, _ in desk.displays[0].fingerprint = "replacement" }),
            ("a new DDC endpoint on the same port", { desk, _ in desk.displays[0].registryEntryID = 99 }),
            ("an explicit stop", { $1.stop() }),
        ]
        for (reason, lose) in losses {
            let lost = unmute(restoring: 80, then: { desk, service in
                speakersOff(desk, service)
                lose(desk, service)
            })
            suite.expect(lost.speakerWrites == ["volume:5", "mute:off"],
                         "after the speaker controls are off, \(reason) ends the check, found \(lost.speakerWrites)")
        }

        // An endpoint that could not be found again is never unmuted.
        do {
            let (desk, service, monitor, target) = makeDesk(level: 40, muted: true)
            defer { desk.tearDown() }
            if let target {
                monitor.onSpeakerWrite = { [unowned desk] in desk.displays[0].registryEntryID = 99 }
                service.requestSpeakers(.toggleMute, target: target, requiresKeys: true)
                desk.drain()
                monitor.onSpeakerWrite = nil
            }
            suite.expect(monitor.speakerWrites == ["volume:5"] && monitor.speakerMuted == true,
                         "an endpoint that vanished after the level write is not unmuted, found \(monitor.speakerWrites)")
        }

        // Physical disconnects during recovery pacing cancel the fallback volume write.
        for (reason, disconnect) in losses {
            let (desk, service, monitor, target) = makeDesk(level: 40, muted: true)
            defer { desk.tearDown() }
            monitor.levelOnUnmute = 80
            monitor.ignoresMute = true
            var interrupted = false
            monitor.afterUnmute = {
                monitor.onSpeakerRead = { code in
                    guard code == BrightnessSupport.audioMuteCode,
                          monitor.speakerWrites.last == "mute:on" else { return }
                    monitor.onSpeakerRead = nil
                    desk.beforePause = {
                        desk.beforePause = nil
                        disconnect(desk, service)
                        interrupted = true
                    }
                }
            }
            service.requestSpeakers(.toggleMute, target: target!, requiresKeys: true)
            desk.drain()
            suite.expect(interrupted && monitor.speakerWrites == ["volume:5", "mute:off", "mute:on"],
                         "\(reason) during recovery pacing cancels the fallback volume write, found \(monitor.speakerWrites)")
        }
    }

    private static func preferenceChecks(_ suite: TestSuite) {
        let fallback = MonitorVolumeKeySettings(stepPercent: .nan, minimumPercent: -1, maximumPercent: 0)
        suite.expect(fallback.stepPercent == 6.25 && fallback.minimumPercent == 0 && fallback.maximumPercent == 100,
                     "invalid or missing preferences use the standard grid and full range")
        let domain = "vitru.tests.monitor-volume-keys.\(UUID().uuidString)"
        let preferences = ScratchDefaults.suite(named: domain)!
        defer { preferences.removePersistentDomain(forName: domain) }
        suite.expect(MonitorVolumeKeySettings(in: preferences) == MonitorVolumeKeySettings(),
                     "unset preferences are the standard step and the full range")
        preferences.set(10.0, forKey: DefaultsKey.ddcVolumeStep)
        preferences.set(20, forKey: DefaultsKey.ddcVolumeMinimum)
        preferences.set(70, forKey: DefaultsKey.ddcVolumeMaximum)
        suite.expect(MonitorVolumeKeySettings(in: preferences)
                        == MonitorVolumeKeySettings(stepPercent: 10, minimumPercent: 20, maximumPercent: 70),
                     "the keys read the step and limits stored by the settings controls")
        for key in [DefaultsKey.ddcVolumeStep, DefaultsKey.ddcVolumeMinimum, DefaultsKey.ddcVolumeMaximum] {
            suite.expect(SettingsBackupSupport.exportKeys().contains(key), "monitor key setting travels in backup: \(key)")
        }
    }
}
