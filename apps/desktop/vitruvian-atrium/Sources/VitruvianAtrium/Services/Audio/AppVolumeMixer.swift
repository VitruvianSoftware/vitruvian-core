// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Accelerate
import AppKit
import AudioToolbox
import Combine
import CoreAudio
import CoreAudioTapCompat
import Darwin
import VitruvianAtriumCore
import VitruvianAtriumDesign

package struct MixerOutputDevice: Identifiable, Equatable {
    package let id: String
    package let uid: String
    package let name: String
    package let isDefault: Bool
    package let isHeadphones: Bool
    package let isAirPlay: Bool
    package let canBeDefaultOutput: Bool
    package let canBeDefaultSystemOutput: Bool
    package let priorityTier: MixerRoutingSupport.PriorityTier
    fileprivate let audioObjectID: AudioObjectID

    // Spelled out because a memberwise initializer never leaves its module.
    package init(id: String, uid: String, name: String, isDefault: Bool, isHeadphones: Bool,
                 isAirPlay: Bool = false, canBeDefaultOutput: Bool, canBeDefaultSystemOutput: Bool,
                 priorityTier: MixerRoutingSupport.PriorityTier, audioObjectID: AudioObjectID) {
        self.id = id
        self.uid = uid
        self.name = name
        self.isDefault = isDefault
        self.isHeadphones = isHeadphones
        self.isAirPlay = isAirPlay
        self.canBeDefaultOutput = canBeDefaultOutput
        self.canBeDefaultSystemOutput = canBeDefaultSystemOutput
        self.priorityTier = priorityTier
        self.audioObjectID = audioObjectID
    }
}

/// One app in the mixer: every audio-producing process it is responsible for,
/// rolled into a single row.
package struct MixerApp: Identifiable, Equatable {
    /// Identifies the row and its engine while the app runs.
    package let id: String
    /// The key this row's volume and route are saved under: bundle id, or
    /// display name for a process without one. Nil when neither exists; such
    /// a row is still listed and adjustable, but writes nothing to disk.
    package let persistenceID: String?
    package let ownerPid: pid_t
    package let name: String
    package let audioObjects: [AudioObjectID]
    /// True while the app is actually emitting sound right now (shown as a
    /// live indicator). Apps appear in the mixer even when momentarily silent,
    /// as long as they hold an audio connection.
    package let isPlaying: Bool
    /// The app's audio is left untouched: no slider or routing, unity volume.
    /// Keep its row visible so its absence doesn't read as a bug (issue #177).
    package var isBypassed: Bool = false
    /// Discord and Teams can opt back into volume control when not sharing audio.
    package var supportsVolumeOverride: Bool = false
    /// A manual universal switch found this process still playing elsewhere.
    /// Keep its route at unity too, without saving a per-app device preference.
    package var universalOutputRouteUID: String? = nil
    package var selectedOutputDeviceUID: String?
    package var effectiveOutputDeviceUID: String?
    package var outputDeviceUnavailable: Bool
    package var volume: Double

    package var identity: MixerRowIdentity {
        MixerRowIdentity(rowID: id, persistenceID: persistenceID)
    }

    // Spelled out because a memberwise initializer never leaves its module.
    package init(id: String, persistenceID: String?, ownerPid: pid_t, name: String, audioObjects: [AudioObjectID], isPlaying: Bool, isBypassed: Bool = false, supportsVolumeOverride: Bool = false, universalOutputRouteUID: String? = nil, selectedOutputDeviceUID: String? = nil, effectiveOutputDeviceUID: String? = nil, outputDeviceUnavailable: Bool, volume: Double) {
        self.id = id
        self.persistenceID = persistenceID
        self.ownerPid = ownerPid
        self.name = name
        self.audioObjects = audioObjects
        self.isPlaying = isPlaying
        self.isBypassed = isBypassed
        self.supportsVolumeOverride = supportsVolumeOverride
        self.universalOutputRouteUID = universalOutputRouteUID
        self.selectedOutputDeviceUID = selectedOutputDeviceUID
        self.effectiveOutputDeviceUID = effectiveOutputDeviceUID
        self.outputDeviceUnavailable = outputDeviceUnavailable
        self.volume = volume
    }
}

