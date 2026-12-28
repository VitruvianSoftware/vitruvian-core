// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import Combine
import Foundation
import VitruvianAtriumCore

/// The island's volume notice. It follows the system output's level and
/// mute, stays silent for a new output's first reading and, while the island
/// is open, for the island's own controls, and shows a level set elsewhere
/// when asked. `NotchService` owns it; tests pass an output and an island of
/// their own.
@MainActor
package final class NotchVolumeFeedback {
    /// The system output as the notice reads it. `system` is the app's mixer.
    @MainActor
    package struct Output {
        package var volume: () -> Double?
        package var muted: () -> Bool?
        package var deviceUID: () -> String?
        /// The device at each published change of level, mute or device. The
        /// level and mute are read again once the change has settled.
        package var changes: () -> AnyPublisher<String?, Never>
        /// The output in use, when it is known: its name and whether it is
        /// worn, so the notice can show it in place of a speaker.
        package var device: () -> (name: String, isHeadphones: Bool)?
        /// True when the active output is a monitor speaker routed over DDC,
        /// where 0% volume is not the same as an audio mute.
        package var outputIsMonitorSpeakers: () -> Bool
        /// The output's lifetime and key generation: a native key's level
        /// change counts only while both are the ones it was pressed in.
        package var lifetime: () -> UUID
        package var keyGeneration: () -> Int

        package init(volume: @escaping () -> Double?, muted: @escaping () -> Bool?,
                     deviceUID: @escaping () -> String?, changes: @escaping () -> AnyPublisher<String?, Never>,
                     device: @escaping () -> (name: String, isHeadphones: Bool)? = { nil },
                     outputIsMonitorSpeakers: @escaping () -> Bool = { false },
                     lifetime: @escaping () -> UUID = { Output.unchangingLifetime },
                     keyGeneration: @escaping () -> Int = { 0 }) {
            self.volume = volume
            self.muted = muted
            self.deviceUID = deviceUID
            self.changes = changes
            self.device = device
            self.outputIsMonitorSpeakers = outputIsMonitorSpeakers
            self.lifetime = lifetime
            self.keyGeneration = keyGeneration
        }

        /// The lifetime of an output that never starts a new one.
        nonisolated package static let unchangingLifetime = UUID()

        package static var system: Output {
            Output(volume: { AppVolumeMixer.shared.systemOutputVolume },
                   muted: { AppVolumeMixer.shared.systemOutputMuted },
                   deviceUID: { AppVolumeMixer.shared.currentOutputDeviceUID },
                   changes: {
                       let mixer = AppVolumeMixer.shared
                       return mixer.$systemOutputVolume
                           .combineLatest(mixer.$systemOutputMuted, mixer.$currentOutputDeviceUID)
                           .map { $0.2 }
                           .eraseToAnyPublisher()
                   },
                   device: {
                       let mixer = AppVolumeMixer.shared
                       return mixer.outputDevices.first { $0.uid == mixer.currentOutputDeviceUID }
                           .map { (name: $0.name, isHeadphones: $0.isHeadphones) }
                   },
                   outputIsMonitorSpeakers: { AppVolumeMixer.shared.outputIsMonitorSpeakers },
                   lifetime: { AppVolumeMixer.shared.currentOutputControlLifetime },
                   keyGeneration: { AppVolumeMixer.shared.currentOutputKeyGeneration })
        }
    }

    /// What the notice asks of the island.
    @MainActor
    package struct Island {
        package var isExpanded: () -> Bool
        /// Shows a notice, or answers false when the island cannot.
        package var show: (NotchNotice) -> Bool
        package var uptime: () -> TimeInterval

        package init(isExpanded: @escaping () -> Bool, show: @escaping (NotchNotice) -> Bool,
                     uptime: @escaping () -> TimeInterval) {
            self.isExpanded = isExpanded
            self.show = show
            self.uptime = uptime
        }
    }

    private let output: Output
    private let island: Island
    private var deviceUID: String?
    private var volumeBaseline: Double?
    private var muteBaseline: Bool?
    /// System uptime until which an output change counts as the island's own.
    private var ownAdjustmentUntil: TimeInterval = 0
    /// When the output last moved its own level, so the rest of that ramp
    /// stays quiet with it.
    private var lastRide: TimeInterval = -.infinity
    /// A native volume key, which the system applies, waiting for the
    /// output's change that answers it.
    private struct NativeVolumeKey {
        let key: PreciseVolumeMediaKey
        let volume: Double
        let muted: Bool?
        let lifetime: UUID
        let generation: Int
        let expiresAt: TimeInterval
    }
    private var pendingNativeKey: NativeVolumeKey?

    package init(output: Output, island: Island) {
        self.output = output
        self.island = island
    }

    /// Follows the output from its current reading, which shows nothing, for
    /// as long as the returned subscription is kept.
    package func follow() -> AnyCancellable {
        pendingNativeKey = nil
        deviceUID = output.deviceUID()
        volumeBaseline = output.volume()
        muteBaseline = output.muted()
        let output = output
        return output.changes()
            .handleEvents(receiveOutput: { [weak self] deviceUID in
                guard let self, deviceUID != self.deviceUID else { return }
                self.deviceUID = deviceUID
                self.volumeBaseline = nil
                self.muteBaseline = nil
                self.pendingNativeKey = nil
            })
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in
                // Published fields arrive separately and before assignment. Read
                // the settled device and controls together on the main queue.
                self?.volumeChanged(output.volume(), muted: output.muted())
            }
    }

    /// A volume key shows the level even when it did not change. False when
    /// there is no level to show.
    @discardableResult
    package func showCurrentVolume() -> Bool {
        pendingNativeKey = nil
        guard let volume = output.volume() else { return false }
        return showVolume(volume, muted: output.muted())
    }

    /// The island's own output controls already show the level they set.
    /// Their changes, and the device's reading that follows, leave the open
    /// header's title in place instead of covering it with the same level.
    package func noteOwnAdjustment() {
        pendingNativeKey = nil
        ownAdjustmentUntil = island.uptime() + 1
    }

    /// A native press has no level to show yet. Allow its next matching
    /// change to announce even when the hardware reports less than a fine step.
    package func noteNativeVolumeKey(_ key: PreciseVolumeMediaKey) {
        pendingNativeKey = nil
        guard key != .play, volumeBaseline != nil, let device = deviceUID, device == output.deviceUID(),
              let volume = output.volume(), volume.isFinite else { return }
        pendingNativeKey = NativeVolumeKey(key: key, volume: volume, muted: output.muted(),
                                           lifetime: output.lifetime(), generation: output.keyGeneration(),
                                           expiresAt: island.uptime() + 1)
    }

    private func confirmsNativeVolumeKey(volume: Double, muted: Bool?) -> Bool {
        guard let press = pendingNativeKey else { return false }
        guard output.lifetime() == press.lifetime, output.keyGeneration() == press.generation,
              island.uptime() < press.expiresAt else {
            pendingNativeKey = nil
            return false
        }
        // A publication already queued when the key arrived can repeat the
        // starting level. It says nothing about the effect of this press.
        guard volume != press.volume || muted != press.muted else { return false }
        pendingNativeKey = nil
        let before = press.muted == true ? 0 : press.volume
        let after = muted == true ? 0 : volume
        switch press.key {
        case .volumeUp: return after > before
        case .volumeDown: return after < before
        case .mute: return muted != nil && press.muted != nil && muted != press.muted
        case .play: return false
        }
    }

    /// Levels set outside the island, like Command Bar's, report here
    /// too. The observer skips a level that matches the current one and a new
    /// output's first reading. False leaves the confirmation to the caller.
    @discardableResult
    package func showVolume(_ volume: Double, muted: Bool? = nil) -> Bool {
        guard volume.isFinite else { return false }
        let value = muted == true ? 0 : min(1, max(0, volume))
        // Headphones and AirPods show themselves, silent or not; anything
        // else, or an output not known yet, is a speaker.
        let symbol: String
        if let device = output.device(), device.isHeadphones {
            symbol = NotchAccessorySupport.symbol(for: .audio, name: device.name)
        } else {
            let showsMute = muted == true || (!output.outputIsMonitorSpeakers() && value == 0)
            symbol = showsMute ? "speaker.slash.fill" : "speaker.wave.2.fill"
        }
        let language = L10n.shared.language
        let percent = Int((value * 100).rounded())
        return island.show(NotchNotice(event: .volume, title: FeatureStrings.notch(language).volume,
                                       detail: "\(percent)%", symbol: symbol,
                                       accessibilityDetail: muted == true
                                           ? FeatureStrings.brightness(language).mutedVolumeDescription(percent: percent) : nil,
                                       level: value))
    }

    private func volumeChanged(_ volume: Double?, muted: Bool?) {
        defer { volumeBaseline = volume; muteBaseline = muted }
        guard deviceUID != nil, let volume, let baseline = volumeBaseline else {
            pendingNativeKey = nil
            return
        }
        let nativeKey = confirmsNativeVolumeKey(volume: volume, muted: muted)
        guard nativeKey || volume != baseline || (muteBaseline != nil && muted != muteBaseline) else { return }
        // Volume keys still announce themselves through showCurrentVolume, and
        // a native key through the change that answers it.
        guard nativeKey || !island.isExpanded() || island.uptime() >= ownAdjustmentUntil else { return }
        // A level the output set on its own carries no news: adaptive volume
        // rides the level for as long as the room is noisy, and each step
        // used to reschedule the indicator's dismissal, so it never left the
        // screen. Those steps move the state quietly, the way an automatic
        // brightness change raises no notice of its own. Muting always
        // reports, and so does a key step.
        let muteChanged = muteBaseline != nil && muted != muteBaseline
        if !nativeKey && !muteChanged {
            let origin = NotchSupport.volumeChangeOrigin(from: baseline, to: volume,
                                                         sinceRide: island.uptime() - lastRide)
            guard origin == .announces else {
                lastRide = island.uptime()
                return
            }
        }
        if !nativeKey { lastRide = -.infinity }
        showVolume(volume, muted: muted)
    }
}
