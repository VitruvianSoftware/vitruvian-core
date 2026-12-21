// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import Combine
@preconcurrency import CoreGraphics
import VitruvianAtriumCore
import VitruvianAtriumDesign

/// Turns coarse hardware volume wheel bursts into macOS' fine volume step.
/// Active only while enabled and Accessibility is granted.
@MainActor
package final class PreciseVolumeRollerService: ObservableObject {
    package static let shared = PreciseVolumeRollerService()

    @Published package private(set) var tapFailed = false

    private var tap: CFMachPort?
    private var source: CFRunLoopSource?
    private var gate = PreciseVolumeRollerGate()
    private var keyOwnership = PreciseVolumeKeyOwnership()
    private var notchKeyGate = NotchVolumeKeyGate()
    private var nativeOutputKeysHeld: [Int32: NativeVolumeKeyPress] = [:]
    private var drainingNativeKeys = false
    /// Bumped whenever the drain deadline is renewed or cancelled; a
    /// deadline that fires with an older value does nothing.
    private var nativeDrainGeneration = 0
    /// Includes presses waiting for their main-queue dispatch or native replay.
    private var pendingNotchKeys = 0
    /// Monitor volume presses this tap claimed and has not yet seen released,
    /// so their key-ups are consumed too. Main thread only: the tap runs there.
    private var monitorVolumeKeysHeld: [BrightnessSupport.VolumeKeyAction: BrightnessSupport.SpeakerTarget] = [:]
    /// Island steps bypass the system, so its volume click plays on release here.
    /// Waits for both the release and the last step's adjustment, so a failed
    /// step forwarded to macOS never plays a second click.
    private var feedback: (key: Int32, step: Int, applied: Bool, released: Bool)?
    private var feedbackStep = 0
    private static let volumeFeedback = NSSound(
        contentsOfFile: "/System/Library/LoginPlugins/BezelServices.loginPlugin/Contents/Resources/volume.aiff",
        byReference: true)

    /// What decides whether the tap runs, and the tap itself. The app
    /// passes `.system`.
    package struct Environment {
        package var defaults: UserDefaults
        package var mixerAvailable: @MainActor () -> Bool
        /// The island shows volume changes itself, so its keys need the tap too.
        package var islandTakesVolume: @MainActor () -> Bool
        package var accessibilityGranted: @MainActor () -> Bool
        package var sessionIsActive: @MainActor () -> Bool
        /// Installs the event tap, or nil when macOS refuses it.
        package var createTap: @MainActor (_ callback: CGEventTapCallBack,
                                           _ userInfo: UnsafeMutableRawPointer) -> CFMachPort?
        /// Whether the volume keys may reach a monitor's own speakers, which
        /// needs the tap even while the mixer is off.
        package var monitorTakesVolumeKeys: @MainActor () -> Bool

        package init(defaults: UserDefaults, mixerAvailable: @escaping @MainActor () -> Bool,
                     islandTakesVolume: @escaping @MainActor () -> Bool,
                     accessibilityGranted: @escaping @MainActor () -> Bool,
                     sessionIsActive: @escaping @MainActor () -> Bool,
                     createTap: @escaping @MainActor (CGEventTapCallBack, UnsafeMutableRawPointer) -> CFMachPort?,
                     monitorTakesVolumeKeys: @escaping @MainActor () -> Bool = { false }) {
            self.defaults = defaults
            self.mixerAvailable = mixerAvailable
            self.islandTakesVolume = islandTakesVolume
            self.accessibilityGranted = accessibilityGranted
            self.sessionIsActive = sessionIsActive
            self.createTap = createTap
            self.monitorTakesVolumeKeys = monitorTakesVolumeKeys
        }

        @MainActor package static var system: Environment {
            Environment(
                defaults: .standard,
                mixerAvailable: { AppFeature.mixer.isAvailable },
                islandTakesVolume: { NotchSupport.routes(.volume) && NotchService.shared.acceptsSystemFeedback },
                accessibilityGranted: { AXIsProcessTrusted() },
                sessionIsActive: { SessionActivity.shared.isActive },
                createTap: { callback, userInfo in
                    let systemDefined = CGEventType(rawValue: CleaningSystemKeyEvent.systemDefinedEventTypeRawValue)!
                    return CGEvent.tapCreate(
                        tap: .cgSessionEventTap,
                        place: .headInsertEventTap,
                        options: .defaultTap,
                        eventsOfInterest: CGEventMask(1 << systemDefined.rawValue),
                        callback: callback,
                        userInfo: userInfo)
                },
                monitorTakesVolumeKeys: {
                    PreciseVolumeRollerService.monitorTakesVolumeKeys(
                        brightnessAvailable: AppFeature.brightness.isAvailable,
                        wantsMonitorVolumeKeys: { BrightnessService.shared.wantsMonitorVolumeKeys })
                })
        }
    }

    /// Whether the volume keys may reach a monitor's own speakers. Display
    /// controls that are not installed take no keys, and their service is
    /// not built just to say so: a launch with the mixer and no brightness
    /// starts without it.
    package static func monitorTakesVolumeKeys(brightnessAvailable: Bool,
                                               wantsMonitorVolumeKeys: () -> Bool) -> Bool {
        brightnessAvailable && wantsMonitorVolumeKeys()
    }

    private let environment: Environment

    package init(environment: Environment = .system) {
        self.environment = environment
        SessionActivity.shared.onChange { [weak self] _ in self?.syncWithPreferences() }
    }

    package func syncWithPreferences() {
        let wanted = (environment.mixerAvailable()
            && (environment.defaults[Preferences.preciseVolumeRollerEnabled]
                || environment.islandTakesVolume()))
            || environment.monitorTakesVolumeKeys()
        let wasDraining = drainingNativeKeys
        drainingNativeKeys = !wanted && nativeOutputKeysHeld.values.contains { $0 != .unchanged }
        if drainingNativeKeys && !wasDraining {
            renewNativeKeyDrain()
        } else if !drainingNativeKeys {
            nativeDrainGeneration &+= 1
        }
        if SessionActivitySupport.tapShouldRun(featureWanted: wanted || drainingNativeKeys,
                                               accessibilityGranted: environment.accessibilityGranted(),
                                               sessionIsActive: environment.sessionIsActive()) {
            start()
        } else {
            stop()
        }
    }

    package func suspend() {
        stop()
    }

    /// A keyboard can disappear without releasing its volume key. While the
    /// features are off, only repeats from a held key renew this deadline.
    private func renewNativeKeyDrain() {
        nativeDrainGeneration &+= 1
        let generation = nativeDrainGeneration
        let repeatDelay = max(NSEvent.keyRepeatDelay, NSEvent.keyRepeatInterval)
        let quietInterval = min(10, max(2, repeatDelay + 1))
        DispatchQueue.main.asyncAfter(deadline: .now() + quietInterval) { [weak self] in
            guard let self, self.nativeDrainGeneration == generation, self.drainingNativeKeys else { return }
            self.nativeOutputKeysHeld.removeAll()
            self.syncWithPreferences()
        }
    }

    package func stop() {
        removeTap()
        tapFailed = false
    }

    private func removeTap() {
        if let tap { CGEvent.tapEnable(tap: tap, enable: false) }
        if let source {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes)
        }
        if let tap { CFMachPortInvalidate(tap) }
        tap = nil
        source = nil
        gate.reset()
        notchKeyGate = NotchVolumeKeyGate()
        feedback = nil
        keyOwnership = PreciseVolumeKeyOwnership()
        nativeOutputKeysHeld.removeAll()
        drainingNativeKeys = false
        nativeDrainGeneration &+= 1
        monitorVolumeKeysHeld = [:]
    }

    private func start() {
        guard environment.accessibilityGranted() else {
            removeTap()
            tapFailed = false
            return
        }
        if let tap, !CGEvent.tapIsEnabled(tap: tap) {
            CGEvent.tapEnable(tap: tap, enable: true)
        }
        guard tap == nil else { return }

        let callback: CGEventTapCallBack = { _, type, event, userInfo in
            guard let userInfo else { return Unmanaged.passUnretained(event) }
            let service = Unmanaged<PreciseVolumeRollerService>
                .fromOpaque(userInfo)
                .takeUnretainedValue()
            // The tap's source is on the main run loop (below).
            return MainActor.assumeIsolated { service.handle(type: type, event: event) }
        }
        guard let created = environment.createTap(callback, Unmanaged.passUnretained(self).toOpaque()) else {
            tapFailed = true
            return
        }

        tap = created
        source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, created, 0)
        if let source {
            CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        }
        CGEvent.tapEnable(tap: created, enable: true)
        tapFailed = false
    }

    private func handle(type: CGEventType, event: CGEvent) -> Unmanaged<CGEvent>? {
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            if drainingNativeKeys {
                // A release may have passed while the tap was disabled.
                nativeOutputKeysHeld.removeAll()
                DispatchQueue.main.async { [weak self] in self?.syncWithPreferences() }
            } else if SessionActivity.shared.isActive, AXIsProcessTrusted(), let tap {
                CGEvent.tapEnable(tap: tap, enable: true)
            } else {
                DispatchQueue.main.async { [weak self] in self?.syncWithPreferences() }
            }
            return Unmanaged.passUnretained(event)
        }
        guard type.rawValue == CleaningSystemKeyEvent.systemDefinedEventTypeRawValue,
              let nsEvent = NSEvent(cgEvent: event),
              nsEvent.subtype.rawValue == 8 else { return Unmanaged.passUnretained(event) }
        if PreciseVolumeKeyEvents.isPosted(event) {
            return Unmanaged.passUnretained(event)
        }
        let consumed = routeVolumeKey(nsEvent, event: event)
        if drainingNativeKeys, nativeOutputKeysHeld.values.allSatisfy({ $0 == .unchanged }) {
            drainingNativeKeys = false
            DispatchQueue.main.async { [weak self] in self?.syncWithPreferences() }
        }
        return consumed ? nil : Unmanaged.passUnretained(event)
    }

    private func routeVolumeKey(_ nsEvent: NSEvent, event: CGEvent) -> Bool {
        if routeMonitorVolume(nsEvent, flags: event.flags) {
            nativeOutputKeysHeld[Int32((nsEvent.data1 >> 16) & 0xffff)] = nil
            return true
        }
        if let consumed = routeNativeOutputKey(nsEvent, event: event) { return consumed }
        guard environment.mixerAvailable() else { return false }
        if routeNotchVolume(nsEvent, event: event) { return true }
        guard environment.defaults[Preferences.preciseVolumeRollerEnabled],
              let volumePress = Self.volumePress(fromData1: nsEvent.data1) else {
            return false
        }

        if keyOwnership.leavesToSystem(
            keyCode: volumePress.keyCode, isDown: volumePress.isDown, isRepeat: volumePress.isRepeat,
            option: event.flags.contains(.maskAlternate),
            commandOrControl: !event.flags.isDisjoint(with: [.maskCommand, .maskControl])) {
            return false
        }

        guard volumePress.isDown else { return true }
        guard gate.accepts(volumePress.direction, at: ProcessInfo.processInfo.systemUptime) else {
            return true
        }
        Self.postFineStep(volumePress.keyCode)
        return true
    }

    /// Keep the original HID press together. Only a fresh down can choose this
    /// route; repeats and releases from the island or roller return to their owner.
    private func routeNativeOutputKey(_ nsEvent: NSEvent, event: CGEvent,
                                      at time: TimeInterval = ProcessInfo.processInfo.systemUptime) -> Bool? {
        let code = Int32((nsEvent.data1 >> 16) & 0xffff)
        guard let key = PreciseVolumeMediaKey(rawValue: code), key != .play else { return nil }
        let state = (nsEvent.data1 >> 8) & 0xff
        guard state == 0x0a || state == 0x0b else { return nil }
        let startsPress = state == 0x0a && nsEvent.data1 & 1 == 0
        if startsPress {
            nativeOutputKeysHeld[code] = nil
            guard environment.mixerAvailable(), pendingNotchKeys == 0 else { return nil }
            let precise = key.rollerDirection != nil
                && environment.defaults[Preferences.preciseVolumeRollerEnabled]
            guard precise || (NotchSupport.routes(.volume) && NotchService.shared.showsSystemFeedback),
                  AppVolumeMixer.shared.prefersNativeOutputKey(key) else { return nil }
            let addsFine = precise && event.flags.isDisjoint(with: [.maskAlternate, .maskCommand, .maskControl])
            nativeOutputKeysHeld[code] = addsFine ? .fine : .unchanged
        }
        guard let press = nativeOutputKeysHeld[code] else { return nil }
        if state == 0x0b { nativeOutputKeysHeld[code] = nil }
        if drainingNativeKeys && state == 0x0a && !startsPress && press != .unchanged {
            renewNativeKeyDrain()
        }
        switch press {
        case .unchanged: break
        case .suppressed:
            guard state == 0x0a, !drainingNativeKeys, let direction = key.rollerDirection,
                  gate.accepts(direction, at: time) else { return true }
            // The original down was filtered. Give each accepted repeat a
            // complete fine step; its real release still belongs to this tap.
            event.flags.formUnion([.maskAlternate, .maskShift])
            guard Self.postFineStep(code, preserving: event.flags) else { return true }
        case .fine:
            if state == 0x0a, let direction = key.rollerDirection,
               !gate.accepts(direction, at: time) {
                if startsPress { nativeOutputKeysHeld[code] = .suppressed }
                return true
            }
            event.flags.formUnion([.maskAlternate, .maskShift])
        }
        if state == 0x0a, key != .mute || startsPress { noteNativeVolumeKey(key, flags: event.flags) }
        return press == .suppressed
    }

    private func noteNativeVolumeKey(_ key: PreciseVolumeMediaKey, flags: CGEventFlags) {
        guard environment.mixerAvailable(), flags.isDisjoint(with: [.maskCommand, .maskControl]),
              !flags.contains(.maskAlternate) || flags.contains(.maskShift) else { return }
        if NotchSupport.routes(.volume), NotchService.shared.showsSystemFeedback {
            NotchService.shared.noteNativeVolumeKey(key)
        }
        AppVolumeMixer.shared.refreshNativeKeyLevelIfUnobserved(key)
    }

    /// Routes a volume press to the monitor the sound plays through, when macOS
    /// cannot set that output's volume. Every other press keeps its path. The
    /// tap only queues the change. All device I/O happens on the DDC queue.
    private func routeMonitorVolume(_ nsEvent: NSEvent, flags: CGEventFlags) -> Bool {
        guard let press = BrightnessSupport.volumeKeyEvent(
            subtype: Int(nsEvent.subtype.rawValue), data1: nsEvent.data1) else { return false }
        let code = Int32((nsEvent.data1 >> 16) & 0xffff)
        if !press.isKeyDown {
            guard monitorVolumeKeysHeld.removeValue(forKey: press.action) != nil else { return false }
            if feedback?.key == code {
                feedback?.released = true
                playFeedbackIfReady()
            }
            return true
        }
        let held = monitorVolumeKeysHeld[press.action]
        if !press.isRepeat { monitorVolumeKeysHeld[press.action] = nil }
        if press.isRepeat && held == nil { return false }
        guard let fine = BrightnessSupport.volumeKeyFineness(
            option: flags.contains(.maskAlternate), shift: flags.contains(.maskShift),
            commandOrControl: !flags.isDisjoint(with: [.maskCommand, .maskControl])),
              environment.monitorTakesVolumeKeys(),
              let output = AppVolumeMixer.shared.monitorOutput,
              press.action != .toggleMute || output.muted != nil else {
            if !press.isRepeat {
                DispatchQueue.main.async { BrightnessService.shared.rescanForUnclaimedVolumeKey() }
            }
            return press.isRepeat && held != nil
        }
        if press.isRepeat, held != output.target || press.action == .toggleMute { return true }
        monitorVolumeKeysHeld[press.action] = output.target
        let action = press.action
        // The precise volume setting applies to the monitor as it does to any
        // other output: wheel bursts are thinned by the same gate and each
        // accepted click takes the fine step.
        // A precise volume preference saved while the mixer was on does not
        // reach the monitor once the mixer is off.
        let precise = environment.mixerAvailable()
            && environment.defaults[Preferences.preciseVolumeRollerEnabled]
        if precise, case let .step(direction) = action,
           !gate.accepts(direction > 0 ? .up : .down, at: ProcessInfo.processInfo.systemUptime) {
            return true
        }
        let target = output.target
        // The monitor's speakers click like the system's own outputs: on
        // release, once the step landed, under the same feedback setting.
        feedbackStep &+= 1
        let step = feedbackStep
        feedback = NotchVolumeKeyGate.playsFeedback(
            setting: UserDefaults.standard.bool(forKey: "com.apple.sound.beep.feedback"),
            option: flags.contains(.maskAlternate), shift: flags.contains(.maskShift))
            ? (code, step, false, false) : nil
        DispatchQueue.main.async { [weak self] in
            self?.applyMonitorVolumeKey(action, target: target, fine: fine || precise, step: step)
        }
        return true
    }

    /// Applies a press that routeMonitorVolume claimed. Main thread only, where
    /// the mixer's monitor output and its request path live.
    private func applyMonitorVolumeKey(_ action: BrightnessSupport.VolumeKeyAction,
                                       target: BrightnessSupport.SpeakerTarget, fine: Bool, step: Int) {
        let mixer = AppVolumeMixer.shared
        guard mixer.monitorOutput?.target == target else {
            if feedback?.step == step { feedback = nil }
            return
        }
        func landed(_ result: AppVolumeMixer.OutputKeyResult) {
            let applied = result == .applied && mixer.monitorOutput?.target == target
            if applied { Self.showMonitorFeedback() }
            guard feedback?.step == step else { return }
            // Like macOS, the mute key clicks only when it unmutes.
            if applied, action != .toggleMute || mixer.monitorOutput?.muted == false {
                feedback?.applied = true
            } else {
                feedback = nil
            }
            playFeedbackIfReady()
        }
        switch action {
        case let .step(direction):
            let settings = BrightnessService.shared.monitorVolumeKeySettings
            mixer.requestOutputStep(level: {
                settings.requestedLevel(from: $0, direction: direction, fine: fine)
            }, raises: direction > 0, completion: landed)
        case .toggleMute:
            mixer.requestOutputMuteToggle(completion: landed)
        }
    }

    /// Shows the monitor's level after a key moved it. The island takes the
    /// notice when it can; the brightness overlay is the fallback.
    private static func showMonitorFeedback() {
        if NotchService.shared.showCurrentVolume() { return }
        guard let output = AppVolumeMixer.shared.monitorOutput else { return }
        BrightnessOSD.show(displayID: output.target.displayID, level: output.volume,
                           kind: output.muted == true ? .mutedVolume : .volume)
    }

    private func routeNotchVolume(_ nsEvent: NSEvent, event: CGEvent) -> Bool {
        let code = Int32((nsEvent.data1 >> 16) & 0xffff)
        let state = (nsEvent.data1 >> 8) & 0xff
        guard let key = PreciseVolumeMediaKey(rawValue: code), key != .play else { return false }
        let mixer = AppVolumeMixer.shared
        let action = notchKeyGate.handle(
            keyCode: code, state: state, isRepeat: nsEvent.data1 & 1 != 0,
            enabled: NotchSupport.routes(.volume) && NotchService.shared.acceptsSystemFeedback,
            acceptsNewPress: NotchService.shared.showsSystemFeedback,
            hasVolume: mixer.systemOutputVolume != nil && !mixer.outputIsMonitorSpeakers,
            hasMute: mixer.systemOutputMuted != nil && !mixer.outputIsMonitorSpeakers,
            option: event.flags.contains(.maskAlternate), shift: event.flags.contains(.maskShift),
            commandOrControl: event.flags.contains(.maskCommand) || event.flags.contains(.maskControl))
        if action == .passThrough { return false }
        if action == .consume {
            if state == 0x0b, feedback?.key == code {
                feedback?.released = true
                playFeedbackIfReady()
            }
            return true
        }
        let precise = environment.defaults[Preferences.preciseVolumeRollerEnabled]
        if precise, let direction = key.rollerDirection,
           !gate.accepts(direction, at: ProcessInfo.processInfo.systemUptime) { return true }
        feedbackStep &+= 1
        let step = feedbackStep
        // Like macOS, the mute key clicks only when it unmutes. The toggle
        // follows the output's own reading, so its result decides that below.
        feedback = NotchVolumeKeyGate.playsFeedback(
            setting: UserDefaults.standard.bool(forKey: "com.apple.sound.beep.feedback"),
            option: event.flags.contains(.maskAlternate), shift: event.flags.contains(.maskShift))
            ? (code, step, false, false) : nil
        let fine = precise || (event.flags.contains(.maskAlternate) && event.flags.contains(.maskShift))
        let fallback = event.copy()
        let lifetime = mixer.currentOutputControlLifetime
        // CoreAudio can wait for a reconnecting device. Never hold the event
        // tap's reply while reading or writing the audio driver.
        pendingNotchKeys += 1
        DispatchQueue.main.async { [weak self] in
            guard mixer.currentOutputControlLifetime == lifetime, !mixer.outputIsMonitorSpeakers else {
                self?.pendingNotchKeys -= 1
                return
            }
            let completion: (AppVolumeMixer.OutputKeyResult) -> Void = { result in
                defer { self?.pendingNotchKeys -= 1 }
                let applied = result == .applied
                if let self, self.feedback?.step == step {
                    // The forwarded native press plays its own feedback.
                    if applied { self.feedback?.applied = true; self.playFeedbackIfReady() }
                    else { self.feedback = nil }
                }
                if result == .fallback, let fallback {
                    if precise, key.rollerDirection != nil {
                        fallback.flags.formUnion([.maskAlternate, .maskShift])
                    }
                    self?.noteNativeVolumeKey(key, flags: fallback.flags)
                    fallback.setIntegerValueField(.eventSourceUserData, value: PreciseVolumeKeyEvents.postedMarker)
                    fallback.post(tap: .cgSessionEventTap)
                    Self.postForwardedRelease(code, flags: fallback.flags)
                }
            }
            // Both keys start from the device's own reading, so the island
            // shows the result once it has been applied. A native fallback
            // publishes its state through the listeners.
            if key == .mute {
                mixer.requestOutputMuteToggle { result in
                    if result == .applied, mixer.systemOutputMuted == true, self?.feedback?.step == step {
                        self?.feedback = nil
                    }
                    completion(result)
                    if result == .applied { NotchService.shared.showCurrentVolume() }
                }
            } else if mixer.systemOutputVolume != nil {
                let direction = key == .volumeUp ? 1 : -1
                mixer.requestOutputStep(level: {
                    NotchSupport.volumeLevel(current: $0, direction: direction, fine: fine)
                }, completion: { result in
                    completion(result)
                    if result == .applied { NotchService.shared.showCurrentVolume() }
                })
            } else { completion(.fallback) }
        }
        return true
    }

    /// The click macOS plays after a volume change, under its "Play feedback
    /// when volume is changed" setting.
    package static func playVolumeFeedback() {
        guard UserDefaults.standard.bool(forKey: "com.apple.sound.beep.feedback") else { return }
        volumeFeedback?.stop()
        volumeFeedback?.play()
    }

    private func playFeedbackIfReady() {
        guard let feedback, feedback.applied, feedback.released else { return }
        self.feedback = nil
        Self.volumeFeedback?.stop()
        Self.volumeFeedback?.play()
    }

    private static func postForwardedRelease(_ code: Int32, flags: CGEventFlags) {
        let modifiers = UInt(flags.rawValue) & NSEvent.ModifierFlags.deviceIndependentFlagsMask.rawValue
        let event = NSEvent.otherEvent(with: .systemDefined, location: .zero,
                                      modifierFlags: NSEvent.ModifierFlags(rawValue: 0xB00 | modifiers),
                                      timestamp: 0, windowNumber: 0, context: nil,
                                      subtype: 8, data1: Int(code << 16) | 0xB00, data2: -1)?.cgEvent
        event?.setIntegerValueField(.eventSourceUserData, value: PreciseVolumeKeyEvents.postedMarker)
        event?.post(tap: .cgSessionEventTap)
    }

    private static func volumePress(fromData1 data1: Int) -> (keyCode: Int32,
                                                             direction: PreciseVolumeRollerDirection,
                                                             isDown: Bool,
                                                             isRepeat: Bool)? {
        let keyCode = Int32((data1 >> 16) & 0xffff)
        guard let mediaKey = PreciseVolumeMediaKey(rawValue: keyCode),
              let direction = mediaKey.rollerDirection else { return nil }
        let state = (data1 >> 8) & 0xff
        return (keyCode, direction, state == 0x0a, data1 & 1 != 0)
    }

    @discardableResult
    private static func postFineStep(_ keyCode: Int32, preserving flags: CGEventFlags = []) -> Bool {
        let pair = PreciseVolumeKeyEvents.fineStep(keyCode, preserving: flags)
        guard !pair.isEmpty else { return false }
        pair.forEach { $0.post(tap: .cghidEventTap) }
        return true
    }
}