/// An app the user took out of the mixer list, remembered by name so it can
/// be brought back even while it is not running (issue #300).
package struct MixerHiddenApp: Identifiable, Equatable {
    package let id: String
    package let name: String

    // Spelled out because a memberwise initializer never leaves its module.
    package init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

/// Per-app volume control, something macOS does not offer natively.
///
/// For every app the user turns down or routes to a specific output, a muted
/// CoreAudio process tap removes the app's sound from the original output, and
/// an aggregate device re-renders the tapped stream with the chosen gain. Apps
/// already following the system default at 100% are left untouched unless the
/// user explicitly chooses a per-app output.
@MainActor
package final class AppVolumeMixer: ObservableObject {
    package static let shared = AppVolumeMixer()

    nonisolated package static var isSupported: Bool {
        if #available(macOS 14.4, *) { return true }
        return false
    }

    /// Volumes run 0...2: 1.0 is 100% (unity gain), up to 2.0 is a
    /// 200% boost for sources that play too quietly.
    nonisolated package static let maxVolume: Double = 2.0

    @Published package private(set) var apps: [MixerApp] = []
    @Published package private(set) var outputDevices: [MixerOutputDevice] = []
    @Published package private(set) var currentOutputDeviceUID: String? {
        didSet {
            if currentOutputDeviceUID != oldValue, outputControl.device != nil {
                removeOutputControlListeners()
            }
        }
    }
    @Published package private(set) var currentSystemSoundOutputDeviceUID: String?
    @Published package private(set) var systemOutputVolume: Double?
    @Published package private(set) var systemOutputMuted: Bool?
    /// The output's volume and mute as CoreAudio reports them. The published
    /// pair above shows the monitor's speakers instead while one carries the
    /// sound; see `republishSystemOutput()`.
    private var coreAudioOutputVolume: Double? = nil { didSet { republishSystemOutput() } }
    private var coreAudioOutputMuted: Bool? = nil { didSet { republishSystemOutput() } }
    /// The monitor whose speakers carry the sound, when its speakers are on and
    /// macOS cannot set that output's volume. Kept current by the brightness service.
    package private(set) var monitorOutput: BrightnessSupport.MonitorSpeakerOutput? = nil {
        didSet { republishSystemOutput() }
    }
    @Published package private(set) var outputSwitchError: String?
    /// Set when tap creation fails with a permission error, so the panel can
    /// point at the System Audio Recording consent.
    @Published package private(set) var needsPermission = false
    /// Apps kept out of the list (issue #300), including the Finder when its
    /// own toggle hides it, so the panel can offer to bring any of them back.
    @Published package private(set) var hiddenApps: [MixerHiddenApp] = []

    private var engines: [String: any GainEngine] = [:]
    /// Arbitrates the engine builds running off-main: it suppresses duplicate
    /// builds while a slider keeps dragging, and discards a build that lands
    /// after the mixer moved on (which would leave two live taps on one app).
    private var builds = MixerEngineBuilds()
    /// When each row's engine last changed, so a row whose audio objects
    /// flicker is rebuilt once instead of once per notification.
    private var engineChangeAt: [String: Double] = [:]
    /// When each row's audio last went away. Kept apart from the change stamp
    /// above: the wait before letting a tap go has to be measured from the
    /// moment the audio disappeared, not from whenever the tap was built.
    private var objectsLostAt: [String: Double] = [:]
    /// The last render count seen for each row's engine, so reconciliation
    /// can tell an engine that is rendering from one the HAL quietly stopped
    /// driving after sleep or a device reconfiguration (issue #341).
    private var engineRenderProgress: [String: MixerRoutingSupport.EngineRenderObservation] = [:]
    /// A dead audio path gets one replacement. If that exact replacement also
    /// never renders, the row stays untapped so system audio fails open.
    private var engineRecovery = MixerEngineRecovery()
    private var configurationRepairs: [String: CFAbsoluteTime] = [:]
    private var engineReconcilePending = false
    /// Volumes and routes of rows without a bundle id: adjustable while the
    /// process runs, never written to disk.
    private var sessionVolumes: [String: Double] = [:]
    private var sessionRoutes: [String: String] = [:]
    /// A manual "all apps" choice only changes the system default. Kept as a
    /// request, it moved apps still on another output to the default, which
    /// also caught apps playing through an output of their own, such as a
    /// call on a headset, and it outlived the session. The routing that reads
    /// it stays dormant until it can tell those apps apart; an app that keeps
    /// its old device can be given an output of its own, which holds at 100%.
    private var universalOutputDeviceUID: String? {
        nil
    }
    private var lastAudibleVolume: [String: Double] = [:]
    private var listenerInstalled = false
    /// Device priority needs the output/default substrate without per-app
    /// process discovery. A feature transition restarts the listener set when
    /// this mode changes, so priority-only operation never scans processes.
    private var processMonitoringEnabled = false
    /// Whether this mixer started AirPlay tracking. Only then is there a
    /// manager to stop: creating one loads the private routing stack, which
    /// audio priority and the output switcher alone never need.
    private var airPlayActive = false
    /// The global HAL listeners (devices, default output, process list), kept
    /// so stop() can remove each one again when the mixer leaves the hub.
    private var globalListeners: [AudioObjectPropertySelector] = []
    /// Running-state listeners per live process object, kept so every
    /// registration can be removed when the process disappears.
    private var runningListeners: [AudioObjectID: Set<AudioObjectPropertySelector>] = [:]
    /// Volume and mute belong to the current output device, not the HAL's
    /// system object, so these listeners move whenever that device changes.
    private var outputControlListenerAddresses: [AudioObjectPropertyAddress] = []
    private var stopped = false
    /// Waking can invalidate a live tap without an audio notification, so it
    /// requests a fresh snapshot and restarts the render observations.
    private var wakeObserver: NSObjectProtocol?
    private var lastAutomaticLoweredOutputUID: String?
    /// The output volume as it was before the headphone disconnect protection
    /// lowered it, so the speakers can be handed back the way they were found.
    private var loweredOutput: LoweredOutput?
    private var refreshPending = false
    private var lastListenerRefreshAt: CFAbsoluteTime = 0
    /// Decides which HAL pass gets to publish: one reader at a time, and a
    /// pass the mixer no longer wants is dropped rather than publishing state
    /// that is already out of date.
    private var refresh = MixerRefreshCoordinator()
    private let buildQueue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.mixer", qos: .userInitiated)
    /// Every CoreAudio property read runs here, and every HAL notification is
    /// delivered here. Reads serialize behind the audio daemon's device state,
    /// so while a device is being reconfigured (headphones pairing, an
    /// interface renegotiating, a display with audio waking) a single read can
    /// wait for as long as the daemon holds that device — and a reconfiguration
    /// is exactly what fires the listeners in the first place.
    ///
    /// Deliberately not `buildQueue`: creating a tap and its aggregate device
    /// takes far longer than reading a property, and the panel must never wait
    /// behind one to learn which devices exist.
    private let halQueue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.mixer.hal", qos: .userInitiated)

    /// The default output's volume and mute, for the output whose listeners
    /// this mixer holds.
    private lazy var outputControl: MixerOutputControl = {
        let halQueue = self.halQueue
        return MixerOutputControl(host: MixerOutputControl.Host(
            hal: { halQueue.async(execute: $0) },
            halAfter: { delay, work in halQueue.asyncAfter(deadline: .now() + delay, execute: work) },
            main: { work in DispatchQueue.main.async { work() } },
            after: { delay, work in
                DispatchQueue.main.asyncAfter(deadline: .now() + delay) { MainActor.assumeIsolated { work() } }
            },
            defaultOutput: { Self.defaultOutputDeviceID() },
            volumeIsSettable: { Self.hasSettableOutputVolume(for: $0) },
            volume: { Self.outputVolume(for: $0) },
            muted: { Self.outputMuted(for: $0) },
            setVolume: { Self.setOutputVolume($0, for: $1) },
            setVolumeWithoutFallback: { Self.setOutputVolume($0, for: $1, permitsFallback: false) },
            setMuted: { Self.setOutputMuted($0, for: $1) },
            requiresQuantizedKeys: { Self.requiresQuantizedOutputKeys(for: $0) },
            hasSettableScalar: { Self.hasSettableScalarOutput(for: $0, matching: $1) },
            quantizedVolume: { Self.quantizedOutputVolume($0, for: $1) },
            setScalarVolume: { Self.setOutputScalarVolume($0, for: $1) },
            uptime: { ProcessInfo.processInfo.systemUptime },
            isListening: { [weak self] in self?.listenerInstalled == true },
            volumeChanged: { [weak self] in self?.coreAudioOutputVolume = $0 },
            mutedChanged: { [weak self] in self?.coreAudioOutputMuted = $0 },
            outputsChanged: { [weak self] in self?.scheduleListenerRefresh() }))
    }()

    private init() {}

    // MARK: - Lifecycle

    /// System device observation is shared with Audio device priority and the
    /// output switcher. The per-app portion still follows only Volume mixer.
    package func syncWithPreferences() {
        let needs = MixerRoutingSupport.observationNeeds(isAvailable: { $0.isAvailable })
        guard needs.devices else {
            stop()
            return
        }

        if listenerInstalled, processMonitoringEnabled != needs.processes {
            stop()
        }
        start()
    }

    /// Starts watching audio processes. Saved volumes re-apply as soon as the
    /// matching app produces sound — no panel interaction needed.
    package func start() {
        stopped = false
        processMonitoringEnabled = AppFeature.mixer.isAvailable
        if processMonitoringEnabled {
            publishHiddenApps()
            // Created here, on the main thread, before any refresh reads the
            // AirPlay snapshot from the HAL queue.
            AirPlayRouteManager.shared.activate { [weak self] in
                self?.refreshApps()
            }
            airPlayActive = true
        }
        guard !listenerInstalled else {
            refreshApps()
            return
        }
        listenerInstalled = true
        installListener(selector: kAudioHardwarePropertyDevices)
        installListener(selector: kAudioHardwarePropertyDefaultOutputDevice)
        installListener(selector: kAudioHardwarePropertyDefaultSystemOutputDevice)
        if processMonitoringEnabled, Self.isSupported {
            installListener(selector: kAudioHardwarePropertyProcessObjectList)
        }
        if wakeObserver == nil {
            wakeObserver = NSWorkspace.shared.notificationCenter.addObserver(
                forName: NSWorkspace.didWakeNotification,
                object: nil, queue: .main) { [weak self] _ in
                // Delivered on the main queue.
                MainActor.assumeIsolated {
                    guard let self else { return }
                    // A wake can wedge an engine while leaving the HAL snapshot
                    // byte-identical, and apply() skips reconciliation when
                    // nothing changed. Dropping the stored render observations
                    // and reconciling directly arms the note-then-recheck
                    // sequence deterministically, so a frozen engine is caught
                    // even on a quiet wake.
                    self.engineRenderProgress.removeAll()
                    self.engineRecovery.clearAll()
                    // An output that drops away during sleep can come back under
                    // the same object ID without the volume and mute listeners
                    // registered on it, and the level it reports then goes stale.
                    // Forgetting the registration makes this refresh subscribe again.
                    self.removeOutputControlListeners()
                    self.refreshApps()
                    self.reconcileEngines(with: self.apps)
                    self.scheduleEngineReconcile(after: 2)
                }
            }
        }
        refreshApps()
    }

    /// Tears every tap down so all apps return to untouched system output, and
    /// hands back the one system setting the mixer changes on its own.
    package func stopAll() {
        stopped = true
        builds.invalidateAll()
        for engine in engines.values { engine.stop() }
        engines.removeAll()
        configurationRepairs.removeAll()
        engineChangeAt.removeAll()
        objectsLostAt.removeAll()
        engineRenderProgress.removeAll()
        engineRecovery.clearAll()
        restoreLoweredOutputVolume()
    }

    /// Full teardown for the hub: taps, per-process listeners and the global
    /// HAL listeners all go away, and the published state empties out.
    package func stop() {
        stopAll()
        sessionVolumes.removeAll()
        sessionRoutes.removeAll()
        // A refresh already reading the HAL must not publish into a mixer that
        // is no longer watching, nor re-register the listeners just removed.
        refresh.discardInFlight()
        pruneRunningListeners(keeping: [])
        removeGlobalListeners()
        if let wakeObserver {
            NSWorkspace.shared.notificationCenter.removeObserver(wakeObserver)
            self.wakeObserver = nil
        }
        if airPlayActive {
            AirPlayRouteManager.shared.deactivate()
            airPlayActive = false
        }
        if !apps.isEmpty { apps = [] }
        if !hiddenApps.isEmpty { hiddenApps = [] }
        if !outputDevices.isEmpty { outputDevices = [] }
        if currentOutputDeviceUID != nil { currentOutputDeviceUID = nil }
        if currentSystemSoundOutputDeviceUID != nil { currentSystemSoundOutputDeviceUID = nil }
        outputControl.forget()
        refreshMonitorOutput()
        if outputSwitchError != nil { outputSwitchError = nil }
        if needsPermission { needsPermission = false }
        processMonitoringEnabled = false
    }

    /// What the audio system calls when something changes.
    ///
    /// Deliberately the smallest possible answer: the system decides which
    /// thread this arrives on and it is not always the same one, so all it
    /// does is ask the main thread for a refresh and return. Everything the
    /// refresh then reads from the audio system happens away from the main
    /// thread.
    ///
    /// This is the plain callback rather than the closure form on purpose.
    /// Handing a closure back to be removed never matches the one that was
    /// registered: the call answers that it worked and the listener stays,
    /// which measured as two live registrations after one removal and one
    /// re-registration. Matching on this function and the pointer below works.
    private static let listenerCallback: AudioObjectPropertyListenerProc = { _, _, _, client in
        guard let client else { return noErr }
        let mixer = Unmanaged<AppVolumeMixer>.fromOpaque(client).takeUnretainedValue()
        DispatchQueue.main.async { mixer.scheduleListenerRefresh() }
        return noErr
    }

    private static let outputControlListenerCallback: AudioObjectPropertyListenerProc = {
        device, _, _, client in
        guard let client else { return noErr }
        let mixer = Unmanaged<AppVolumeMixer>.fromOpaque(client).takeUnretainedValue()
        DispatchQueue.main.async { mixer.outputControl.refresh(device) }
        return noErr
    }

    /// Identifies these registrations as ours. Unretained is safe here and
    /// only here: the mixer is a single instance that lives as long as the app.
    private var listenerClient: UnsafeMutableRawPointer {
        Unmanaged.passUnretained(self).toOpaque()
    }

    private func installListener(selector: AudioObjectPropertySelector) {
        var address = AudioObjectPropertyAddress(mSelector: selector,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        guard AudioObjectAddPropertyListener(AudioObjectID(kAudioObjectSystemObject),
                                             &address,
                                             Self.listenerCallback,
                                             listenerClient) == noErr else { return }
        globalListeners.append(selector)
    }

    private func removeGlobalListeners() {
        guard listenerInstalled else { return }
        listenerInstalled = false
        removeOutputControlListeners()
        for selector in globalListeners {
            var address = AudioObjectPropertyAddress(mSelector: selector,
                                                     mScope: kAudioObjectPropertyScopeGlobal,
                                                     mElement: kAudioObjectPropertyElementMain)
            AudioObjectRemovePropertyListener(AudioObjectID(kAudioObjectSystemObject),
                                              &address,
                                              Self.listenerCallback,
                                              listenerClient)
        }
        globalListeners.removeAll()
    }

    /// Registers the followed output's listeners once; a refresh that finds
    /// them missing tries again.
    private func subscribeToOutputControls(of device: AudioObjectID?) {
        guard let device, outputControlListenerAddresses.isEmpty else { return }

        let selectors = Self.outputVolumeSelectors + [kAudioDevicePropertyMute]
        for selector in selectors {
            var address = AudioObjectPropertyAddress(mSelector: selector,
                                                     mScope: kAudioObjectPropertyScopeOutput,
                                                     mElement: kAudioObjectPropertyElementMain)
            guard AudioObjectHasProperty(device, &address) else { continue }
            if AudioObjectAddPropertyListener(device, &address,
                                              Self.outputControlListenerCallback,
                                              listenerClient) == noErr {
                outputControlListenerAddresses.append(address)
            }
        }
    }

    private func removeOutputControlListeners() {
        if let device = outputControl.device {
            for var address in outputControlListenerAddresses {
                AudioObjectRemovePropertyListener(device, &address,
                                                  Self.outputControlListenerCallback,
                                                  listenerClient)
            }
        }
        outputControlListenerAddresses.removeAll()
        outputControl.end()
    }

    private func subscribeToRunningChanges(of object: AudioObjectID) {
        for selector in Self.runningListenerSelectors
        where runningListeners[object]?.contains(selector) != true {
            var address = Self.runningAddress(selector)
            if AudioObjectAddPropertyListener(object, &address,
                                              Self.listenerCallback, listenerClient) == noErr {
                runningListeners[object, default: []].insert(selector)
            }
        }
    }

    /// Drops the listeners of process objects that no longer exist. Removal on
    /// a dead object can fail; the entry is forgotten either way. Object ids do
    /// come back (the HAL reuses them for later processes), and a returning id
    /// is simply subscribed again on the next refresh.
    private func pruneRunningListeners(keeping current: Set<AudioObjectID>) {
        for object in runningListeners.keys.filter({ !current.contains($0) }) {
            guard let selectors = runningListeners.removeValue(forKey: object) else { continue }
            for selector in selectors {
                var address = Self.runningAddress(selector)
                AudioObjectRemovePropertyListener(object, &address,
                                                  Self.listenerCallback, listenerClient)
            }
        }
    }

    /// Some HAL versions change IsRunningOutput without sending its listener
    /// notification. IsRunning also reports output IO starting and stopping;
    /// keep both because input IO can already be running when output changes.
    private static let runningListenerSelectors: [AudioObjectPropertySelector] = [
        kAudioProcessPropertyIsRunningOutput, kAudioProcessPropertyIsRunning,
        kAudioProcessPropertyDevices,
    ]

    nonisolated private static func runningAddress(_ selector: AudioObjectPropertySelector) -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress(mSelector: selector,
                                   mScope: selector == kAudioProcessPropertyDevices
                                       ? kAudioObjectPropertyScopeOutput : kAudioObjectPropertyScopeGlobal,
                                   mElement: kAudioObjectPropertyElementMain)
    }

    /// One hardware event fires several of the listeners above back-to-back
    /// (device list, default device, process list, plus one IsRunningOutput per
    /// process), and a busy audio HAL can keep that stream going for as long as
    /// the panel is open. An isolated notification still refreshes immediately
    /// (headphone unplug must react now); a burst is coalesced into one trailing
    /// refresh so the panel does not redraw once per listener.
    private func scheduleListenerRefresh() {
        guard !refreshPending else { return }
        let now = CFAbsoluteTimeGetCurrent()
        let elapsed = now - lastListenerRefreshAt
        if elapsed >= Self.listenerRefreshInterval {
            lastListenerRefreshAt = now
            refreshApps()
            return
        }
        refreshPending = true
        let delay = Self.listenerRefreshInterval - elapsed
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self] in
            guard let self else { return }
            self.refreshPending = false
            self.lastListenerRefreshAt = CFAbsoluteTimeGetCurrent()
            self.refreshApps()
        }
    }

    private static let listenerRefreshInterval: CFAbsoluteTime = 0.2

    // MARK: - Volume API (panel)

    /// Whether the output in use is a monitor's own speakers. The panel and the
    /// volume keys then work on the monitor's level instead of CoreAudio's.
    package var outputIsMonitorSpeakers: Bool { monitorOutput != nil }

    /// Main thread. A physical key must not overtake an earlier HAL write or
    /// the native events that its completion still has to post.
    package func prefersNativeOutputKey(_ key: PreciseVolumeMediaKey) -> Bool {
        !outputIsMonitorSpeakers && outputControl.prefersNativeKey(key)
    }

    /// Native presses pass through the tap before macOS updates the output.
    /// If this control has no listener, collect its actual level after the press.
    package func refreshNativeKeyLevelIfUnobserved(_ key: PreciseVolumeMediaKey) {
        guard key != .play, let device = outputControl.device else { return }
        let nativeVolumeSteps = outputControl.volumeStepsNeedNativeKeys
        let observed = outputControlListenerAddresses.contains { address in
            if key == .mute { return address.mSelector == kAudioDevicePropertyMute }
            if nativeVolumeSteps {
                return address.mSelector == kAudioHardwareServiceDeviceProperty_VirtualMainVolume
            }
            return Self.outputVolumeSelectors.contains(address.mSelector)
        }
        if observed { outputControl.cancelUnobservedKeyRead() }
        else { outputControl.refresh(device, unobservedKey: true) }
    }

    /// The followed output's lifetime and key generation, for a native key
    /// to tell whether a later level change can still be its own.
    package var currentOutputControlLifetime: UUID { outputControl.currentLifetime }
    package var currentOutputKeyGeneration: Int { outputControl.currentKeyGeneration }

    /// Reads which monitor, if any, carries the sound. The brightness service
    /// calls this when its display list or the default output changes. Main
    /// thread only.
    package func refreshMonitorOutput() {
        let next = BrightnessService.shared.monitorSpeakerOutput()
        if next != monitorOutput { monitorOutput = next }
    }

    /// The published pair shows the monitor's levels while it carries the sound
    /// and CoreAudio's otherwise. A monitor at zero without a recoverable
    /// mute state publishes no mute control.
    private func republishSystemOutput() {
        let shown = Self.presentedOutput(monitor: monitorOutput, coreAudioVolume: coreAudioOutputVolume,
                                         coreAudioMuted: coreAudioOutputMuted)
        if systemOutputVolume != shown.volume { systemOutputVolume = shown.volume }
        if systemOutputMuted != shown.muted { systemOutputMuted = shown.muted }
    }

    /// The level and mute the panel, the island and the keys show: the
    /// monitor's while its speakers carry the sound, CoreAudio's otherwise.
    nonisolated package static func presentedOutput(monitor: BrightnessSupport.MonitorSpeakerOutput?,
                                                    coreAudioVolume: Double?,
                                                    coreAudioMuted: Bool?) -> (volume: Double?, muted: Bool?) {
        guard let monitor else { return (coreAudioVolume, coreAudioMuted) }
        return (monitor.volume, monitor.muted)
    }

    /// See `MixerOutputControl.requestAdjustment`. A monitor's speakers take
    /// the request on the brightness queue instead.
    package func requestOutputAdjustment(volume: Double? = nil, muted: Bool? = nil,
                                 completion: @escaping (Bool) -> Void = { _ in }) {
        if let monitor = monitorOutput {
            guard volume?.isFinite != false else { completion(false); return }
            BrightnessService.shared.requestSpeakers(.set(volume: volume, muted: muted),
                                                     target: monitor.target, completion: completion)
            return
        }
        outputControl.requestAdjustment(volume: volume, muted: muted, completion: completion)
    }

    /// What a volume or mute key came to (`MixerOutputControl.KeyResult`).
    package typealias OutputKeyResult = MixerOutputControl.KeyResult

    /// See `MixerOutputControl.requestStep`. `raises` tells a monitor's
    /// speakers which way the key went, so a raise can lift their mute.
    package func requestOutputStep(level: @escaping (Double) -> Double, raises: Bool = false,
                           completion: @escaping (OutputKeyResult) -> Void = { _ in }) {
        if let monitor = monitorOutput {
            BrightnessService.shared.requestSpeakers(.step(levels: [level], raises: raises),
                                                     target: monitor.target, requiresKeys: true) {
                completion($0 ? .applied : .unconfirmed)
            }
            return
        }
        outputControl.requestStep(level: level, completion: completion)
    }

    /// See `MixerOutputControl.requestMuteToggle`.
    package func requestOutputMuteToggle(completion: @escaping (OutputKeyResult) -> Void = { _ in }) {
        if let monitor = monitorOutput {
            guard monitor.muted != nil else { completion(.fallback); return }
            BrightnessService.shared.requestSpeakers(.toggleMute, target: monitor.target, requiresKeys: true) {
                completion($0 ? .applied : .unconfirmed)
            }
            return
        }
        outputControl.requestMuteToggle(completion: completion)
    }

    /// A value the UI would round to 100% counts as unity. Without an output
    /// route to enforce, that restores untouched passthrough; otherwise the
    /// route keeps running at unity gain.
    private func isUnity(_ volume: Double) -> Bool { MixerRoutingSupport.isUnity(volume) }

    package func setVolume(_ volume: Double, for app: MixerApp) {
        guard !app.isBypassed else { return }
        engineRecovery.clear(app.id)
        let clamped = Defaults.sanitizedAppVolume(volume)
        persistVolume(clamped, for: app)
        if clamped > 0.001 { lastAudibleVolume[app.id] = clamped }
        if let index = apps.firstIndex(where: { $0.id == app.id }) {
            apps[index].volume = clamped
            let updated = apps[index]
            applyRouting(for: updated)
        } else {
            applyRouting(for: app)
        }
        // Changing gain alone cannot revive a stalled aggregate. Check the
        // render path as well, including when the HAL snapshot did not change.
        reconcileEngines(with: apps)
    }

    package func setOutputDeviceUID(_ uid: String?, for app: MixerApp) {
        guard !app.isBypassed else { return }
        if uid == MixerRoutingSupport.airPlaySpeakerChoiceID {
            chooseAirPlaySpeaker(for: app)
            return
        }
        engineRecovery.clear(app.id)
        let sanitized = Defaults.sanitizedAppOutputDeviceUID(uid)
        persistOutputDeviceUID(sanitized, for: app)
        refresh.discardInFlight()
        if let sanitized, MixerRoutingSupport.isAirPlaySentinel(sanitized), !AirPlayRouteManager.shared.isConnected {
            // After the menu that asked for it closes, so the list opens at the pointer.
            DispatchQueue.main.async { AirPlayRouteManager.shared.presentPicker() }
        }
        if let index = apps.firstIndex(where: { $0.id == app.id }) {
            apps[index].selectedOutputDeviceUID = sanitized
            applyOutputRoute(to: &apps[index],
                             savedOutputs: savedOutputDeviceUIDs(),
                             availableUIDs: MixerRoutingSupport.routableOutputUIDs(
                                outputDevices.map(\.uid),
                                airPlayConnected: AirPlayRouteManager.isSpeakerConnected),
                             defaultUID: currentOutputDeviceUID)
            // The running tap is left alone here: applyRouting builds the one
            // for the new device first and only then stops this one, so the
            // sound never falls back to the old output in between.
            applyRouting(for: apps[index])
        }
        refreshApps()
    }

    /// Choosing a speaker from an app's menu sends that app to AirPlay too,
    /// and opens the speaker list even while one is already picked.
    private func chooseAirPlaySpeaker(for app: MixerApp) {
        let routed = app.selectedOutputDeviceUID.map(MixerRoutingSupport.isAirPlaySentinel) == true
        let connected = AirPlayRouteManager.shared.isConnected
        // Without a speaker, routing the app opens the list on its own.
        if !routed { setOutputDeviceUID(AirPlayRouteManager.airPlaySentinelUID, for: app) }
        if routed || connected {
            DispatchQueue.main.async { AirPlayRouteManager.shared.presentPicker() }
        }
    }

    @discardableResult
    package func setUniversalOutputDeviceUID(_ uid: String) -> Bool {
        setDefaultOutputDeviceUID(uid)
    }

    /// Priority changes only the normal system default. Unlike the manual
    /// universal picker, this must not erase explicit per-app routes or
    /// block the main thread while a device is being reconfigured.
    package func setPriorityOutputDeviceUID(_ uid: String) {
        guard let sanitized = Defaults.sanitizedAppOutputDeviceUID(uid),
              let device = outputDevices.first(where: {
                  $0.uid == sanitized && $0.canBeDefaultOutput
              }) else {
            outputSwitchError = L10n.shared.s.mixerOutputUnavailable
            refreshApps()
            return
        }

        halQueue.async { [weak self] in
            let status = Self.setDefaultDevice(
                device.audioObjectID,
                selector: kAudioHardwarePropertyDefaultOutputDevice)
            DispatchQueue.main.async {
                guard let self, self.listenerInstalled else { return }
                if status == noErr {
                    if self.outputSwitchError != nil { self.outputSwitchError = nil }
                } else {
                    let message = "OSStatus \(status)"
                    if self.outputSwitchError != message { self.outputSwitchError = message }
                }
                // Let the HAL snapshot publish the actual default. Some
                // devices apply a successful write after a short delay, so an
                // immediate read-back would report a false picker error.
                self.refresh.discardInFlight()
                self.refreshApps()
            }
        }
    }

    @discardableResult
    private func setDefaultOutputDeviceUID(_ uid: String) -> Bool {
        guard let sanitized = Defaults.sanitizedAppOutputDeviceUID(uid),
              let device = outputDevices.first(where: { $0.uid == sanitized && $0.canBeDefaultOutput }) else {
            outputSwitchError = L10n.shared.s.mixerOutputUnavailable
            refreshApps()
            return false
        }

        let status = Self.setDefaultDevice(device.audioObjectID,
                                           selector: kAudioHardwarePropertyDefaultOutputDevice)
        guard status == noErr else {
            outputSwitchError = "OSStatus \(status)"
            refreshApps()
            return false
        }

        outputSwitchError = nil
        // The default app output just changed by this app's own hand, so a refresh
        // still reading the previous devices is thrown away; the one at the end
        // of this method replaces it.
        refresh.discardInFlight()
        let savedOutputUIDs = savedOutputDeviceUIDs()
        let preferences = MixerRoutingSupport.preferencesAfterUniversalOutputSwitch(
            outputDeviceUIDs: savedOutputUIDs,
            volumes: savedVolumes(),
            switchSucceeded: true)
        persistOutputDeviceUIDs(preferences.outputDeviceUIDs)
        sessionRoutes.removeAll()
        // A second shortcut press can precede the HAL snapshot. Cycle from
        // the successful choice, while the per-app routes await that read.
        currentOutputDeviceUID = device.uid

        // Builds started for the previous device can no longer be installed;
        // the engines themselves stay live until reconciliation has their
        // replacement running on the new device.
        builds.invalidateAll()

        // Publish app routes and reconcile from the next HAL snapshot, which
        // knows which apps actually followed the change. Dropping their old taps
        // before that read can return a Wine game to the speakers at 100%.
        refreshApps()
        return true
    }

    @discardableResult
    package func setSystemSoundOutputDeviceUID(_ uid: String) -> Bool {
        guard let sanitized = Defaults.sanitizedAppOutputDeviceUID(uid),
              let device = outputDevices.first(where: {
                  $0.uid == sanitized && $0.canBeDefaultSystemOutput
              }) else {
            outputSwitchError = L10n.shared.s.mixerOutputUnavailable
            refreshApps()
            return false
        }

        let status = Self.setDefaultDevice(
            device.audioObjectID,
            selector: kAudioHardwarePropertyDefaultSystemOutputDevice)
        guard status == noErr else {
            outputSwitchError = "OSStatus \(status)"
            refreshApps()
            return false
        }

        outputSwitchError = nil
        refresh.discardInFlight()
        currentSystemSoundOutputDeviceUID = device.uid
        refreshApps()
        return true
    }

    @discardableResult
    package func switchToNextSoundOutput(in selectedUIDs: [String]) -> Bool {
        Self.switchToNextSoundOutput(in: selectedUIDs,
                                     outputs: outputDevices.map { ($0.uid, $0.canBeDefaultOutput) },
                                     currentUID: currentOutputDeviceUID,
                                     switchTo: { self.setUniversalOutputDeviceUID($0) })
    }

    /// The switch above for any outputs: `switchTo` makes the next selected
    /// output the system's. The mixer passes its devices; the tests pass
    /// plain ones (REFACTOR.md step 4b).
    package static func switchToNextSoundOutput(in selectedUIDs: [String],
                                                outputs: [(uid: String, canBeDefaultOutput: Bool)],
                                                currentUID: String?,
                                                switchTo: (String) -> Bool) -> Bool {
        let availableUIDs = Set(outputs.filter { $0.canBeDefaultOutput }.map { $0.uid })
        guard let nextUID = MixerRoutingSupport.nextSelectedOutputDeviceUID(
            currentUID: currentUID,
            selectedUIDs: selectedUIDs,
            availableUIDs: availableUIDs) else {
            // With an available selection, no next output means the only one is already playing.
            return selectedUIDs.contains { rawUID in
                MixerRoutingSupport.sanitizedDeviceUID(rawUID).map { availableUIDs.contains($0) } ?? false
            }
        }
        return switchTo(nextUID)
    }

    package func toggleMute(_ app: MixerApp) {
        if app.volume > 0.001 {
            lastAudibleVolume[app.id] = app.volume
            setVolume(0, for: app)
        } else {
            setVolume(lastAudibleVolume[app.id] ?? 1, for: app)
        }
    }

    /// Main-thread only. Engine creation happens off-main (CoreAudio object
    /// setup takes tens of milliseconds) and lands back here exactly once.
    ///
    /// A tap mutes the app on the real output and replays it through the
    /// aggregate, so an engine that goes away for even a moment hands the app
    /// straight back to the speakers at full volume. Replacements are built
    /// first and the old engine is stopped only once the new one is running.
    private func applyRouting(for app: MixerApp) {
        guard !stopped else { return }
        guard !app.isBypassed else {
            discardEngine(for: app.id)
            return
        }
        guard let targetOutputDeviceUID = app.effectiveOutputDeviceUID,
              appNeedsEngine(app) else {
            // No volume or routing adjustment remains.
            discardEngine(for: app.id)
            clearPermissionIfNoActiveAdjustments()
            return
        }
        if let engine = engines[app.id],
           engine.tappedObjects == app.audioObjects,
           engine.outputDeviceUID == targetOutputDeviceUID,
           !engine.requiresRebuild {
            engine.gain = MixerRoutingSupport.gain(forVolume: app.volume)
            return
        }
        if let delay = configurationRepairDelay(for: app.id) {
            scheduleEngineReconcile(after: delay)
            return
        }
        // A tap needs a volume, per-app output or universal output request.
        guard rowMayBeTapped(app) else {
            discardEngine(for: app.id)
            clearPermissionIfNoActiveAdjustments()
            return
        }
        let configuration = MixerEngineRecovery.Configuration(
            objects: app.audioObjects,
            outputDeviceUID: targetOutputDeviceUID)
        guard engineRecovery.allowsBuild(app.id, configuration: configuration) else { return }
        guard #available(macOS 14.4, *), let token = builds.begin(app.id) else { return }

        if MixerRoutingSupport.isAirPlaySentinel(targetOutputDeviceUID) {
            // Without a listed Mac output to clock it, the engine would count
            // as gone on every pass. A device list without one is a passing
            // state, and the next refresh builds again.
            guard let clockUID = clockDeviceUIDForAirPlayTap() else {
                builds.finish(app.id, token: token)
                return
            }
            let airPlay = AirPlayRouteManager.shared
            buildQueue.async { [weak self] in
                // No renderer, no stream: the app stays on its current path
                // instead of being tapped into silence, and this is not a
                // missing permission, so the permission hint stays hidden.
                guard airPlay.prepareToStream() else {
                    DispatchQueue.main.async {
                        self?.finishUnavailableAirPlayBuild(for: app.id, token: token)
                    }
                    return
                }
                let engine = AirPlayGainEngine(appID: app.id,
                                               objects: app.audioObjects,
                                               gain: MixerRoutingSupport.gain(forVolume: app.volume),
                                               clockDeviceUID: clockUID,
                                               routes: airPlay)
                if engine == nil {
                    airPlay.stopIfIdle()
                }
                DispatchQueue.main.async {
                    guard let self else {
                        engine?.stop()
                        return
                    }
                    self.install(engine, for: app.id, token: token)
                }
            }
            return
        }

        buildQueue.async { [weak self] in
            let engine = TapGainEngine(objects: app.audioObjects,
                                       gain: MixerRoutingSupport.gain(forVolume: app.volume),
                                       outputDeviceUID: targetOutputDeviceUID)
            DispatchQueue.main.async {
                guard let self else {
                    engine?.stop()
                    return
                }
                self.install(engine, for: app.id, token: token)
            }
        }
    }

    /// An AirPlay build that could not get a renderer ends here, not in
    /// `install`: whatever already plays the app keeps playing it, and the
    /// permission hint (which `install` shows for a failed tap) stays hidden.
    private func finishUnavailableAirPlayBuild(for id: String, token: Int) {
        builds.finish(id, token: token)
        // Shown as unavailable from now on, and not retried on every pass.
        AirPlayRouteManager.shared.reportStreamingFailure()
    }

    /// A listed Mac output, the current one when it is listed: an engine
    /// counts as gone once its clock is no longer listed.
    private func clockDeviceUIDForAirPlayTap() -> String? {
        let hardware = outputDevices.map(\.uid).filter { !MixerRoutingSupport.isAirPlaySentinel($0) }
        if let current = currentOutputDeviceUID, hardware.contains(current) { return current }
        return hardware.first
    }

    /// Lands one finished build on the main thread.
    private func install(_ engine: (any GainEngine)?, for id: String, token: Int) {
        let isCurrentBuild = builds.isCurrent(id, token: token)
        builds.finish(id, token: token)
        // A build that started before the mixer moved on (feature switched
        // off, output device changed, a newer build for the same row) would
        // add a second live tap to the app and render its sound twice.
        guard isCurrentBuild, !stopped else {
            engine?.stop()
            return
        }
        guard let engine else {
            if retryInvalidatedEngine(for: id) { return }
            // The tap could not be created: keeping the engine that is already
            // running beats leaving the app with none, unless it renders to a
            // device that is gone, in which case it can only mute the app.
            if let running = engines[id],
               !MixerRoutingSupport.engineOutputIsPresent(running.outputDeviceUID,
                                                          clockUID: running.clockDeviceUID,
                                                          listedUIDs: outputDevices.map(\.uid),
                                                          airPlayConnected: AirPlayRouteManager.isSpeakerConnected) {
                discardEngine(for: id)
            }
            // A row that still has a tap running is plainly not being refused
            // for lack of consent, so the permission hint stays out of it.
            if engines[id] == nil, !needsPermission {
                needsPermission = true
            }
            // The engine kept in its place skipped the read on the change
            // that called for this build, so its app's level is read now.
            engines[id]?.refreshLevelCompensation(immediately: true)
            return
        }
        if needsPermission {
            needsPermission = false
        }
        // The slider may have moved (or returned to 100%) while the engine was
        // being built, or the app's audio objects may have changed. Honor the
        // latest state, never an old tap target.
        guard let latestApp = apps.first(where: { $0.id == id }) else {
            engine.stop()
            return
        }
        guard latestApp.audioObjects == engine.tappedObjects,
              latestApp.effectiveOutputDeviceUID == engine.outputDeviceUID,
              appNeedsEngine(latestApp) else {
            engine.stop()
            applyRouting(for: latestApp)
            return
        }
        engine.gain = MixerRoutingSupport.gain(forVolume: latestApp.volume)
        configurationRepairs.removeValue(forKey: id)
        let previous = engines.updateValue(engine, forKey: id)
        engineChangeAt[id] = CFAbsoluteTimeGetCurrent()
        // The fresh engine starts its render count over.
        engineRenderProgress.removeValue(forKey: id)
        previous?.stop()
        // A tap mutes immediately. Arm the render check here instead of
        // waiting for another HAL event, or a dead first aggregate can leave
        // the app silent until the mixer quits (issue #601).
        reconcileEngines(with: apps)
    }

    /// Stops and forgets a row's engine when its adjustment no longer applies
    /// or the row went away, never for a rebuild.
    private func discardEngine(for id: String) {
        engines.removeValue(forKey: id)?.stop()
        configurationRepairs.removeValue(forKey: id)
        engineChangeAt.removeValue(forKey: id)
        objectsLostAt.removeValue(forKey: id)
        engineRenderProgress.removeValue(forKey: id)
        engineRecovery.clear(id)
    }

    /// A format change can briefly refuse a replacement while the device
    /// renegotiates. Unmute the original audio and retry once after it settles;
    /// a second failure stays untapped, without suggesting a permission issue.
    private func retryInvalidatedEngine(for id: String) -> Bool {
        guard configurationRepairs[id] != nil || engines[id]?.requiresRebuild == true else { return false }
        engines.removeValue(forKey: id)?.stop()
        engineRenderProgress.removeValue(forKey: id)
        guard let app = apps.first(where: { $0.id == id }), appNeedsEngine(app),
              let outputDeviceUID = app.effectiveOutputDeviceUID else {
            configurationRepairs.removeValue(forKey: id)
            return true
        }
        let configuration = MixerEngineRecovery.Configuration(objects: app.audioObjects,
                                                              outputDeviceUID: outputDeviceUID)
        if engineRecovery.recordFailure(id, configuration: configuration) {
            configurationRepairs[id] = CFAbsoluteTimeGetCurrent() + 0.5
            scheduleEngineReconcile(after: 0.5)
        } else {
            configurationRepairs.removeValue(forKey: id)
        }
        return true
    }

    /// An unrelated HAL event or an already queued reconcile must not spend
    /// the retry while the device is still inside its settling interval.
    private func configurationRepairDelay(for id: String, now: CFAbsoluteTime = CFAbsoluteTimeGetCurrent()) -> Double? {
        guard let deadline = configurationRepairs[id], deadline > now else { return nil }
        return deadline - now
    }

    private func rowMayBeTapped(_ app: MixerApp) -> Bool {
        guard !app.isBypassed else { return false }
        return MixerRoutingSupport.rowMayBeTapped(
            savedVolume: storedVolume(for: app.identity, saved: savedVolumes()),
            savedRouteUID: storedRoute(for: app.identity, saved: savedOutputDeviceUIDs()),
            defaultOutputDeviceUID: app.effectiveOutputDeviceUID,
            universalOutputRouteUID: app.universalOutputRouteUID)
    }

    private func appNeedsEngine(_ app: MixerApp) -> Bool {
        guard !app.isBypassed else { return false }
        // A universal route and its effective output come from one snapshot.
        // The picker may already show the next successful choice, but that
        // must not dismantle this route before its replacement is ready.
        return MixerRoutingSupport.requiresEngine(hasAudioObjects: !app.audioObjects.isEmpty,
                                           volume: app.volume,
                                           selectedOutputDeviceUID: app.selectedOutputDeviceUID,
                                           targetOutputDeviceUID: app.effectiveOutputDeviceUID,
                                           defaultOutputDeviceUID: app.effectiveOutputDeviceUID,
                                           universalOutputRouteUID: app.universalOutputRouteUID)
    }

    private func applyOutputRoute(to app: inout MixerApp,
                                  savedOutputs: [String: String],
                                  availableUIDs: Set<String>,
                                  defaultUID: String?) {
        let selectedUID = storedRoute(for: app.identity, saved: savedOutputs)
        app.selectedOutputDeviceUID = selectedUID
        app.effectiveOutputDeviceUID = MixerRoutingSupport.effectiveDeviceUID(
            selectedUID: selectedUID,
            availableUIDs: availableUIDs,
            defaultUID: defaultUID)
        app.outputDeviceUnavailable = MixerRoutingSupport.selectedDeviceUnavailable(
            selectedUID: selectedUID,
            availableUIDs: availableUIDs)
    }

    // MARK: - Process discovery

    /// The main-thread state one refresh pass needs, copied in so the HAL pass
    /// never reads a property that another thread can be writing.
    private struct RefreshRequest {
        let includeApps: Bool
        let previousDefaultUID: String?
        let previousOutputDevices: [MixerOutputDevice]
        let lowered: LoweredOutputState
        let lowerOnHeadphonesDisconnect: Bool
        let lowerToPercent: Int
        let savedVolumes: [String: Double]
        let savedOutputs: [String: String]
        let callAppVolumeEnabled: Set<String>
        let sessionVolumes: [String: Double]
        let sessionRoutes: [String: String]
        let universalOutputDeviceUID: String?
        let previouslyRoutedObjects: [String: [AudioObjectID]]
        let showFinder: Bool
        /// Persistence ids the list must leave out: the apps the user hid,
        /// plus the Finder while its toggle is off (issue #300).
        let hiddenRowIDs: Set<String>
        let ownPid: pid_t
    }

    /// Everything one refresh read from the HAL, handed back for the main
    /// thread to turn into published state.
    private struct RefreshSnapshot {
        let defaultUID: String?
        let systemSoundUID: String?
        let outputDevices: [MixerOutputDevice]
        let defaultDeviceID: AudioObjectID?
        let systemOutputVolume: Double?
        let systemOutputMuted: Bool?
        let volumeStepsNeedNativeKeys: Bool
        /// Nil where process taps do not exist (before macOS 14.4): the app
        /// list stays empty and no process object is looked at.
        let apps: [MixerApp]?
        let processObjects: [AudioObjectID]
        let lowered: LoweredOutputState
    }

    /// Kicks off one refresh. Reading the audio HAL happens on `halQueue`;
    /// everything published, every engine and every listener record is touched
    /// back on the main thread, where it lives.
    package func refreshApps() {
        // A throttled refresh can land after stop(); watching is over.
        guard listenerInstalled else { return }
        // A pass already reading the HAL holds the slot: running a second one
        // now would read against state the first has not published yet. The
        // request is remembered and runs as soon as that one lands.
        guard let generation = refresh.begin() else { return }
        let universalUID = universalOutputDeviceUID
        let request = RefreshRequest(
            includeApps: processMonitoringEnabled,
            previousDefaultUID: currentOutputDeviceUID,
            previousOutputDevices: outputDevices,
            lowered: LoweredOutputState(lastAutomaticLoweredOutputUID: lastAutomaticLoweredOutputUID,
                                        loweredOutput: loweredOutput),
            lowerOnHeadphonesDisconnect: AppFeature.mixer.isAvailable
                && UserDefaults.standard[Preferences.mixerLowerVolumeOnHeadphonesDisconnect],
            lowerToPercent: Defaults.sanitizedMixerHeadphonesDisconnectVolumePercent(
                UserDefaults.standard[Preferences.mixerHeadphonesDisconnectVolumePercent]),
            savedVolumes: savedVolumes(),
            savedOutputs: savedOutputDeviceUIDs(),
            callAppVolumeEnabled: savedCallAppVolumeEnabled(),
            sessionVolumes: sessionVolumes,
            sessionRoutes: sessionRoutes,
            universalOutputDeviceUID: universalUID,
            previouslyRoutedObjects: Dictionary(uniqueKeysWithValues: apps.compactMap { app in
                // A volume tap can already be muting the original output
                // when "all apps" is chosen. An empty device read must not
                // discard that established path as the gain returns to unity.
                guard universalUID != nil,
                      app.universalOutputRouteUID == universalUID
                        || engines[app.id]?.tappedObjects == app.audioObjects else { return nil }
                return (app.id, app.audioObjects)
            }),
            showFinder: UserDefaults.standard[Preferences.mixerShowFinder],
            hiddenRowIDs: MixerRoutingSupport.hiddenRowIDs(
                hiddenApps: savedHiddenApps(),
                showFinder: UserDefaults.standard[Preferences.mixerShowFinder]),
            ownPid: ProcessInfo.processInfo.processIdentifier)

        halQueue.async { [weak self] in
            let snapshot = Self.readSnapshot(request)
            DispatchQueue.main.async {
                self?.apply(snapshot, generation: generation)
            }
        }
    }

    /// Main thread. Turns one HAL snapshot into published state, engines and
    /// listener records, in the same order the synchronous version used.
    private func apply(_ snapshot: RefreshSnapshot, generation: Int) {
        // The mixer no longer wants this pass (it stopped, or changed the
        // output itself, while the pass was reading). The one thing still
        // worth keeping is a volume the pass lowered on the HAL, so the
        // speakers can be handed back later.
        guard refresh.finish(generation) else {
            if snapshot.lowered.loweredOutput != nil {
                lastAutomaticLoweredOutputUID = snapshot.lowered.lastAutomaticLoweredOutputUID
                loweredOutput = snapshot.lowered.loweredOutput
            }
            return
        }
        let refreshAgain = refresh.takeRepeatRequest()
        guard listenerInstalled else { return }
        defer { if refreshAgain { refreshApps() } }

        lastAutomaticLoweredOutputUID = snapshot.lowered.lastAutomaticLoweredOutputUID
        loweredOutput = snapshot.lowered.loweredOutput

        if (snapshot.defaultUID != currentOutputDeviceUID
            || snapshot.systemSoundUID != currentSystemSoundOutputDeviceUID),
           outputSwitchError != nil {
            outputSwitchError = nil
        }
        let audioEnvironmentChanged = currentOutputDeviceUID != nil
            && (snapshot.defaultUID != currentOutputDeviceUID || snapshot.outputDevices != outputDevices)
        if audioEnvironmentChanged {
            // Builds aimed at the previous audio environment can no longer be
            // installed; reconciliation below replaces the live engines one by
            // one, each new tap running before its predecessor stops.
            builds.invalidateAll()
            // A silent app can resume on the new default, so its correction
            // is read again now rather than whenever the pass next allows.
            var targets: [String: String] = [:]
            for app in snapshot.apps ?? [] {
                if let target = app.effectiveOutputDeviceUID { targets[app.id] = target }
            }
            for id in MixerRoutingSupport.enginesKeepingTheirOutput(
                engineOutputs: engines.mapValues(\.outputDeviceUID), targets: targets) {
                engines[id]?.refreshLevelCompensation(immediately: true)
            }
        }
        // Assigning a @Published property signals SwiftUI even when the value is
        // identical, and refreshes run on every CoreAudio notification — publish
        // only real changes or a chatty HAL re-renders the panel continuously.
        if currentOutputDeviceUID != snapshot.defaultUID {
            currentOutputDeviceUID = snapshot.defaultUID
        }
        if currentSystemSoundOutputDeviceUID != snapshot.systemSoundUID {
            currentSystemSoundOutputDeviceUID = snapshot.systemSoundUID
        }
        if snapshot.outputDevices != outputDevices {
            outputDevices = snapshot.outputDevices
        }
        applyOutputControlSnapshot(device: snapshot.defaultDeviceID, nativeVolumeSteps: snapshot.volumeStepsNeedNativeKeys,
                                   volume: snapshot.systemOutputVolume, muted: snapshot.systemOutputMuted)

        guard let readApps = snapshot.apps else {
            if !apps.isEmpty {
                apps = []
            }
            return
        }

        pruneRunningListeners(keeping: Set(snapshot.processObjects))
        for object in snapshot.processObjects {
            // Audio starting/stopping can leave the process object list
            // unchanged — subscribe to its running-state properties.
            subscribeToRunningChanges(of: object)
        }

        // The pass resolved volumes from a copy captured when it was requested,
        // and a write made while it read the HAL is newer than that copy.
        let next = applyingCurrentVolumes(to: readApps)
        guard audioEnvironmentChanged || next != apps else { return }
        if apps != next {
            apps = next
        }
        reconcileEngines(with: next)
        clearPermissionIfNoActiveAdjustments()
    }

    /// The default output in a snapshot is followed even when its listeners
    /// could not be registered, so its level and keys still have an owner.
    private func applyOutputControlSnapshot(device: AudioObjectID?, nativeVolumeSteps: Bool,
                                            volume: Double?, muted: Bool?) {
        if outputControl.volume != volume || outputControl.muted != muted {
            outputControl.cancelUnobservedKeyRead()
        }
        if outputControl.device != device {
            removeOutputControlListeners()
            if let device { outputControl.follow(device) }
        }
        subscribeToOutputControls(of: device)
        outputControl.volumeStepsNeedNativeKeys = nativeVolumeSteps
        outputControl.apply(volume: volume, muted: muted)
    }

    /// Runs on `halQueue`. Every CoreAudio read of a refresh happens here and
    /// nothing outside the returned snapshot is touched.
    nonisolated private static func readSnapshot(_ request: RefreshRequest) -> RefreshSnapshot {
        let defaultUID = defaultOutputDeviceUID(selector: kAudioHardwarePropertyDefaultOutputDevice)
        let systemSoundUID = defaultOutputDeviceUID(
            selector: kAudioHardwarePropertyDefaultSystemOutputDevice)
        let nextOutputDevices = outputDevices(defaultUID: defaultUID)
        let defaultDevice = nextOutputDevices.first { $0.uid == defaultUID }
        let availableUIDs = MixerRoutingSupport.routableOutputUIDs(
            nextOutputDevices.map(\.uid),
            airPlayConnected: AirPlayRouteManager.isSpeakerConnected)
        let lowered = loweringOutputVolumeIfHeadphonesDisconnected(
            state: request.lowered,
            previousDefaultUID: request.previousDefaultUID,
            previousOutputDevices: request.previousOutputDevices,
            nextDefaultUID: defaultUID,
            nextOutputDevices: nextOutputDevices,
            lowerOnDisconnect: request.lowerOnHeadphonesDisconnect,
            lowerToPercent: request.lowerToPercent)
        let systemOutputVolume = defaultDevice.flatMap { device in
            hasSettableOutputVolume(for: device.audioObjectID)
                ? outputVolume(for: device.audioObjectID).map(Double.init)
                : nil
        }
        let systemOutputMuted = defaultDevice.flatMap { outputMuted(for: $0.audioObjectID) }
        let nativeVolumeSteps = request.includeApps && volumeStepsNeedNativeKeys(for: defaultDevice?.audioObjectID)

        guard request.includeApps, isSupported else {
            return RefreshSnapshot(defaultUID: defaultUID,
                                   systemSoundUID: systemSoundUID,
                                   outputDevices: nextOutputDevices,
                                   defaultDeviceID: defaultDevice?.audioObjectID,
                                   systemOutputVolume: systemOutputVolume,
                                   systemOutputMuted: systemOutputMuted,
                                   volumeStepsNeedNativeKeys: nativeVolumeSteps,
                                   apps: nil,
                                   processObjects: [],
                                   lowered: lowered)
        }

        let saved = request.savedVolumes
        let savedOutputs = request.savedOutputs
        let showFinder = request.showFinder
        let followsUniversalOutput = request.universalOutputDeviceUID != nil
            && request.universalOutputDeviceUID == defaultUID
        let defaultDevices = followsUniversalOutput ? defaultDevice.map {
            MixerRoutingSupport.outputDevices(of: $0.audioObjectID,
                                               subDeviceUIDs: subDeviceUIDs(of:),
                                               deviceForUID: deviceID(forUID:))
        } ?? [] : Set<AudioObjectID>()
        let processObjects = audioProcessObjects()
        var next = processRows(for: processObjects, request: request,
                               availableUIDs: availableUIDs, defaultUID: defaultUID)
        if MixerRoutingSupport.needsPersistentFinderRow(
            showFinder: showFinder,
            hasFinderRow: next.contains { $0.id == MixerRoutingSupport.finderBundleIdentifier }
        ), let finder = NSRunningApplication.runningApplications(
            withBundleIdentifier: MixerRoutingSupport.finderBundleIdentifier
        ).first {
            let id = MixerRoutingSupport.finderBundleIdentifier
            next.append(MixerApp(id: id,
                                 persistenceID: id,
                                 ownerPid: finder.processIdentifier,
                                 name: finder.localizedName ?? "Finder",
                                 audioObjects: [],
                                 isPlaying: false,
                                 selectedOutputDeviceUID: savedOutputs[id],
                                 effectiveOutputDeviceUID: MixerRoutingSupport.effectiveDeviceUID(
                                    selectedUID: savedOutputs[id],
                                    availableUIDs: availableUIDs,
                                    defaultUID: defaultUID),
                                 outputDeviceUnavailable: MixerRoutingSupport.selectedDeviceUnavailable(
                                    selectedUID: savedOutputs[id],
                                    availableUIDs: availableUIDs),
                                 volume: saved[id] ?? 1))
        }
        next.sort {
            MixerRoutingSupport.displayOrderedBefore(name: $0.name, id: $0.id,
                                                     otherName: $1.name, otherID: $1.id)
        }
        next = coalescingAppsWithDuplicateIDs(next)
        next = applyingUniversalOutputRoute(to: next,
                                            requestedUID: request.universalOutputDeviceUID,
                                            defaultUID: defaultUID,
                                            defaultDevices: defaultDevices,
                                            previouslyRoutedObjects: request.previouslyRoutedObjects)

        return RefreshSnapshot(defaultUID: defaultUID,
                               systemSoundUID: systemSoundUID,
                               outputDevices: nextOutputDevices,
                               defaultDeviceID: defaultDevice?.audioObjectID,
                               systemOutputVolume: systemOutputVolume,
                               systemOutputMuted: systemOutputMuted,
                                   volumeStepsNeedNativeKeys: nativeVolumeSteps,
                               apps: next,
                               processObjects: processObjects,
                               lowered: lowered)
    }

    nonisolated private static func processRows(for processObjects: [AudioObjectID], request: RefreshRequest,
                                    availableUIDs: Set<String>, defaultUID: String?) -> [MixerApp] {
        var groups: [pid_t: [AudioObjectID]] = [:]
        var playing: Set<pid_t> = []
        var bypassed: Set<pid_t> = []
        var bundleHints: [pid_t: String] = [:]
        for object in processObjects {
            var pid: pid_t = -1
            guard Self.read(object, kAudioProcessPropertyPID, &pid), pid > 0, pid != request.ownPid else { continue }

            // Show every regular app that holds an audio connection, not only
            // the ones making sound this instant, so apps are adjustable before
            // they play and stay put between sounds.
            // Keyed by the owner's real pid: the app's own processIdentifier
            // is -1 for some apps and would merge them (issue #3929).
            guard let owner = ResponsibleProcess.regularAppOwnerPid(of: pid),
                  let app = NSRunningApplication(processIdentifier: owner) else { continue }
            let name = ResponsibleProcess.displayName(pid: owner, fallback: app.localizedName ?? "pid \(owner)")
            // Bypassed apps still get a row — hiding them read
            // as a bug (issue #177) — but they are never tapped: volume
            // pinned at unity, no saved routing, so appNeedsEngine is always
            // false for them.
            if MixerRoutingSupport.bypassesProcessTap(bundleIdentifier: app.bundleIdentifier,
                                                      name: name,
                                                      allowCallAppVolume: request.callAppVolumeEnabled.contains(
                                                        app.bundleIdentifier?.lowercased() ?? "")) {
                bypassed.insert(owner)
            }

            var running: UInt32 = 0
            _ = Self.read(object, kAudioProcessPropertyIsRunningOutput, &running)
            if running != 0 { playing.insert(owner) }

            groups[owner, default: []].append(object)
            if bundleHints[owner] == nil {
                // The audio object knows the bundle id of its own process,
                // which is the app itself whenever it plays its own sound.
                // For a helper that plays on an app's behalf the owner found
                // above is the app, and its bundle id is the one that counts.
                bundleHints[owner] = app.bundleIdentifier
                    ?? (pid == owner ? Self.processBundleIdentifier(of: object) : nil)
            }
        }

        var next: [MixerApp] = []
        for (owner, objects) in groups {
            let fallbackName = "pid \(owner)"
            let name = ResponsibleProcess.displayName(pid: owner, fallback: fallbackName)
            // The pid fallback is not a name to save under: pids recycle.
            let identity = MixerRoutingSupport.rowIdentity(bundleIdentifier: bundleHints[owner],
                                                           ownerPid: owner,
                                                           displayName: name == fallbackName ? nil : name)
            // Hidden means no row, and with no row the engine reconciliation
            // below tears its tap down too: an app taken off the list always
            // plays untouched, never silently attenuated (issue #300).
            if MixerRoutingSupport.isHiddenFromMixer(persistenceID: identity.persistenceID,
                                                     hiddenIDs: request.hiddenRowIDs) { continue }
            let isBypassed = bypassed.contains(owner)
            let route = isBypassed ? nil : storedRoute(for: identity,
                                                       saved: request.savedOutputs,
                                                       session: request.sessionRoutes)
            next.append(MixerApp(id: identity.rowID,
                                 persistenceID: identity.persistenceID,
                                 ownerPid: owner,
                                 name: name,
                                 audioObjects: objects.sorted(),
                                 isPlaying: playing.contains(owner),
                                 isBypassed: isBypassed,
                                 supportsVolumeOverride: MixerRoutingSupport.needsScreenSharingProtection(
                                    bundleIdentifier: bundleHints[owner]),
                                 selectedOutputDeviceUID: route,
                                 effectiveOutputDeviceUID: isBypassed ? nil : MixerRoutingSupport.effectiveDeviceUID(
                                    selectedUID: route,
                                    availableUIDs: availableUIDs,
                                    defaultUID: defaultUID),
                                 outputDeviceUnavailable: isBypassed ? false : MixerRoutingSupport.selectedDeviceUnavailable(
                                    selectedUID: route,
                                    availableUIDs: availableUIDs),
                                 volume: isBypassed ? 1 : (storedVolume(for: identity,
                                                                       saved: request.savedVolumes,
                                                                       session: request.sessionVolumes) ?? 1)))
        }
        return next
    }

    /// Runs in the HAL snapshot after rows with the same identity have been
    /// combined, so all of an app's audio objects share one routing decision.
    nonisolated private static func applyingUniversalOutputRoute(to apps: [MixerApp],
                                                      requestedUID: String?,
                                                      defaultUID: String?,
                                                      defaultDevices: Set<AudioObjectID>,
                                                      previouslyRoutedObjects: [String: [AudioObjectID]]) -> [MixerApp] {
        apps.map { current in
            var app = current
            app.universalOutputRouteUID = nil
            guard let requestedUID, requestedUID == defaultUID,
                  !app.isBypassed, app.selectedOutputDeviceUID == nil else { return app }
            let devices = app.audioObjects.reduce(into: Set<AudioObjectID>()) { devices, object in
                devices.formUnion(objectList(object, kAudioProcessPropertyDevices,
                                             scope: kAudioObjectPropertyScopeOutput))
            }
            if MixerRoutingSupport.requiresUniversalOutputRouting(
                requestedUID: requestedUID,
                defaultUID: defaultUID,
                selectedUID: app.selectedOutputDeviceUID,
                audioObjects: app.audioObjects,
                previouslyRoutedObjects: previouslyRoutedObjects[app.id],
                processDevices: devices,
                defaultDevices: defaultDevices) {
                app.universalOutputRouteUID = defaultUID
            }
            return app
        }
    }

    nonisolated private static func coalescingAppsWithDuplicateIDs(_ apps: [MixerApp]) -> [MixerApp] {
        var merged: [MixerApp] = []
        var indexesByID: [String: Int] = [:]

        for app in apps {
            guard let index = indexesByID[app.id] else {
                indexesByID[app.id] = merged.count
                merged.append(app)
                continue
            }

            let existing = merged[index]
            let audioObjects = Array(Set(existing.audioObjects).union(app.audioObjects)).sorted()
            merged[index] = MixerApp(id: existing.id,
                                     persistenceID: existing.persistenceID,
                                     ownerPid: existing.ownerPid,
                                     name: existing.name,
                                     audioObjects: audioObjects,
                                     isPlaying: existing.isPlaying || app.isPlaying,
                                     isBypassed: existing.isBypassed || app.isBypassed,
                                     supportsVolumeOverride: existing.supportsVolumeOverride || app.supportsVolumeOverride,
                                     universalOutputRouteUID: existing.universalOutputRouteUID ?? app.universalOutputRouteUID,
                                     selectedOutputDeviceUID: existing.selectedOutputDeviceUID,
                                     effectiveOutputDeviceUID: existing.effectiveOutputDeviceUID,
                                     outputDeviceUnavailable: existing.outputDeviceUnavailable,
                                     volume: existing.volume)
        }

        return merged
    }

    /// What the headphone disconnect protection has done to the system volume,
    /// so it can be undone. Main-thread state; a refresh pass gets a copy and
    /// hands the new value back.
    package struct LoweredOutput: Sendable {
        package let uid: String
        package let previousVolume: Float32
        package let appliedVolume: Float32
        /// The lowering also turned the output's mute on (silence was chosen),
        /// so handing the speakers back turns it off again.
        package var mutedByLowering = false

        package init(uid: String, previousVolume: Float32, appliedVolume: Float32, mutedByLowering: Bool = false) {
            self.uid = uid
            self.previousVolume = previousVolume
            self.appliedVolume = appliedVolume
            self.mutedByLowering = mutedByLowering
        }
    }

    package struct LoweredOutputState: Sendable {
        package var lastAutomaticLoweredOutputUID: String?
        package var loweredOutput: LoweredOutput?

        package init(lastAutomaticLoweredOutputUID: String? = nil, loweredOutput: LoweredOutput? = nil) {
            self.lastAutomaticLoweredOutputUID = lastAutomaticLoweredOutputUID
            self.loweredOutput = loweredOutput
        }
    }

    /// An output device's volume and mute switch as the headphone disconnect
    /// lowering reads and writes them. `live` is the HAL; tests pass their own.
    package struct OutputSwitches: Sendable {
        package var volume: @Sendable (AudioObjectID) -> Float32?
        package var setVolume: @Sendable (Float32, AudioObjectID) -> Bool
        package var muted: @Sendable (AudioObjectID) -> Bool?
        package var setMuted: @Sendable (Bool, AudioObjectID) -> Bool

        package init(volume: @escaping @Sendable (AudioObjectID) -> Float32?,
                     setVolume: @escaping @Sendable (Float32, AudioObjectID) -> Bool,
                     muted: @escaping @Sendable (AudioObjectID) -> Bool?,
                     setMuted: @escaping @Sendable (Bool, AudioObjectID) -> Bool) {
            self.volume = volume
            self.setVolume = setVolume
            self.muted = muted
            self.setMuted = setMuted
        }

        package static var live: OutputSwitches {
            OutputSwitches(volume: { AppVolumeMixer.outputVolume(for: $0) },
                           setVolume: { AppVolumeMixer.setOutputVolume($0, for: $1) },
                           muted: { AppVolumeMixer.outputMuted(for: $0) },
                           setMuted: { AppVolumeMixer.setOutputMuted($0, for: $1) })
        }
    }

    /// Runs on `halQueue` as part of a refresh: reading and writing an output
    /// device's volume are HAL calls, and this fires exactly when the audio
    /// daemon is busiest (a device just went away).
    nonisolated package static func loweringOutputVolumeIfHeadphonesDisconnected(
        state: LoweredOutputState,
        previousDefaultUID: String?,
        previousOutputDevices: [MixerOutputDevice],
        nextDefaultUID: String?,
        nextOutputDevices: [MixerOutputDevice],
        lowerOnDisconnect: Bool,
        lowerToPercent: Int,
        switches: OutputSwitches = .live) -> LoweredOutputState {
        var state = state
        if let nextDefaultUID,
           nextOutputDevices.first(where: { $0.uid == nextDefaultUID })?.isHeadphones == true {
            state.lastAutomaticLoweredOutputUID = nil
            // Headphones are back: the speakers get the volume they had before
            // the disconnect lowered them.
            state.loweredOutput = restoringLoweredOutputVolume(state.loweredOutput,
                                                               in: nextOutputDevices, switches: switches)
            return state
        }

        guard lowerOnDisconnect,
              let previousDefaultUID,
              let previousDefault = previousOutputDevices.first(where: { $0.uid == previousDefaultUID }),
              previousDefault.isHeadphones,
              !nextOutputDevices.contains(where: { $0.uid == previousDefaultUID && $0.isHeadphones }),
              let nextDefaultUID,
              let nextDefault = nextOutputDevices.first(where: { $0.uid == nextDefaultUID }),
              !nextDefault.isHeadphones,
              state.lastAutomaticLoweredOutputUID != nextDefaultUID else {
            return state
        }

        let volume = Float32(Double(lowerToPercent) / 100)
        let previousVolume = switches.volume(nextDefault.audioObjectID)
        if switches.setVolume(volume, nextDefault.audioObjectID) {
            state.lastAutomaticLoweredOutputUID = nextDefaultUID
            let muted = MixerRoutingSupport.shouldMuteOutputLoweredForDisconnect(
                lowerToPercent: lowerToPercent,
                currentlyMuted: switches.muted(nextDefault.audioObjectID))
                && switches.setMuted(true, nextDefault.audioObjectID)
            if let previousVolume, previousVolume > volume || muted {
                state.loweredOutput = LoweredOutput(uid: nextDefaultUID,
                                                    previousVolume: previousVolume,
                                                    appliedVolume: volume,
                                                    mutedByLowering: muted)
            }
        }
        return state
    }

    /// Puts back the volume this feature lowered, and the mute it set at zero,
    /// as long as the volume is still the value the app set: anything else
    /// means it was changed since, and that choice wins. Returns what is left
    /// to restore later.
    nonisolated package static func restoringLoweredOutputVolume(_ lowered: LoweredOutput?,
                                                                 in devices: [MixerOutputDevice],
                                                                 switches: OutputSwitches = .live) -> LoweredOutput? {
        guard let lowered else { return nil }
        guard let device = devices.first(where: { $0.uid == lowered.uid }) else {
            // The device is not around to restore right now; it may come back.
            return lowered
        }
        guard MixerRoutingSupport.shouldRestoreOutputVolume(
            appliedVolume: Double(lowered.appliedVolume),
            currentVolume: switches.volume(device.audioObjectID).map(Double.init)) else { return nil }
        _ = switches.setVolume(lowered.previousVolume, device.audioObjectID)
        // A mute switched off since then was someone's choice, and one this
        // feature did not set was never its to undo.
        if lowered.mutedByLowering, switches.muted(device.audioObjectID) == true {
            _ = switches.setMuted(false, device.audioObjectID)
        }
        return nil
    }

    /// Teardown path only, and deliberately synchronous: `stopAll()` runs while
    /// the app is quitting, so anything the mixer still owes the system has to
    /// be handed back before the process goes away.
    private func restoreLoweredOutputVolume() {
        loweredOutput = Self.restoringLoweredOutputVolume(loweredOutput, in: outputDevices)
    }

    /// Brings the running engines in line with the current app list: drops
    /// taps for apps that stopped playing, retargets taps whose process set
    /// changed (new helper spawned), and applies saved volumes to newcomers.
    ///
    /// A tap is never torn down to be rebuilt right after: the replacement is
    /// built first (applyRouting) and the old one stops once it is running.
    /// Rows that keep changing fold into a single trailing rebuild instead of
    /// one per notification.
    private func reconcileEngines(with apps: [MixerApp]) {
        let apps = Self.coalescingAppsWithDuplicateIDs(apps)
        // Only while AirPlay is offered, so this never creates the manager.
        if AirPlayRouteManager.isListed {
            AirPlayRouteManager.shared.routedAudioChanged(active: apps.contains { app in
                MixerRoutingSupport.playsOnAirPlay(isPlaying: app.isPlaying,
                                                   effectiveOutputDeviceUID: app.effectiveOutputDeviceUID)
            })
        }
        var byId: [String: MixerApp] = [:]
        for app in apps {
            byId[app.id] = app
        }

        let now = CFAbsoluteTimeGetCurrent()
        var nextPassDelay: Double?

        for (id, engine) in Array(engines) {
            let app = byId[id]
            let hasAudioObjects = !(app?.audioObjects.isEmpty ?? true)

            // The row is gone or momentarily has no audio object: an app that
            // recreates its audio unit between clips does exactly this and is
            // back a few milliseconds later. Nothing is audible in between, so
            // the tap is kept for a short window instead of being destroyed
            // and rebuilt once per notification.
            guard hasAudioObjects, let app else {
                let lostAt = objectsLostAt[id]
                if let delay = MixerRoutingSupport.engineTeardownDelay(
                    hasAudioObjects: false,
                    lastChangeAt: lostAt,
                    now: now) {
                    if lostAt == nil { objectsLostAt[id] = now }
                    nextPassDelay = min(nextPassDelay ?? delay, delay)
                } else {
                    discardEngine(for: id)
                }
                continue
            }
            // The audio came back inside the window, so the next disappearance
            // starts its own wait rather than inheriting this one.
            objectsLostAt.removeValue(forKey: id)

            // A deliberately suspended callback is not a wedged engine.
            // Rebuild even when the process and output snapshots did not
            // change: sample rate and sample representation are not in them.
            if engine.requiresRebuild {
                engineRenderProgress.removeValue(forKey: id)
                engineChangeAt[id] = now
                applyRouting(for: app)
                continue
            }

            // Waking from sleep, or a device renegotiating right after, can
            // leave the aggregate wedged: its IO proc never runs again while
            // the tap keeps muting the app, and nothing else about the engine
            // looks wrong, so it used to be kept forever and the app stayed
            // silent until quit (issue #341). A render count that stops
            // moving while the app is playing is conclusive: the engine goes
            // away at once, which unmutes the app even if the rebuild below
            // cannot land yet, and a fresh tap takes its place.
            switch MixerRoutingSupport.engineRenderVerdict(previous: engineRenderProgress[id],
                                                           cycles: engine.renderCycles,
                                                           isPlaying: app.isPlaying,
                                                           now: now) {
            case .note(let observation, let recheckAfter):
                if let previous = engineRenderProgress[id],
                   observation.cycles != previous.cycles {
                    engineRecovery.clear(id)
                }
                engineRenderProgress[id] = observation
                nextPassDelay = min(nextPassDelay ?? recheckAfter, recheckAfter)
            case .stalled(let recheckAfter):
                nextPassDelay = min(nextPassDelay ?? recheckAfter, recheckAfter)
            case .wedged:
                engines.removeValue(forKey: id)?.stop()
                engineRenderProgress.removeValue(forKey: id)
                engineChangeAt[id] = now
                let configuration = MixerEngineRecovery.Configuration(
                    objects: engine.tappedObjects,
                    outputDeviceUID: engine.outputDeviceUID)
                let shouldRetry = engineRecovery.recordFailure(id, configuration: configuration)
                if shouldRetry {
                    applyRouting(for: app)
                }
                continue
            case nil:
                engineRenderProgress.removeValue(forKey: id)
            }

            // Each move to another output is announced to the engine, and
            // this pass, which repeats while the app plays, catches one that
            // was not.
            engine.refreshLevelCompensation(immediately: false)

            let listedUIDs = outputDevices.map(\.uid)
            // An AirPlay engine whose clock output went away keeps its route
            // and objects, so that clock is checked on its own. Only that:
            // an engine on a default the list hides is otherwise left alone.
            let clockIsGone = engine.clockDeviceUID.map { !listedUIDs.contains($0) } == true
            guard engine.tappedObjects != app.audioObjects
                || engine.outputDeviceUID != app.effectiveOutputDeviceUID
                || !appNeedsEngine(app)
                || clockIsGone else { continue }

            engineChangeAt[id] = now
            guard appNeedsEngine(app) else {
                // No remaining volume or output adjustment needs a tap.
                discardEngine(for: id)
                continue
            }
            // An engine rendering to a device that is gone (headphones just
            // unplugged) can only mute the app, so it goes right away; every
            // other rebuild keeps its tap until the replacement is running.
            if !MixerRoutingSupport.engineOutputIsPresent(engine.outputDeviceUID,
                                                          clockUID: engine.clockDeviceUID,
                                                          listedUIDs: listedUIDs,
                                                          airPlayConnected: AirPlayRouteManager.isSpeakerConnected) {
                engines.removeValue(forKey: id)?.stop()
                engineRenderProgress.removeValue(forKey: id)
            }
            applyRouting(for: app)
        }

        for app in apps where appNeedsEngine(app) && engines[app.id] == nil {
            applyRouting(for: app)
        }
        forgetEngineStateOfMissingRows(byId)
        if let nextPassDelay {
            scheduleEngineReconcile(after: nextPassDelay)
        }
    }

    fileprivate func reconcileAudioConfigurationChanges() {
        guard listenerInstalled, !stopped else { return }
        reconcileEngines(with: apps)
    }

    /// One shared trailing pass for pending rebuilds and render checks.
    /// Playing engines keep checking their atomic counters; once all apps
    /// are idle and no rebuild is pending, no further pass is scheduled.
    private func scheduleEngineReconcile(after delay: Double) {
        guard !engineReconcilePending else { return }
        engineReconcilePending = true
        DispatchQueue.main.asyncAfter(deadline: .now() + max(delay, 0.01)) { [weak self] in
            guard let self else { return }
            self.engineReconcilePending = false
            guard !self.stopped, self.listenerInstalled else { return }
            self.reconcileEngines(with: self.apps)
        }
    }

    /// Session state of rows that are gone. Volumes chosen for rows without a
    /// bundle id are deliberately kept: an app that recreates its audio unit
    /// drops off the list for a moment, and its slider must survive that.
    private func forgetEngineStateOfMissingRows(_ byId: [String: MixerApp]) {
        for id in engineChangeAt.keys where byId[id] == nil && engines[id] == nil {
            engineChangeAt.removeValue(forKey: id)
            configurationRepairs.removeValue(forKey: id)
            objectsLostAt.removeValue(forKey: id)
            engineRecovery.clear(id)
        }
    }

    // MARK: - Persistence

    private func savedVolumes() -> [String: Double] {
        let raw = UserDefaults.standard.dictionary(forKey: DefaultsKey.appVolumes) ?? [:]
        var sanitized: [String: Double] = [:]
        for (id, value) in raw {
            let number: Double?
            if let value = value as? Double {
                number = value
            } else if let value = value as? NSNumber {
                number = value.doubleValue
            } else {
                number = nil
            }
            guard let number, number.isFinite else { continue }
            sanitized[id] = Defaults.sanitizedAppVolume(number)
        }
        return sanitized
    }

    private func savedOutputDeviceUIDs() -> [String: String] {
        let raw = UserDefaults.standard.dictionary(forKey: DefaultsKey.appOutputDevices) ?? [:]
        return Defaults.sanitizedAppOutputDevices(raw)
    }

    // MARK: - Call audio compatibility

    private func savedCallAppVolumeEnabled() -> Set<String> {
        MixerRoutingSupport.sanitizedCallAppVolumeIDs(
            UserDefaults.standard.stringArray(forKey: DefaultsKey.mixerCallAppVolumeEnabled) ?? [])
    }

    /// Keep the user's volume and output choice for when control is re-enabled.
    /// Invalidate both pending discovery and builds before releasing the live
    /// tap, so an older result cannot put the call back through the mixer.
    package func setCallAppVolumeControl(_ enabled: Bool, for app: MixerApp) {
        guard let index = apps.firstIndex(where: { $0.id == app.id }),
              apps[index].supportsVolumeOverride,
              let id = apps[index].persistenceID else { return }
        var allowed = savedCallAppVolumeEnabled()
        if enabled { allowed.insert(id.lowercased()) }
        else { allowed.remove(id.lowercased()) }
        UserDefaults.standard.set(allowed.sorted(), forKey: DefaultsKey.mixerCallAppVolumeEnabled)

        refresh.discardInFlight()
        builds.invalidate(app.id)
        apps[index].isBypassed = !enabled
        apps[index].universalOutputRouteUID = nil
        if enabled {
            apps[index].volume = storedVolume(for: apps[index].identity, saved: savedVolumes()) ?? 1
            applyOutputRoute(to: &apps[index], savedOutputs: savedOutputDeviceUIDs(),
                             availableUIDs: MixerRoutingSupport.routableOutputUIDs(
                                outputDevices.map(\.uid), airPlayConnected: AirPlayRouteManager.isSpeakerConnected),
                             defaultUID: currentOutputDeviceUID)
        } else {
            apps[index].volume = 1
            apps[index].selectedOutputDeviceUID = nil
            apps[index].effectiveOutputDeviceUID = nil
            apps[index].outputDeviceUnavailable = false
        }
        applyRouting(for: apps[index])
        clearPermissionIfNoActiveAdjustments()
        refreshApps()
    }

    // MARK: - List visibility (issue #300)

    /// Takes a row out of the list. Its saved volume and route are kept for
    /// the day it comes back; while hidden the app is never tapped, so it
    /// always plays untouched. The Finder keeps its own preference key, from
    /// the days when it was the only row that could be hidden.
    package func hideFromList(_ app: MixerApp) {
        guard let id = app.persistenceID else { return }
        if id == MixerRoutingSupport.finderBundleIdentifier {
            UserDefaults.standard[Preferences.mixerShowFinder] = false
        } else {
            var hidden = savedHiddenApps()
            hidden[id] = app.name
            persistHiddenApps(hidden)
        }
        publishHiddenApps()
        refreshApps()
    }

    /// Puts a hidden app back on the list; its saved volume and route apply
    /// again on the next refresh.
    package func showInList(id: String) {
        if id == MixerRoutingSupport.finderBundleIdentifier {
            UserDefaults.standard[Preferences.mixerShowFinder] = true
        } else {
            var hidden = savedHiddenApps()
            hidden.removeValue(forKey: id)
            persistHiddenApps(hidden)
        }
        publishHiddenApps()
        refreshApps()
    }

    private func savedHiddenApps() -> [String: String] {
        MixerRoutingSupport.sanitizedHiddenApps(
            UserDefaults.standard.dictionary(forKey: DefaultsKey.mixerHiddenApps) ?? [:])
    }

    private func persistHiddenApps(_ hidden: [String: String]) {
        if hidden.isEmpty {
            UserDefaults.standard.removeObject(forKey: DefaultsKey.mixerHiddenApps)
        } else {
            UserDefaults.standard.set(hidden, forKey: DefaultsKey.mixerHiddenApps)
        }
    }

    /// Rebuilds the published hidden list: the stored map, plus the Finder
    /// while its toggle keeps it out, sorted the same way as the visible rows.
    private func publishHiddenApps() {
        var entries = savedHiddenApps().map { MixerHiddenApp(id: $0.key, name: $0.value) }
        if !UserDefaults.standard[Preferences.mixerShowFinder] {
            let finderID = MixerRoutingSupport.finderBundleIdentifier
            let name = NSRunningApplication.runningApplications(withBundleIdentifier: finderID)
                .first?.localizedName ?? "Finder"
            entries.append(MixerHiddenApp(id: finderID, name: name))
        }
        entries.sort {
            MixerRoutingSupport.displayOrderedBefore(name: $0.name, id: $0.id,
                                                     otherName: $1.name, otherID: $1.id)
        }
        if hiddenApps != entries { hiddenApps = entries }
    }

    /// The volume of a row: from disk when the row has a key to save under,
    /// otherwise from this session only. Static so a refresh pass can resolve
    /// rows off the main thread from copies of the session maps.
    nonisolated private static func storedVolume(for identity: MixerRowIdentity,
                                     saved: [String: Double],
                                     session: [String: Double]) -> Double? {
        guard let key = identity.persistenceID else { return session[identity.rowID] }
        return saved[key]
    }

    nonisolated private static func storedRoute(for identity: MixerRowIdentity,
                                    saved: [String: String],
                                    session: [String: String]) -> String? {
        guard let key = identity.persistenceID else { return session[identity.rowID] }
        return saved[key]
    }

    private func storedVolume(for identity: MixerRowIdentity, saved: [String: Double]) -> Double? {
        Self.storedVolume(for: identity, saved: saved, session: sessionVolumes)
    }

    private func storedRoute(for identity: MixerRowIdentity, saved: [String: String]) -> String? {
        Self.storedRoute(for: identity, saved: saved, session: sessionRoutes)
    }

    /// Main thread. A refresh pass resolves volumes from the copy it captured
    /// when it was requested, and `setVolume` can write while the pass is still
    /// reading the HAL. Resolving them again at publish time keeps that newer
    /// write from being reverted; everything else in a row stays as read.
    private func applyingCurrentVolumes(to rows: [MixerApp]) -> [MixerApp] {
        let saved = savedVolumes()
        return rows.map { row in
            var row = row
            row.volume = row.isBypassed ? 1 : (storedVolume(for: row.identity, saved: saved) ?? 1)
            return row
        }
    }

    private func persistVolume(_ volume: Double, for app: MixerApp) {
        guard let id = app.persistenceID else {
            // Neither a bundle id nor a display name: nothing stable to write
            // down. The slider still works while the app runs.
            if isUnity(volume) {
                sessionVolumes.removeValue(forKey: app.id)
            } else {
                sessionVolumes[app.id] = volume
            }
            return
        }
        var volumes = savedVolumes()
        if isUnity(volume) {
            volumes.removeValue(forKey: id)
        } else {
            volumes[id] = volume
        }
        UserDefaults.standard.set(volumes, forKey: DefaultsKey.appVolumes)
    }

    private func persistOutputDeviceUID(_ uid: String?, for app: MixerApp) {
        guard let id = app.persistenceID else {
            if let uid {
                sessionRoutes[app.id] = uid
            } else {
                sessionRoutes.removeValue(forKey: app.id)
            }
            return
        }
        var routes = savedOutputDeviceUIDs()
        if let uid {
            routes[id] = uid
        } else {
            routes.removeValue(forKey: id)
        }
        UserDefaults.standard.set(routes, forKey: DefaultsKey.appOutputDevices)
    }

    private func persistOutputDeviceUIDs(_ routes: [String: String]) {
        if routes.isEmpty {
            UserDefaults.standard.removeObject(forKey: DefaultsKey.appOutputDevices)
        } else {
            UserDefaults.standard.set(routes, forKey: DefaultsKey.appOutputDevices)
        }
    }

    private func clearPermissionIfNoActiveAdjustments() {
        guard needsPermission,
              !apps.contains(where: appNeedsEngine),
              engines.isEmpty,
              builds.isEmpty else { return }
        needsPermission = false
    }

    // MARK: - CoreAudio plumbing

    /// Every process object the audio HAL knows about. The island's level
    /// reader groups them by responsible app the same way this mixer does.
    nonisolated package static func audioProcessObjects() -> [AudioObjectID] {
        objectList(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyProcessObjectList)
    }

    /// The bundle id the audio HAL itself reports for a process object. Used
    /// only to fill in an identity the running-application lookup could not
    /// provide, never to override it.
    nonisolated private static func processBundleIdentifier(of object: AudioObjectID) -> String? {
        guard #available(macOS 14.4, *) else { return nil }
        var bundleRef: CFString = "" as CFString
        guard read(object, kAudioProcessPropertyBundleID, &bundleRef) else { return nil }
        let bundleID = bundleRef as String
        return bundleID.isEmpty ? nil : bundleID
    }

    nonisolated private static let outputVolumeSelectors: [AudioObjectPropertySelector] = [
        kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
        kAudioDevicePropertyVolumeScalar,
    ]

    nonisolated private static func outputVolume(for deviceID: AudioObjectID) -> Float32? {
        for selector in outputVolumeSelectors {
            var address = AudioObjectPropertyAddress(mSelector: selector,
                                                     mScope: kAudioObjectPropertyScopeOutput,
                                                     mElement: kAudioObjectPropertyElementMain)
            guard AudioObjectHasProperty(deviceID, &address) else { continue }
            var volume: Float32 = 0
            if read(deviceID, selector, &volume, scope: kAudioObjectPropertyScopeOutput) {
                return volume
            }
        }
        return nil
    }

    nonisolated static func hasSettableOutputVolume(for deviceID: AudioObjectID) -> Bool {
        for selector in outputVolumeSelectors {
            var address = AudioObjectPropertyAddress(mSelector: selector,
                                                     mScope: kAudioObjectPropertyScopeOutput,
                                                     mElement: kAudioObjectPropertyElementMain)
            guard AudioObjectHasProperty(deviceID, &address) else { continue }
            var isSettable = DarwinBoolean(false)
            if AudioObjectIsPropertySettable(deviceID, &address, &isSettable) == noErr,
               isSettable.boolValue {
                return true
            }
        }
        return false
    }

    nonisolated private static func outputDevices(defaultUID: String?) -> [MixerOutputDevice] {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject),
                                             &address, 0, nil, &size) == noErr else { return [] }
        var deviceIDs = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject),
                                         &address, 0, nil, &size, &deviceIDs) == noErr else { return [] }

        var devices: [MixerOutputDevice] = []
        for deviceID in deviceIDs {
            let streams = outputStreams(deviceID)
            guard !streams.isEmpty else { continue }

            var isAlive: UInt32 = 1
            if read(deviceID, kAudioDevicePropertyDeviceIsAlive, &isAlive), isAlive == 0 {
                continue
            }
            var isHidden: UInt32 = 0
            if read(deviceID, kAudioDevicePropertyIsHidden, &isHidden), isHidden != 0 {
                continue
            }
            let canBeDefaultOutput = canBeDefault(deviceID,
                                                  selector: kAudioDevicePropertyDeviceCanBeDefaultDevice)
            let canBeDefaultSystemOutput = canBeDefault(
                deviceID,
                selector: kAudioDevicePropertyDeviceCanBeDefaultSystemDevice)

            var uidRef: CFString = "" as CFString
            guard read(deviceID, kAudioDevicePropertyDeviceUID, &uidRef) else { continue }
            let uid = uidRef as String
            guard !uid.isEmpty else { continue }

            var nameRef: CFString = "" as CFString
            let name = read(deviceID, kAudioObjectPropertyName, &nameRef)
                ? nameRef as String
                : uid
            guard !MicMuteSupport.isOwnDevice(name: name) else { continue }
            let dataSourceName = outputDataSourceName(for: deviceID)
            let terminalTypes: [UInt32] = streams.compactMap { stream in
                var terminal: UInt32 = kAudioStreamTerminalTypeUnknown
                return read(stream, kAudioStreamPropertyTerminalType, &terminal) ? terminal : nil
            }
            var transportType: UInt32 = 0
            _ = read(deviceID, kAudioDevicePropertyTransportType, &transportType)

            devices.append(MixerOutputDevice(id: uid,
                                             uid: uid,
                                             name: name,
                                             isDefault: uid == defaultUID,
                                             isHeadphones: MixerRoutingSupport.outputLooksLikeHeadphones(
                                                name: name,
                                                uid: uid,
                                                dataSourceName: dataSourceName,
                                                terminalTypes: terminalTypes),
                                             isAirPlay: transportType == kAudioDeviceTransportTypeAirPlay,
                                             canBeDefaultOutput: canBeDefaultOutput,
                                             canBeDefaultSystemOutput: canBeDefaultSystemOutput,
                                             priorityTier: MixerRoutingSupport.PriorityTier(
                                                transportType: transportType),
                                             audioObjectID: deviceID))
        }

        // Always listed while the picker API exists, next to any AirPlay device
        // macOS itself exposes: the two are different routes. It is a per-app
        // route only: picking a speaker never moves the Mac's own output, so it
        // is never offered as the system, alert-sound or priority output.
        if AirPlayRouteManager.isListed {
            let airPlayName: String
            if let active = AirPlayRouteManager.currentSpeakerName, !active.isEmpty {
                airPlayName = "\(active) (AirPlay)"
            } else {
                airPlayName = "AirPlay"
            }
            devices.append(MixerOutputDevice(id: AirPlayRouteManager.airPlaySentinelUID,
                                             uid: AirPlayRouteManager.airPlaySentinelUID,
                                             name: airPlayName,
                                             isDefault: false,
                                             isHeadphones: false,
                                             isAirPlay: true,
                                             canBeDefaultOutput: false,
                                             canBeDefaultSystemOutput: false,
                                             priorityTier: .hardware,
                                             audioObjectID: 0))
        }

        return devices.sorted { lhs, rhs in
            MixerRoutingSupport.deviceDisplayOrderedBefore(
                isDefault: lhs.isDefault, name: lhs.name, uid: lhs.uid,
                otherIsDefault: rhs.isDefault, otherName: rhs.name, otherUID: rhs.uid)
        }
    }

    nonisolated private static func outputDataSourceName(for deviceID: AudioObjectID) -> String? {
        var dataSourceID: UInt32 = 0
        guard read(deviceID,
                   kAudioDevicePropertyDataSource,
                   &dataSourceID,
                   scope: kAudioObjectPropertyScopeOutput) else { return nil }

        var address = AudioObjectPropertyAddress(
            mSelector: kAudioDevicePropertyDataSourceNameForIDCFString,
            mScope: kAudioObjectPropertyScopeOutput,
            mElement: kAudioObjectPropertyElementMain)
        var nameRef: CFString = "" as CFString
        let status = withUnsafeMutablePointer(to: &dataSourceID) { dataSourcePointer in
            withUnsafeMutablePointer(to: &nameRef) { namePointer in
                var translation = AudioValueTranslation(
                    mInputData: UnsafeMutableRawPointer(dataSourcePointer),
                    mInputDataSize: UInt32(MemoryLayout<UInt32>.size),
                    mOutputData: UnsafeMutableRawPointer(namePointer),
                    mOutputDataSize: UInt32(MemoryLayout<CFString>.size))
                var size = UInt32(MemoryLayout<AudioValueTranslation>.size)
                return AudioObjectGetPropertyData(
                    deviceID,
                    &address,
                    0,
                    nil,
                    &size,
                    &translation)
            }
        }
        guard status == noErr else { return nil }
        return nameRef as String
    }

    /// How many channels each output stream of a device carries, in order,
    /// empty when the device cannot say.
    nonisolated fileprivate static func outputStreamChannels(of deviceID: AudioObjectID) -> [Int] {
        var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreamConfiguration,
                                                 mScope: kAudioDevicePropertyScopeOutput,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(deviceID, &address, 0, nil, &size) == noErr,
              size >= UInt32(MemoryLayout<AudioBufferList>.size) else { return [] }
        let storage = UnsafeMutableRawPointer.allocate(
            byteCount: Int(size), alignment: MemoryLayout<AudioBufferList>.alignment)
        defer { storage.deallocate() }
        guard AudioObjectGetPropertyData(deviceID, &address, 0, nil, &size, storage) == noErr else {
            return []
        }
        return UnsafeMutableAudioBufferListPointer(
            storage.assumingMemoryBound(to: AudioBufferList.self)).map { Int($0.mNumberChannels) }
    }

    nonisolated fileprivate static func outputStreams(_ deviceID: AudioObjectID) -> [AudioStreamID] {
        var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyStreams,
                                                 mScope: kAudioObjectPropertyScopeOutput,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(deviceID, &address, 0, nil, &size) == noErr,
              size >= MemoryLayout<AudioStreamID>.size else { return [] }
        var streams = [AudioStreamID](repeating: 0, count: Int(size) / MemoryLayout<AudioStreamID>.size)
        guard AudioObjectGetPropertyData(deviceID, &address, 0, nil, &size, &streams) == noErr else { return [] }
        return Array(streams.prefix(Int(size) / MemoryLayout<AudioStreamID>.size))
    }

    nonisolated private static func canBeDefault(_ deviceID: AudioObjectID,
                                     selector: AudioObjectPropertySelector) -> Bool {
        var value: UInt32 = 0
        return read(deviceID, selector, &value, scope: kAudioObjectPropertyScopeOutput) && value != 0
    }

    nonisolated private static func defaultOutputDeviceUID(
        selector: AudioObjectPropertySelector = kAudioHardwarePropertyDefaultOutputDevice
    ) -> String? {
        var defaultDevice = AudioObjectID(0)
        guard read(AudioObjectID(kAudioObjectSystemObject),
                   selector, &defaultDevice),
              defaultDevice != 0 else { return nil }
        var uidRef: CFString = "" as CFString
        guard read(defaultDevice, kAudioDevicePropertyDeviceUID, &uidRef) else { return nil }
        return uidRef as String
    }

    nonisolated private static func setDefaultDevice(_ deviceID: AudioObjectID,
                                         selector: AudioObjectPropertySelector) -> OSStatus {
        var nextDeviceID = deviceID
        var address = AudioObjectPropertyAddress(mSelector: selector,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        return AudioObjectSetPropertyData(AudioObjectID(kAudioObjectSystemObject),
                                          &address,
                                          0,
                                          nil,
                                          UInt32(MemoryLayout<AudioObjectID>.size),
                                          &nextDeviceID)
    }

    nonisolated private static func setOutputVolume(_ volume: Float32, for deviceID: AudioObjectID,
                                                    permitsFallback: Bool = true) -> Bool {
        let clamped = min(max(volume, 0), 1)
        for selector in outputVolumeSelectors {
            var address = AudioObjectPropertyAddress(mSelector: selector,
                                                     mScope: kAudioObjectPropertyScopeOutput,
                                                     mElement: kAudioObjectPropertyElementMain)
            guard AudioObjectHasProperty(deviceID, &address) else { continue }

            var isSettable = DarwinBoolean(false)
            guard AudioObjectIsPropertySettable(deviceID, &address, &isSettable) == noErr,
                  isSettable.boolValue else { continue }

            var nextVolume = clamped
            let status = AudioObjectSetPropertyData(deviceID,
                                                    &address,
                                                    0,
                                                    nil,
                                                    UInt32(MemoryLayout<Float32>.size),
                                                    &nextVolume)
            if status == noErr { return true }
            if !permitsFallback { return false }
        }
        return false
    }

    /// Some USB drivers expose plateaus through scalar/dB conversion. A key
    /// uses those only as a target hint, with readback after the write.
    nonisolated private static func requiresQuantizedOutputKeys(for device: AudioObjectID,
                                                                ifTransportUnknown: Bool = true) -> Bool {
        var transport: UInt32 = 0
        guard read(device, kAudioDevicePropertyTransportType, &transport) else { return ifTransportUnknown }
        return transport == kAudioDeviceTransportTypeUSB
    }

    /// A USB output can have a working slider with only a virtual main
    /// volume; its keys then go to macOS, which steps it natively.
    nonisolated private static func volumeStepsNeedNativeKeys(for device: AudioObjectID?) -> Bool {
        guard let device else { return false }
        return requiresQuantizedOutputKeys(for: device, ifTransportUnknown: false)
            && !hasSettableMainOutputScalar(for: device)
    }

    nonisolated private static func hasSettableMainOutputScalar(for device: AudioObjectID) -> Bool {
        var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyVolumeScalar,
                                                 mScope: kAudioObjectPropertyScopeOutput,
                                                 mElement: kAudioObjectPropertyElementMain)
        var settable = DarwinBoolean(false)
        return AudioObjectHasProperty(device, &address)
            && AudioObjectIsPropertySettable(device, &address, &settable) == noErr && settable.boolValue
    }

    /// Virtual main volume can aggregate channels while preserving balance.
    /// Its curve must not be inferred from one channel's conversion. Only a
    /// matching, settable main scalar is eligible for the single-write path.
    nonisolated private static func hasSettableScalarOutput(for device: AudioObjectID,
                                                            matching volume: Double) -> Bool {
        var actual: Float32 = 0
        return hasSettableMainOutputScalar(for: device)
            && read(device, kAudioDevicePropertyVolumeScalar, &actual, scope: kAudioObjectPropertyScopeOutput)
            && actual.isFinite && abs(Double(actual) - volume) < 0.0001
    }

    nonisolated private static func quantizedOutputVolume(_ volume: Double, for device: AudioObjectID) -> Double? {
        var value = Float32(volume)
        for selector in [kAudioDevicePropertyVolumeScalarToDecibels, kAudioDevicePropertyVolumeDecibelsToScalar] {
            var address = AudioObjectPropertyAddress(mSelector: selector,
                                                     mScope: kAudioObjectPropertyScopeOutput,
                                                     mElement: kAudioObjectPropertyElementMain)
            var size = UInt32(MemoryLayout<Float32>.size)
            guard AudioObjectHasProperty(device, &address),
                  AudioObjectGetPropertyData(device, &address, 0, nil, &size, &value) == noErr,
                  size == UInt32(MemoryLayout<Float32>.size), value.isFinite else { return nil }
        }
        return Double(value)
    }

    nonisolated private static func setOutputScalarVolume(_ volume: Double, for device: AudioObjectID) -> Bool {
        var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyVolumeScalar,
                                                 mScope: kAudioObjectPropertyScopeOutput,
                                                 mElement: kAudioObjectPropertyElementMain)
        var value = Float32(volume)
        return AudioObjectSetPropertyData(device, &address, 0, nil, UInt32(MemoryLayout<Float32>.size), &value) == noErr
    }

    /// System volume as people mean it: the default output device's main
    /// scalar. Static on purpose so callers (the command bar) never spin the
    /// mixer up; false when the device exposes no software volume control.
    @discardableResult
    nonisolated package static func setSystemOutputVolume(_ volume: Double) -> Bool {
        guard let device = defaultOutputDeviceID() else { return false }
        let level = min(max(volume, 0), 1)
        let applied = setOutputVolume(Float32(level), for: device)
        // Mute is a separate switch from the level, so asking for a volume
        // while the Mac is muted would set a number nobody can hear, and 0%
        // without the switch still plays on some outputs. The switch follows
        // the level, as the system's own volume keys do; an output without
        // a settable mute element takes the level alone.
        setOutputMuted(MixerRoutingSupport.mutesOutput(atVolume: level), for: device)
        return applied
    }

    /// Whether the sound is currently cut, or nil when this output has no
    /// mute switch of its own.
    nonisolated package static func systemOutputIsMuted() -> Bool? {
        guard let device = defaultOutputDeviceID() else { return nil }
        return outputMuted(for: device)
    }

    @discardableResult
    nonisolated package static func setSystemOutputMuted(_ muted: Bool) -> Bool {
        guard let device = defaultOutputDeviceID() else { return false }
        return setOutputMuted(muted, for: device)
    }

    nonisolated static func defaultOutputDeviceID() -> AudioObjectID? {
        var device = AudioObjectID(0)
        guard read(AudioObjectID(kAudioObjectSystemObject),
                   kAudioHardwarePropertyDefaultOutputDevice, &device),
              device != 0 else { return nil }
        return device
    }

    /// The mute switch can sit on the device as a whole or on each channel,
    /// depending on the driver, so both are tried before giving up.
    nonisolated private static func muteElements(for deviceID: AudioObjectID) -> [AudioObjectPropertyElement] {
        [kAudioObjectPropertyElementMain, 1, 2]
    }

    nonisolated private static func outputMuted(for deviceID: AudioObjectID) -> Bool? {
        for element in muteElements(for: deviceID) {
            var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyMute,
                                                     mScope: kAudioObjectPropertyScopeOutput,
                                                     mElement: element)
            guard AudioObjectHasProperty(deviceID, &address) else { continue }
            var value: UInt32 = 0
            var size = UInt32(MemoryLayout<UInt32>.size)
            guard AudioObjectGetPropertyData(deviceID, &address, 0, nil, &size, &value) == noErr
            else { continue }
            return value != 0
        }
        return nil
    }

    @discardableResult
    nonisolated private static func setOutputMuted(_ muted: Bool, for deviceID: AudioObjectID) -> Bool {
        var changed = false
        for element in muteElements(for: deviceID) {
            var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyMute,
                                                     mScope: kAudioObjectPropertyScopeOutput,
                                                     mElement: element)
            guard AudioObjectHasProperty(deviceID, &address) else { continue }
            var settable = DarwinBoolean(false)
            guard AudioObjectIsPropertySettable(deviceID, &address, &settable) == noErr,
                  settable.boolValue else { continue }
            var value: UInt32 = muted ? 1 : 0
            if AudioObjectSetPropertyData(deviceID, &address, 0, nil,
                                          UInt32(MemoryLayout<UInt32>.size), &value) == noErr {
                changed = true
            }
        }
        return changed
    }

    /// A property holding a list of objects, empty when it cannot be read.
    /// Only what the HAL actually returned counts, and never a zero ID.
    nonisolated fileprivate static func objectList(_ object: AudioObjectID,
                                       _ selector: AudioObjectPropertySelector,
                                       scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> [AudioObjectID] {
        var address = AudioObjectPropertyAddress(mSelector: selector,
                                                 mScope: scope,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size: UInt32 = 0
        guard AudioObjectGetPropertyDataSize(object, &address, 0, nil, &size) == noErr,
              size >= UInt32(MemoryLayout<AudioObjectID>.size) else { return [] }
        var objects = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
        guard AudioObjectGetPropertyData(object, &address, 0, nil, &size, &objects) == noErr else {
            return []
        }
        return objects.prefix(Int(size) / MemoryLayout<AudioObjectID>.size).filter { $0 != 0 }
    }

    /// The UIDs of every device inside an aggregate, empty for any other
    /// device. The list arrives retained, and is released here.
    nonisolated fileprivate static func subDeviceUIDs(of device: AudioObjectID) -> [String] {
        var address = AudioObjectPropertyAddress(mSelector: kAudioAggregateDevicePropertyFullSubDeviceList,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var list: Unmanaged<CFArray>?
        var size = UInt32(MemoryLayout<Unmanaged<CFArray>?>.size)
        guard AudioObjectGetPropertyData(device, &address, 0, nil, &size, &list) == noErr,
              size == UInt32(MemoryLayout<Unmanaged<CFArray>?>.size),
              let list else { return [] }
        return (list.takeRetainedValue() as? [String]) ?? []
    }

    /// The device the HAL knows by this UID, nil when none is connected.
    nonisolated fileprivate static func deviceID(forUID uid: String) -> AudioObjectID? {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyTranslateUIDToDevice,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var qualifier = uid as CFString
        var device = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = withUnsafePointer(to: &qualifier) { pointer in
            AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address,
                                       UInt32(MemoryLayout<CFString>.size), pointer, &size, &device)
        }
        return status == noErr && device != kAudioObjectUnknown ? device : nil
    }

    @discardableResult
    nonisolated fileprivate static func read<T>(_ object: AudioObjectID,
                                    _ selector: AudioObjectPropertySelector,
                                    _ value: inout T,
                                    scope: AudioObjectPropertyScope = kAudioObjectPropertyScopeGlobal) -> Bool {
        var address = AudioObjectPropertyAddress(mSelector: selector,
                                                 mScope: scope,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size = UInt32(MemoryLayout<T>.size)
        return withUnsafeMutablePointer(to: &value) { pointer in
            AudioObjectGetPropertyData(object, &address, 0, nil, &size,
                                       UnsafeMutableRawPointer(pointer)) == noErr
        }
    }
}

// MARK: - Tap engine

/// Where the mixer's engines are torn down, away from the main thread.
package enum MixerEngineTeardown {
    /// How many teardowns may sit in the HAL at once. Operations past the
    /// bound wait in the queue holding no thread, so however often a wedged
    /// HAL parks a destroy, the shared pool loses at most this many workers
    /// (issue #971).
    package static let maximumConcurrent = 4
    /// A broken HAL path can park inside teardown — `AudioHardwareDestroyProcessTap`
    /// on a wedged tap is the one that does it. Serialized, that one call left
    /// every later engine's aggregate and tap alive behind it, for as long as
    /// the app ran. Overlapping them lets the rest through, under the bound
    /// above so the parked ones cannot take the thread pool with them.
    package static let queue: OperationQueue = {
        let operations = OperationQueue()
        operations.name = "com.vitruviansoftware.vitruvian.mixer.teardown"
        operations.qualityOfService = .utility
        operations.maxConcurrentOperationCount = maximumConcurrent
        return operations
    }()
}

/// Availability-erased face of the engine, so the mixer can store engines on
/// any macOS while the implementation requires 14.4.
private protocol GainEngine: AnyObject {
    var gain: Float { get set }
    var tappedObjects: [AudioObjectID] { get }
    var outputDeviceUID: String { get }
    /// The hardware output that clocks an engine streaming elsewhere (AirPlay),
    /// nil for an engine that plays on `outputDeviceUID` itself.
    var clockDeviceUID: String? { get }
    /// How many IO callbacks the engine has completed. A count that stops
    /// moving while the tapped app is playing means the aggregate is no
    /// longer rendering, so the tap can only mute (issue #341).
    var renderCycles: UInt64 { get }
    var requiresRebuild: Bool { get }
    /// Reads again the output the app plays to, in case a move went
    /// unannounced, and corrects the tap's level for it. Unless `immediately`,
    /// at most once a second, however often it is asked.
    func refreshLevelCompensation(immediately: Bool)
    func stop()
}

private extension GainEngine {
    var requiresRebuild: Bool { false }
}

/// Keeps a tap's level correct for the outputs its processes play to.
///
/// The stereo mixdown tap loses level according to that output
/// (`MixerRoutingSupport.tapLevelCompensation`), and the app can move to
/// another one while the engine keeps running, as when headphones take over
/// from a TV. Each move is announced on the app's process objects, so the
/// correction is read again at once, off the audio thread. Without that, an
/// app moving from a wide output to a stereo one would play several times
/// too loud until something else refreshed it.
///
/// A tap that mixes every process but a few, like the screen recorder's,
/// follows them as they come and go, since a video started mid recording can
/// play through a process that was not there before. Only the processes that
/// arrived or left change their listeners, and a change that leaves the
/// watch's processes as they were costs no read.
///
/// Shared between the HAL callback, the audio engines, the recorder and its
/// own queue: the pending flags are guarded by `pendingLock`, the listener
/// bookkeeping by `listenLock`, and the values only its `queue` touches say
/// so where they are declared. Not limited to macOS 14.4, unlike the taps
/// that use it, so the recorder and the island's level reader can hold one.
final class LevelCompensationWatch: @unchecked Sendable {
    /// Touched only on `queue` once the watch follows the process list.
    private var objects: [AudioObjectID]
    /// Set when the watch follows every process but these.
    private let excluded: Set<AudioObjectID>?
    private let store: (Float) -> Void
    /// Guards the listener bookkeeping, which a followed process list
    /// changes on `queue` while `stopListening` may run on a teardown queue.
    private let listenLock = NSLock()
    private var listenedObjects: [AudioObjectID] = []
    private var listensToProcessList = false
    private var client: UnsafeMutableRawPointer?
    /// One read waits at most, however often a slider drag or a burst of
    /// announcements asks for one. An urgent request among them is read even
    /// when the last read is recent.
    private let pendingLock = NSLock()
    private var refreshPending = false
    private var immediatePending = false
    /// Serial, so two reads in a row cannot land out of order, and one per
    /// engine, so a read waiting on an output that is being reconfigured
    /// never holds back another engine's correction. The two values below
    /// are touched only on it.
    private let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.mixer.level",
                                      qos: .userInitiated)
    private var lastDevices = Set<AudioObjectID>()
    private var lastReadAt: CFAbsoluteTime = 0

    /// How long an engine being built waits for its first read. Long enough
    /// for any output that answers, short enough that one being reconfigured
    /// never holds the shared build queue behind it.
    private static let firstReadWait = DispatchTimeInterval.milliseconds(50)
    private let firstRead = DispatchSemaphore(value: 0)

    private init(objects: [AudioObjectID], excluded: Set<AudioObjectID>? = nil,
                 store: @escaping (Float) -> Void) {
        self.objects = objects
        self.excluded = excluded
        self.store = store
    }

    /// Listens first and reads after, so a move made while the engine was
    /// being built is already in the first value. The read runs on the
    /// watch's own queue like every later one, while the engine builds the
    /// rest, and `waitForFirstRead` awaits it only briefly. Until it lands,
    /// or for an app that plays nowhere yet, the app plays with no
    /// correction and gets it once its output answers or is announced.
    static func started(objects: [AudioObjectID],
                        store: @escaping (Float) -> Void) -> LevelCompensationWatch {
        let watch = LevelCompensationWatch(objects: objects, store: store)
        let client = Unmanaged.passRetained(watch).toOpaque()
        for object in objects {
            var address = Self.address
            if AudioObjectAddPropertyListener(object, &address, Self.listener, client) == noErr {
                watch.listenedObjects.append(object)
            }
        }
        if watch.listenedObjects.isEmpty {
            Unmanaged<LevelCompensationWatch>.fromOpaque(client).release()
        } else {
            watch.client = client
        }
        watch.queue.async {
            watch.read()
            watch.firstRead.signal()
        }
        return watch
    }

    /// Follows every process but these, read the same way. The process list
    /// is listened to first, so a process that arrives while the first read
    /// runs is not missed.
    static func started(everyProcessExcept excluded: [AudioObjectID],
                        store: @escaping (Float) -> Void) -> LevelCompensationWatch {
        let watch = LevelCompensationWatch(objects: [], excluded: Set(excluded), store: store)
        let client = Unmanaged.passRetained(watch).toOpaque()
        watch.client = client
        var address = Self.processListAddress
        watch.listensToProcessList = AudioObjectAddPropertyListener(
            AudioObjectID(kAudioObjectSystemObject), &address, Self.listener, client) == noErr
        watch.queue.async {
            _ = watch.followProcessList()
            watch.read()
            watch.firstRead.signal()
        }
        return watch
    }

    /// Called once, just before the engine starts rendering.
    func waitForFirstRead() {
        _ = firstRead.wait(timeout: .now() + Self.firstReadWait)
    }

    func refresh(immediately: Bool) {
        let queued = pendingLock.withLock {
            immediatePending = immediatePending || immediately
            guard !refreshPending else { return false }
            refreshPending = true
            return true
        }
        guard queued else { return }
        queue.async { [self] in
            // Cleared before the read, so a move announced during it is read too.
            let immediately = pendingLock.withLock {
                defer {
                    refreshPending = false
                    immediatePending = false
                }
                return immediatePending
            }
            guard MixerRoutingSupport.tapLevelReadIsDue(
                immediately: immediately,
                sinceLastRead: CFAbsoluteTimeGetCurrent() - lastReadAt) else { return }
            read()
        }
    }

    /// Removes the listeners on the engines' teardown queue, since a wedged
    /// HAL can park the removal. Weak, because the queue can keep a finished
    /// block alive long after it ran, and the listener retain already holds
    /// the watch until the removal.
    func stop() {
        MixerEngineTeardown.queue.addOperation { [weak self] in self?.stopListening() }
    }

    /// A removal the HAL refuses keeps this small object alive: a late
    /// callback is safer than one into released memory. A process that
    /// already quit is the exception, because the HAL no longer knows its
    /// object and nothing can call back on it.
    private func stopListening() {
        let (client, listened, processList) = listenLock.withLock {
            defer {
                self.client = nil
                listenedObjects.removeAll()
                listensToProcessList = false
            }
            return (self.client, listenedObjects, listensToProcessList)
        }
        guard let client else { return }
        var removedAll = true
        for object in listened {
            var address = Self.address
            let status = AudioObjectRemovePropertyListener(object, &address, Self.listener, client)
            if status != noErr && status != kAudioHardwareBadObjectError {
                removedAll = false
            }
        }
        if processList {
            var address = Self.processListAddress
            if AudioObjectRemovePropertyListener(AudioObjectID(kAudioObjectSystemObject), &address,
                                                 Self.listener, client) != noErr {
                removedAll = false
            }
        }
        if removedAll { Unmanaged<LevelCompensationWatch>.fromOpaque(client).release() }
    }

    /// Picks up the processes that arrived and lets go of those that left,
    /// answering whether anything changed. Runs on `queue` only.
    private func followProcessList() -> Bool {
        guard let excluded else { return false }
        let current = AppVolumeMixer.audioProcessObjects().filter { $0 != 0 && !excluded.contains($0) }
        guard Set(current) != Set(objects) else { return false }
        objects = current
        listenLock.withLock {
            // Stopped: nothing may be added that no one would remove.
            guard let client else { return }
            let changes = MixerRoutingSupport.listenerChanges(listened: Set(listenedObjects),
                                                              wanted: Set(current))
            listenedObjects.removeAll { object in
                guard changes.remove.contains(object) else { return false }
                var address = Self.address
                let status = AudioObjectRemovePropertyListener(object, &address, Self.listener, client)
                // A process that quit took its listener with it. Any other
                // failure stays tracked, so stop cannot release a client
                // the HAL may still call.
                return status == noErr || status == kAudioHardwareBadObjectError
            }
            for object in changes.add {
                var address = Self.address
                if AudioObjectAddPropertyListener(object, &address, Self.listener, client) == noErr {
                    listenedObjects.append(object)
                }
            }
        }
        return true
    }

    /// Runs on `queue` only.
    private func read() {
        lastReadAt = CFAbsoluteTimeGetCurrent()
        var devices = Set<AudioObjectID>()
        for object in objects { devices.formUnion(Self.processOutputDevices(of: object)) }
        if let first = MixerRoutingSupport.tapLevelBeforeReading(
            devices: devices,
            lastDevices: lastDevices,
            defaultOutputDevices: devices.isEmpty ? Self.defaultOutputDevices() : []) {
            store(Float(first))
        }
        guard !devices.isEmpty else { return }
        lastDevices = devices
        store(Float(MixerRoutingSupport.tapLevelCompensation(
            streamChannels: devices.map { Self.stereoStreamChannels(of: $0) })))
    }

    /// The outputs a process plays to right now, empty while it plays nothing.
    /// A process on an aggregate lists the devices inside it.
    private static func processOutputDevices(of process: AudioObjectID) -> [AudioObjectID] {
        AppVolumeMixer.objectList(process, address.mSelector, scope: address.mScope)
    }

    /// The default output as an app's own outputs would list it. The devices
    /// inside an aggregate are found by UID, so they are the same device
    /// objects the app reports, never the aggregate's own sub-device objects.
    private static func defaultOutputDevices() -> Set<AudioObjectID> {
        guard let output = AppVolumeMixer.defaultOutputDeviceID() else { return [] }
        return MixerRoutingSupport.outputDevices(of: output,
                                                 subDeviceUIDs: AppVolumeMixer.subDeviceUIDs(of:),
                                                 deviceForUID: AppVolumeMixer.deviceID(forUID:))
    }

    /// Channels of the output stream a stereo app plays into on this device,
    /// which is what the tap's mixdown divides by.
    private static func stereoStreamChannels(of deviceID: AudioObjectID) -> Int? {
        let streams = AppVolumeMixer.outputStreamChannels(of: deviceID)
        guard !streams.isEmpty else { return nil }
        var stereoPair: (UInt32, UInt32) = (1, 2)
        _ = AppVolumeMixer.read(deviceID, kAudioDevicePropertyPreferredChannelsForStereo, &stereoPair,
                                scope: kAudioObjectPropertyScopeOutput)
        return MixerRoutingSupport.stereoStreamChannels(streamChannels: streams,
                                                        preferredLeftChannel: Int(stereoPair.0))
    }

    /// The device list announces changes only on the output scope.
    private static let address = AudioObjectPropertyAddress(mSelector: kAudioProcessPropertyDevices,
                                                            mScope: kAudioObjectPropertyScopeOutput,
                                                            mElement: kAudioObjectPropertyElementMain)

    private static let processListAddress = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyProcessObjectList,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain)

    private static let listener: AudioObjectPropertyListenerProc = { object, _, _, client in
        guard let client else { return noErr }
        let watch = Unmanaged<LevelCompensationWatch>.fromOpaque(client).takeUnretainedValue()
        if object == AudioObjectID(kAudioObjectSystemObject) {
            watch.queue.async {
                if watch.followProcessList() { watch.refresh(immediately: true) }
            }
        } else {
            watch.refresh(immediately: true)
        }
        return noErr
    }
}

/// A float the audio thread reads while another thread replaces it, one
/// whole value at a time and without a lock.
final class AtomicFloatBox: @unchecked Sendable {
    private var bits: Int32

    init(_ value: Float) {
        bits = Int32(bitPattern: value.bitPattern)
    }

    var value: Float {
        get {
            Float(bitPattern: UInt32(bitPattern: OSAtomicAdd32Barrier(0, &bits)))
        }
        set {
            let replacement = Int32(bitPattern: newValue.bitPattern)
            while true {
                let current = OSAtomicAdd32Barrier(0, &bits)
                if OSAtomicCompareAndSwap32Barrier(current, replacement, &bits) { return }
            }
        }
    }
}

/// Observes the contract captured by one IO callback. A format notification
/// suspends rendering immediately; HAL reads happen on a separate queue. A
/// real change leaves the old callback silent until the mixer replaces it.
/// Even a callback still arriving after stop has a retained, inert client.
@available(macOS 14.4, *)
private final class MixerTapConfiguration: @unchecked Sendable {
    struct Source {
        let device: AudioObjectID
        let stream: AudioObjectID
        let format: MixerTapFormat
    }

    private let tap: AudioObjectID
    private let aggregate: AudioObjectID
    private let objects: [AudioObjectID]
    private let source: Source?
    private let format: MixerTapFormat
    private let sampleRate: Double
    private let outputChannels: [Int]
    private let outputFormats: [AudioObjectID: MixerTapFormat]
    private let onInvalidated: @Sendable () -> Void
    private let rendering = AtomicFloatBox(1)
    private let invalidated = AtomicFloatBox(0)
    var canRender: Bool { rendering.value != 0 }
    var requiresRebuild: Bool { invalidated.value != 0 }

    private let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.mixer.format", qos: .userInitiated)
    private let lock = NSLock()
    private var pending = false
    private var immediatePending = false
    private var stopped = false
    private var lastReadAt: CFAbsoluteTime = 0
    private var registrations: [(AudioObjectID, AudioObjectPropertyAddress)] = []
    private var client: UnsafeMutableRawPointer?

    init(tap: AudioObjectID, aggregate: AudioObjectID, objects: [AudioObjectID],
         source: Source?, format: MixerTapFormat, sampleRate: Double, outputChannels: [Int],
         outputFormats: [AudioObjectID: MixerTapFormat],
         onInvalidated: @escaping @Sendable () -> Void) {
        self.tap = tap
        self.aggregate = aggregate
        self.objects = objects
        self.source = source
        self.format = format
        self.sampleRate = sampleRate
        self.outputChannels = outputChannels
        self.outputFormats = outputFormats
        self.onInvalidated = onInvalidated
    }

    @discardableResult
    func start() -> Bool {
        let client = Unmanaged.passRetained(self).toOpaque()
        self.client = client
        var properties: [(AudioObjectID, AudioObjectPropertySelector, AudioObjectPropertyScope)] = [
            (tap, kAudioTapPropertyFormat, kAudioObjectPropertyScopeGlobal),
            (aggregate, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal),
            (aggregate, kAudioDevicePropertyStreamConfiguration, kAudioObjectPropertyScopeOutput),
            (aggregate, kAudioDevicePropertyStreams, kAudioObjectPropertyScopeOutput),
        ]
        properties += outputFormats.keys.map {
            ($0, kAudioStreamPropertyVirtualFormat, kAudioObjectPropertyScopeGlobal)
        }
        if let source {
            if outputFormats[source.stream] == nil {
                properties.append((source.stream, kAudioStreamPropertyVirtualFormat, kAudioObjectPropertyScopeGlobal))
            }
            properties += objects.map { ($0, kAudioProcessPropertyDevices, kAudioObjectPropertyScopeOutput) }
        }
        for (object, selector, scope) in properties {
            var address = AudioObjectPropertyAddress(mSelector: selector, mScope: scope,
                                                     mElement: kAudioObjectPropertyElementMain)
            if AudioObjectAddPropertyListener(object, &address, Self.listener, client) == noErr {
                registrations.append((object, address))
            }
        }
        if registrations.isEmpty {
            self.client = nil
            Unmanaged<MixerTapConfiguration>.fromOpaque(client).release()
        }
        guard registrations.count == properties.count else {
            stop()
            return false
        }
        // Close the interval between the initial reads and registration.
        refresh(immediately: true, suspend: true)
        return true
    }

    func refresh(immediately: Bool, suspend: Bool = false) {
        let enqueue = lock.withLock {
            guard !stopped, !requiresRebuild else { return false }
            if suspend { rendering.value = 0 }
            immediatePending = immediatePending || immediately || suspend
            guard !pending else { return false }
            pending = true
            return true
        }
        guard enqueue else { return }
        queue.async { [self] in
            let shouldRead = lock.withLock {
                let immediately = immediatePending
                pending = false
                immediatePending = false
                return !stopped && MixerRoutingSupport.tapLevelReadIsDue(
                    immediately: immediately, sinceLastRead: CFAbsoluteTimeGetCurrent() - lastReadAt)
            }
            guard shouldRead else { return }
            lastReadAt = CFAbsoluteTimeGetCurrent()
            let unchanged = isCurrent()
            let notify = lock.withLock {
                let notify = !stopped && !requiresRebuild && !unchanged
                if !unchanged {
                    rendering.value = 0
                    invalidated.value = 1
                } else if !stopped, !immediatePending, !requiresRebuild {
                    // A new format notification needs its own validation.
                    // A periodic poll may skip its read and cannot resume audio for us.
                    rendering.value = 1
                }
                return notify
            }
            if notify { onInvalidated() }
        }
    }

    private func isCurrent() -> Bool {
        var currentFormat = AudioStreamBasicDescription()
        var currentRate: Float64 = 0
        guard AppVolumeMixer.read(tap, kAudioTapPropertyFormat, &currentFormat),
              MixerTapFormat(currentFormat) == format,
              AppVolumeMixer.read(aggregate, kAudioDevicePropertyNominalSampleRate, &currentRate),
              currentRate == sampleRate,
              AppVolumeMixer.outputStreamChannels(of: aggregate) == outputChannels,
              Set(AppVolumeMixer.outputStreams(aggregate)) == Set(outputFormats.keys) else { return false }
        for (stream, expected) in outputFormats {
            guard AppVolumeMixer.read(stream, kAudioStreamPropertyVirtualFormat, &currentFormat),
                  MixerTapFormat(currentFormat, allowNonInterleaved: true) == expected else { return false }
        }
        if let source {
            guard AppVolumeMixer.read(source.stream, kAudioStreamPropertyVirtualFormat, &currentFormat),
                  MixerTapFormat(currentFormat) == source.format else { return false }
            let devices = Set(objects.flatMap {
                AppVolumeMixer.objectList($0, kAudioProcessPropertyDevices, scope: kAudioObjectPropertyScopeOutput)
            })
            // Silence alone does not move the app. A resumed process on a
            // different output needs a new capture even if its target stayed.
            guard devices.isEmpty || devices == [source.device] else { return false }
        }
        return true
    }

    func stop() {
        let client = lock.withLock {
            stopped = true
            rendering.value = 0
            defer { self.client = nil }
            return self.client
        }
        guard let client else { return }
        let registrations = self.registrations
        MixerEngineTeardown.queue.addOperation {
            var removedAll = true
            for (object, storedAddress) in registrations {
                var address = storedAddress
                let status = AudioObjectRemovePropertyListener(object, &address, Self.listener, client)
                if status != noErr && status != kAudioHardwareBadObjectError { removedAll = false }
            }
            if removedAll { Unmanaged<MixerTapConfiguration>.fromOpaque(client).release() }
        }
    }

    private static let listener: AudioObjectPropertyListenerProc = { _, _, _, client in
        guard let client else { return noErr }
        let watch = Unmanaged<MixerTapConfiguration>.fromOpaque(client).takeUnretainedValue()
        watch.refresh(immediately: true, suspend: true)
        return noErr
    }
}

/// The audio path for one routed app: a muted process tap feeding an aggregate
/// device whose IO proc re-renders the samples scaled by `gain` onto the chosen
/// output device.
@available(macOS 14.4, *)
private final class TapGainEngine: GainEngine {
    let tappedObjects: [AudioObjectID]
    let outputDeviceUID: String
    var clockDeviceUID: String? { nil }
    var gain: Float {
        get { gainBox.value }
        set { gainBox.value = min(max(newValue, 0), Float(AppVolumeMixer.maxVolume)) }
    }

    private final class AtomicCycleBox {
        private var bits: Int64 = 0
        var value: UInt64 { UInt64(bitPattern: OSAtomicAdd64Barrier(0, &bits)) }
        func increment() { _ = OSAtomicIncrement64Barrier(&bits) }
    }

    private let gainBox = AtomicFloatBox(1)
    /// Multiplies the gain to give back what the tap took from the app's
    /// output. Same one-float exchange as the gain.
    private let compensationBox = AtomicFloatBox(1)
    private let cycleBox = AtomicCycleBox()
    private let releaseBox = AtomicFloatBox(BoostLimiter.release(sampleRate: 48000))
    var renderCycles: UInt64 { cycleBox.value }
    var requiresRebuild: Bool { configuration?.requiresRebuild ?? false }
    private var tapID = AudioObjectID(0)
    private var aggregateID = AudioObjectID(0)
    private var ioProc: AudioDeviceIOProcID?
    private var configuration: MixerTapConfiguration?
    private var levelWatch: LevelCompensationWatch?

    init?(objects: [AudioObjectID], gain: Float, outputDeviceUID: String) {
        tappedObjects = objects
        gainBox.value = min(max(gain, 0), Float(AppVolumeMixer.maxVolume))
        self.outputDeviceUID = outputDeviceUID

        guard let capture = Self.createTap(objects: objects, outputDeviceUID: outputDeviceUID) else { return nil }
        tapID = capture.id
        // Started before the aggregate, so its first read runs while the
        // aggregate is built. Every failure from here on calls stop().
        let compensation = compensationBox
        if capture.source == nil {
            levelWatch = LevelCompensationWatch.started(objects: objects) { compensation.value = $0 }
        }

        let aggregate: [String: Any] = [
            kAudioAggregateDeviceNameKey: "Vitruvian Atrium Mixer",
            kAudioAggregateDeviceUIDKey: UUID().uuidString,
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceMainSubDeviceKey: outputDeviceUID,
            kAudioAggregateDeviceSubDeviceListKey: [[kAudioSubDeviceUIDKey: outputDeviceUID]],
            kAudioAggregateDeviceTapListKey: [[
                kAudioSubTapUIDKey: capture.uid,
                kAudioSubTapDriftCompensationKey: true,
            ]],
            kAudioAggregateDeviceTapAutoStartKey: true,
        ]
        guard AudioHardwareCreateAggregateDevice(aggregate as CFDictionary, &aggregateID) == noErr,
              aggregateID != 0 else {
            // Fully initialized from here, so deinit calls stop() too. One
            // stop() tears down once and leaves nothing for the second.
            aggregateID = 0
            stop()
            return nil
        }

        let box = gainBox
        guard let sampleRate = Self.nominalSampleRate(of: aggregateID) else {
            stop()
            return nil
        }
        let outputChannels = AppVolumeMixer.outputStreamChannels(of: aggregateID)
        guard !outputChannels.isEmpty,
              capture.source == nil || outputChannels.reduce(0, +) == capture.format.channels,
              let outputFormats = Self.outputFormats(of: aggregateID) else {
            stop()
            return nil
        }
        let configuration = MixerTapConfiguration(tap: tapID, aggregate: aggregateID, objects: objects,
                                                   source: capture.source, format: capture.format,
                                                   sampleRate: sampleRate, outputChannels: outputChannels,
                                                   outputFormats: outputFormats) {
            DispatchQueue.main.async {
                MainActor.assumeIsolated { AppVolumeMixer.shared.reconcileAudioConfigurationChanges() }
            }
        }
        self.configuration = configuration
        let ramp = TapLevelRamp()
        let appliedGain = MixerRender.AppliedGain()
        // A boost pushes loud samples past full scale, and clamping the
        // overshoot flattens every peak into audible crackle (issue #326).
        // The limiter turns the whole signal down for just the moment a peak
        // would not fit, so a boosted app gets louder without distorting.
        let limiterBox = MixerOutputLimiter(
            channelCapacity: max(2, outputChannels.reduce(0, +)))
        releaseBox.value = BoostLimiter.release(sampleRate: sampleRate)
        let release = releaseBox
        let cycles = cycleBox
        let tapChannels = capture.format.channels
        guard AudioDeviceCreateIOProcIDWithBlock(&ioProc, aggregateID, nil, { now, input, _, output, _ in
            let inputBuffers = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
            let outputBuffers = UnsafeMutableAudioBufferListPointer(output)
            // Keep the tiny delay filled for every live engine. Crossing from
            // attenuation into boost then changes level without inserting a
            // fresh block of silence into audio that is already playing.
            MixerRender.limitedCycle(input: inputBuffers,
                                     output: outputBuffers,
                                     tapChannels: tapChannels,
                                     gain: { box.value * ramp.next(toward: compensation.value, hostTime: now.pointee.mHostTime) },
                                     countCycle: { cycles.increment() },
                                     limiter: limiterBox,
                                     release: release.value,
                                     canRender: { configuration.canRender },
                                     appliedGain: appliedGain)
        }) == noErr else {
            ioProc = nil
            stop()
            return nil
        }

        guard configuration.start() else {
            stop()
            return nil
        }
        levelWatch?.waitForFirstRead()

        guard AudioDeviceStart(aggregateID, ioProc) == noErr else {
            stop()
            return nil
        }
    }

    func refreshLevelCompensation(immediately: Bool) {
        levelWatch?.refresh(immediately: immediately)
        configuration?.refresh(immediately: immediately)
    }

    /// Where the new rate is read, away from whatever thread the answer
    /// arrived on. Serial, so two changes in a row cannot land out of order.
    fileprivate static let rateQueue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.mixer.rate",
                                                 qos: .userInitiated)
    fileprivate static func nominalSampleRateAddress() -> AudioObjectPropertyAddress {
        AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyNominalSampleRate,
                                   mScope: kAudioObjectPropertyScopeGlobal,
                                   mElement: kAudioObjectPropertyElementMain)
    }

    private struct Capture {
        let id: AudioObjectID
        let uid: String
        let format: MixerTapFormat
        let source: MixerTapConfiguration.Source?
    }

    private static func createTap(objects: [AudioObjectID], outputDeviceUID: String) -> Capture? {
        let source = deviceStreamSource(objects: objects, outputDeviceUID: outputDeviceUID)
        if let source, let capture = createTap(objects: objects, deviceUID: outputDeviceUID, source: source) {
            return capture
        }
        return createTap(objects: objects, deviceUID: nil, source: nil)
    }

    private static func createTap(objects: [AudioObjectID], deviceUID: String?,
                                  source: MixerTapConfiguration.Source?) -> Capture? {
        var tap = AudioObjectID(0)
        guard let uuid = createPrivateAudioTap(deviceUID == nil ? .stereoMixdown : .deviceStream,
                                               processes: objects as [NSNumber], deviceUID: deviceUID,
                                               name: nil, muteBehavior: .mutedWhenTapped, id: &tap) else { return nil }
        var asbd = AudioStreamBasicDescription()
        guard AppVolumeMixer.read(tap, kAudioTapPropertyFormat, &asbd),
              let format = MixerTapFormat(asbd),
              source == nil || format == source?.format else {
            AudioHardwareDestroyProcessTap(tap)
            return nil
        }
        return Capture(id: tap, uid: uuid.uuidString, format: format, source: source)
    }

    private static func deviceStreamSource(objects: [AudioObjectID], outputDeviceUID: String)
        -> MixerTapConfiguration.Source? {
        guard let device = AppVolumeMixer.deviceID(forUID: outputDeviceUID) else { return nil }
        let streams = AppVolumeMixer.outputStreams(device)
        guard streams.count == 1, let stream = streams.first else { return nil }
        var asbd = AudioStreamBasicDescription()
        var startingChannel: UInt32 = 0
        guard AppVolumeMixer.read(stream, kAudioStreamPropertyVirtualFormat, &asbd),
              AppVolumeMixer.read(stream, kAudioStreamPropertyStartingChannel, &startingChannel),
              let format = MixerTapFormat(asbd) else { return nil }
        let devices = objects.map {
            AppVolumeMixer.objectList($0, kAudioProcessPropertyDevices, scope: kAudioObjectPropertyScopeOutput)
        }
        guard MixerTapFormat.usesDeviceStream(processDevices: devices, outputDevice: device,
                                              streamCount: streams.count, startingChannel: startingChannel,
                                              format: format) else { return nil }
        return MixerTapConfiguration.Source(device: device, stream: stream, format: format)
    }

    private static func nominalSampleRate(of deviceID: AudioObjectID) -> Double? {
        var sampleRate: Float64 = 0
        guard AppVolumeMixer.read(deviceID, kAudioDevicePropertyNominalSampleRate, &sampleRate),
              sampleRate.isFinite, sampleRate > 0 else { return nil }
        return sampleRate
    }

    private static func outputFormats(of deviceID: AudioObjectID) -> [AudioObjectID: MixerTapFormat]? {
        let streams = AppVolumeMixer.outputStreams(deviceID)
        guard !streams.isEmpty else { return nil }
        var formats: [AudioObjectID: MixerTapFormat] = [:]
        for stream in streams {
            var asbd = AudioStreamBasicDescription()
            guard AppVolumeMixer.read(stream, kAudioStreamPropertyVirtualFormat, &asbd),
                  let format = MixerTapFormat(asbd, allowNonInterleaved: true) else { return nil }
            formats[stream] = format
        }
        return formats
    }

    func stop() {
        let tapID = self.tapID
        let aggregateID = self.aggregateID
        let ioProc = self.ioProc
        guard tapID != 0 || aggregateID != 0 || ioProc != nil else {
            return
        }

        self.tapID = 0
        self.aggregateID = 0
        self.ioProc = nil
        configuration?.stop()
        configuration = nil
        levelWatch?.stop()
        levelWatch = nil

        // `mutedWhenTapped` only suppresses the original output while the tap
        // is being read. Stop that read before returning so audio is handed
        // back immediately; the cleanup calls after it may wait on a broken
        // HAL path and therefore run away from the main thread.
        if let ioProc, aggregateID != 0 {
            AudioDeviceStop(aggregateID, ioProc)
        }

        MixerEngineTeardown.queue.addOperation {
            if let ioProc, aggregateID != 0 {
                AudioDeviceDestroyIOProcID(aggregateID, ioProc)
            }
            if aggregateID != 0 {
                AudioHardwareDestroyAggregateDevice(aggregateID)
            }
            if tapID != 0 {
                AudioHardwareDestroyProcessTap(tapID)
            }
        }
    }

    deinit { stop() }
}

/// An audio path that taps an application and feeds its audio into AirPlayRouteManager for streaming to AirPlay.
@available(macOS 14.4, *)
private final class AirPlayGainEngine: GainEngine {
    let tappedObjects: [AudioObjectID]
    let outputDeviceUID: String
    let clockDeviceUID: String?
    private let appID: String

    private final class AtomicCycleBox {
        private var bits: Int64 = 0
        var value: UInt64 { UInt64(bitPattern: OSAtomicAdd64Barrier(0, &bits)) }
        func increment() { _ = OSAtomicIncrement64Barrier(&bits) }
    }

    private let gainBox: AtomicFloatBox
    /// Gives back what the tap took from the app's output, as on a device engine.
    private let compensationBox: AtomicFloatBox
    private let cycleBox = AtomicCycleBox()
    var renderCycles: UInt64 { cycleBox.value }
    private var levelWatch: LevelCompensationWatch?

    var gain: Float {
        get { gainBox.value }
        set { gainBox.value = min(max(newValue, 0), Float(AppVolumeMixer.maxVolume)) }
    }

    private var tapID: AudioObjectID = 0
    private var aggregateID: AudioObjectID = 0
    private var ioProc: AudioDeviceIOProcID?
    private let ringBuffer: AudioRingBuffer
    /// This engine's own lane in the AirPlay mix; ended once, by this engine.
    private var registration: AirPlayStreamRegistration?
    /// The ring, retained for the sample-rate listener while it is installed.
    private var rateListenerClient: UnsafeMutableRawPointer?

    init?(appID: String, objects: [AudioObjectID], gain: Float, clockDeviceUID: String,
          routes: AirPlayRouteManager) {
        self.appID = appID
        self.tappedObjects = objects
        self.outputDeviceUID = AirPlayRouteManager.airPlaySentinelUID
        self.clockDeviceUID = clockDeviceUID
        self.gainBox = AtomicFloatBox(gain)
        self.compensationBox = AtomicFloatBox(1)

        guard let uuid = createPrivateAudioTap(.stereoMixdown, processes: objects as [NSNumber], deviceUID: nil,
                                               name: nil, muteBehavior: .mutedWhenTapped, id: &tapID) else {
            return nil
        }
        // Started before the aggregate, so its first read runs while the
        // aggregate is built.
        let compensation = compensationBox
        levelWatch = LevelCompensationWatch.started(objects: objects) { compensation.value = $0 }

        let aggregate: [String: Any] = [
            // A fixed name, listed in MicMuteSupport.ownDeviceNames, so no
            // device list ever offers this private aggregate as an output.
            kAudioAggregateDeviceNameKey: "Vitruvian Atrium AirPlay",
            kAudioAggregateDeviceUIDKey: UUID().uuidString,
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceMainSubDeviceKey: clockDeviceUID,
            kAudioAggregateDeviceSubDeviceListKey: [[kAudioSubDeviceUIDKey: clockDeviceUID]],
            kAudioAggregateDeviceTapListKey: [[
                kAudioSubTapUIDKey: uuid.uuidString,
                kAudioSubTapDriftCompensationKey: true,
            ]],
            kAudioAggregateDeviceTapAutoStartKey: true,
        ]
        guard AudioHardwareCreateAggregateDevice(aggregate as CFDictionary, &aggregateID) == noErr,
              aggregateID != 0 else {
            // Not fully initialized yet, so no deinit follows: clean up here.
            levelWatch?.stop()
            AudioHardwareDestroyProcessTap(tapID)
            return nil
        }

        let tapChannels = Self.tapChannels(of: tapID)
        let sampleRate = Self.nominalSampleRate(of: aggregateID)
        self.ringBuffer = AudioRingBuffer(sampleRate: sampleRate)
        let ring = self.ringBuffer
        let box = self.gainBox
        let ramp = TapLevelRamp()
        let cycles = self.cycleBox

        guard AudioDeviceCreateIOProcIDWithBlock(&ioProc, aggregateID, nil, { now, input, _, output, _ in
            let inputBuffers = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
            let outputBuffers = UnsafeMutableAudioBufferListPointer(output)

            MixerRender.silence(outputBuffers)

            guard let tapIndex = MixerRender.tapBufferIndex(in: inputBuffers, tapChannels: tapChannels),
                  let data = inputBuffers[tapIndex].mData?.assumingMemoryBound(to: Float.self) else {
                return
            }

            let channels = Int(inputBuffers[tapIndex].mNumberChannels)
            let frames = MixerRender.frames(bytes: inputBuffers[tapIndex].mDataByteSize,
                                            channels: inputBuffers[tapIndex].mNumberChannels)
            guard frames > 0 else { return }
            cycles.increment()

            let currentGain = box.value * ramp.next(toward: compensation.value, hostTime: now.pointee.mHostTime)
            if currentGain > 0.0001 {
                // The buffer's own layout: the lone buffer the tap index
                // falls back to may not have the tap's two channels.
                ring.write(frames: data, frameCount: frames, channels: channels, gain: currentGain)
            }
        }) == noErr else {
            // Fully initialized from here, so deinit calls stop() again; one
            // stop() tears down once and leaves nothing for the second.
            ioProc = nil
            stop()
            return nil
        }

        // The rate listener is installed only once there is something to
        // keep current, so the failure paths above have nothing of it to
        // undo. The level watch started before the aggregate and they stop it.
        startWatchingSampleRate()
        levelWatch?.waitForFirstRead()

        guard AudioDeviceStart(aggregateID, ioProc) == noErr,
              let registration = routes.addAudioStream(appID: appID, buffer: ringBuffer) else {
            stop()
            return nil
        }
        self.registration = registration
    }

    func refreshLevelCompensation(immediately: Bool) { levelWatch?.refresh(immediately: immediately) }

    /// Keeps the ring's rate current when the clock device renegotiates it
    /// under the running tap, the same way the device engines follow it for
    /// their limiter. A stale rate would play the app at the wrong speed.
    private func startWatchingSampleRate() {
        var address = TapGainEngine.nominalSampleRateAddress()
        let client = Unmanaged.passRetained(ringBuffer).toOpaque()
        guard AudioObjectAddPropertyListener(aggregateID, &address,
                                             Self.sampleRateListener, client) == noErr else {
            Unmanaged<AudioRingBuffer>.fromOpaque(client).release()
            return
        }
        rateListenerClient = client
    }

    private static let sampleRateListener: AudioObjectPropertyListenerProc = { deviceID, _, _, client in
        guard let client else { return noErr }
        let ring = Unmanaged<AudioRingBuffer>.fromOpaque(client).takeUnretainedValue()
        TapGainEngine.rateQueue.async {
            ring.sampleRate = nominalSampleRate(of: deviceID)
        }
        return noErr
    }

    func stop() {
        registration?.end()
        registration = nil
        let aggregate = aggregateID
        let tap = tapID
        let proc = ioProc
        let listenerClient = rateListenerClient
        self.aggregateID = 0
        self.tapID = 0
        self.ioProc = nil
        rateListenerClient = nil
        levelWatch?.stop()
        levelWatch = nil

        if let proc, aggregate != 0 {
            AudioDeviceStop(aggregate, proc)
        }

        // The same bounded queue as the device engines: a teardown parked in a
        // wedged HAL must not take the shared thread pool with it (issue #971).
        MixerEngineTeardown.queue.addOperation {
            if let listenerClient {
                var mayRelease = aggregate == 0
                if aggregate != 0 {
                    var address = TapGainEngine.nominalSampleRateAddress()
                    mayRelease = AudioObjectRemovePropertyListener(
                        aggregate, &address, Self.sampleRateListener, listenerClient) == noErr
                }
                // A late callback is safer than reading a released ring.
                if mayRelease {
                    Unmanaged<AudioRingBuffer>.fromOpaque(listenerClient).release()
                }
            }
            if let proc, aggregate != 0 {
                AudioDeviceDestroyIOProcID(aggregate, proc)
            }
            if aggregate != 0 {
                AudioHardwareDestroyAggregateDevice(aggregate)
            }
            if tap != 0 {
                AudioHardwareDestroyProcessTap(tap)
            }
        }
    }

    deinit { stop() }

    private static func tapChannels(of tapID: AudioObjectID) -> Int {
        var format = AudioStreamBasicDescription()
        guard AppVolumeMixer.read(tapID, kAudioTapPropertyFormat, &format),
              format.mChannelsPerFrame > 0 else { return 2 }
        return Int(format.mChannelsPerFrame)
    }

    private static func nominalSampleRate(of deviceID: AudioObjectID) -> Double {
        var rate: Double = 44_100
        _ = AppVolumeMixer.read(deviceID, kAudioDevicePropertyNominalSampleRate, &rate)
        return rate > 0 ? rate : 44_100
    }
}
