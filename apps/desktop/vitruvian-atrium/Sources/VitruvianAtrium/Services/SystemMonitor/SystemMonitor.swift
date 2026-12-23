// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Combine
import Darwin
import Foundation
import IOKit
import IOKit.ps
import VitruvianAtriumCore
import VitruvianAtriumDesign

/// Memory pressure as reported by the kernel, mapped to the traffic-light
/// indicator shown in the panel.
package enum MemoryPressure {
    case normal, warning, critical, unknown

    package init(kernelLevel: Int32) {
        switch kernelLevel {
        case 1: self = .normal
        case 2: self = .warning
        case 4: self = .critical
        default: self = .unknown
        }
    }
}

/// One refresh tick of the system monitor. Optionals stay nil when a reading
/// is unavailable on the current hardware, and the UI hides those rows.
package struct SystemSnapshot {
    package var cpuTemperature: Double?
    /// When the CPU sensor behind `cpuTemperature` was last read, on the
    /// system uptime clock. The value is carried between reads, so anything
    /// judging how long the CPU has been hot has to tell repeats apart from
    /// fresh readings.
    package var cpuTemperatureReadAt: TimeInterval?
    package var gpuTemperature: Double?
    package var batteryTemperature: Double?
    /// The uptime timestamp of the last real battery sensor read. Cached values
    /// keep their original timestamp so they cannot age into a sustained alert.
    package var batteryTemperatureReadAt: TimeInterval?
    package var cpuUsage: Double?          // 0...1
    /// When `cpuUsage` was last really read, on the system uptime clock; the
    /// value is carried over failed reads, and the hot CPU alert has to tell
    /// those repeats apart from fresh readings.
    package var cpuUsageReadAt: TimeInterval?
    package var cpuCoreUsage: [Double?] = [] // 0...1 per logical core, only while the menu panel shows the CPU row
    package var gpuUsage: Double?          // 0...1
    package var memoryUsed: UInt64?
    package var memoryAppUsed: UInt64?
    package var memoryTotal: UInt64?
    package var memoryCompressed: UInt64?
    package var memoryCached: UInt64?
    package var memorySwapUsed: UInt64?
    package var memoryPressure: MemoryPressure = .unknown
    package var fanSpeeds: [Double] = []

    // Network
    package var netDownBytesPerSec: Double?
    package var netUpBytesPerSec: Double?
    package var netTotalDown: UInt64?      // since the app started watching
    package var netTotalUp: UInt64?

    // Power
    package var power: PowerReading?
    package var peripheralBatteries: [PeripheralBatteryDevice] = []
    package var peripheralBatterySample = PeripheralBatterySample()

    // Disk
    package var disk: DiskReading?

    // Connected USB Devices
    package var connectedDevices: [ConnectedUSBDevice] = []

    // History (oldest → newest) for the graphs
    package var cpuHistory: [Double] = []          // 0...1
    package var gpuHistory: [Double] = []          // 0...1
    package var memoryHistory: [Double] = []       // 0...1
    package var memoryAppHistory: [Double] = []    // 0...1
    package var netDownHistory: [Double] = []      // bytes/sec
    package var netUpHistory: [Double] = []        // bytes/sec
    package var diskReadHistory: [Double] = []     // bytes/sec
    package var diskWriteHistory: [Double] = []    // bytes/sec
    package var systemPowerHistory: [Double] = []  // watts
    package var batteryHistory: [Double] = []      // 0...1 charge level

    // Spelled out because a memberwise initializer never leaves its module.
    package init(cpuTemperature: Double? = nil, cpuTemperatureReadAt: TimeInterval? = nil, gpuTemperature: Double? = nil, batteryTemperature: Double? = nil, batteryTemperatureReadAt: TimeInterval? = nil, cpuUsage: Double? = nil, cpuUsageReadAt: TimeInterval? = nil, cpuCoreUsage: [Double?] = [], gpuUsage: Double? = nil, memoryUsed: UInt64? = nil, memoryAppUsed: UInt64? = nil, memoryTotal: UInt64? = nil, memoryCompressed: UInt64? = nil, memoryCached: UInt64? = nil, memorySwapUsed: UInt64? = nil, memoryPressure: MemoryPressure = .unknown, fanSpeeds: [Double] = [], netDownBytesPerSec: Double? = nil, netUpBytesPerSec: Double? = nil, netTotalDown: UInt64? = nil, netTotalUp: UInt64? = nil, power: PowerReading? = nil, peripheralBatteries: [PeripheralBatteryDevice] = [], peripheralBatterySample: PeripheralBatterySample = PeripheralBatterySample(), disk: DiskReading? = nil, connectedDevices: [ConnectedUSBDevice] = [], cpuHistory: [Double] = [], gpuHistory: [Double] = [], memoryHistory: [Double] = [], memoryAppHistory: [Double] = [], netDownHistory: [Double] = [], netUpHistory: [Double] = [], diskReadHistory: [Double] = [], diskWriteHistory: [Double] = [], systemPowerHistory: [Double] = [], batteryHistory: [Double] = []) {
        self.cpuTemperature = cpuTemperature
        self.cpuTemperatureReadAt = cpuTemperatureReadAt
        self.gpuTemperature = gpuTemperature
        self.batteryTemperature = batteryTemperature
        self.batteryTemperatureReadAt = batteryTemperatureReadAt
        self.cpuUsage = cpuUsage
        self.cpuUsageReadAt = cpuUsageReadAt
        self.cpuCoreUsage = cpuCoreUsage
        self.gpuUsage = gpuUsage
        self.memoryUsed = memoryUsed
        self.memoryAppUsed = memoryAppUsed
        self.memoryTotal = memoryTotal
        self.memoryCompressed = memoryCompressed
        self.memoryCached = memoryCached
        self.memorySwapUsed = memorySwapUsed
        self.memoryPressure = memoryPressure
        self.fanSpeeds = fanSpeeds
        self.netDownBytesPerSec = netDownBytesPerSec
        self.netUpBytesPerSec = netUpBytesPerSec
        self.netTotalDown = netTotalDown
        self.netTotalUp = netTotalUp
        self.power = power
        self.peripheralBatteries = peripheralBatteries
        self.peripheralBatterySample = peripheralBatterySample
        self.disk = disk
        self.connectedDevices = connectedDevices
        self.cpuHistory = cpuHistory
        self.gpuHistory = gpuHistory
        self.memoryHistory = memoryHistory
        self.memoryAppHistory = memoryAppHistory
        self.netDownHistory = netDownHistory
        self.netUpHistory = netUpHistory
        self.diskReadHistory = diskReadHistory
        self.diskWriteHistory = diskWriteHistory
        self.systemPowerHistory = systemPowerHistory
        self.batteryHistory = batteryHistory
    }
}

/// What parts of the menu panel are actually visible right now. The popover can
/// be open on Keep Awake, Utilities or Controls; in those states the monitor
/// should not wake the heavier samplers just because the user clicked the icon.
package struct SystemMonitorPanelNeeds: Equatable {
    package var system = false
    package var network = false
    package var disk = false
    package var power = false
    /// The Power card itself, which lists peripheral batteries unless its
    /// row is hidden. The Power and Battery time detail sets `power` alone.
    package var powerCard = false
    package var cpu = false
    package var gpu = false
    package var memory = false
    package var battery = false
    package var peripheralBattery = false
    package var cpuTemperature = false
    package var gpuTemperature = false
    package var batteryTemperature = false
    package var fanSpeed = false
    package var connectedDevices = false

    package func merging(_ other: Self) -> Self {
        Self(system: system || other.system,
             network: network || other.network,
             disk: disk || other.disk,
             power: power || other.power,
             powerCard: powerCard || other.powerCard,
             cpu: cpu || other.cpu,
             gpu: gpu || other.gpu,
             memory: memory || other.memory,
             battery: battery || other.battery,
             peripheralBattery: peripheralBattery || other.peripheralBattery,
             cpuTemperature: cpuTemperature || other.cpuTemperature,
             gpuTemperature: gpuTemperature || other.gpuTemperature,
             batteryTemperature: batteryTemperature || other.batteryTemperature,
             fanSpeed: fanSpeed || other.fanSpeed,
             connectedDevices: connectedDevices || other.connectedDevices)
    }

    package static let none = SystemMonitorPanelNeeds()

    package var any: Bool {
        system || network || disk || power || powerCard || cpu || gpu || memory || battery ||
            peripheralBattery || cpuTemperature || gpuTemperature || batteryTemperature || fanSpeed ||
            connectedDevices
    }

    // Spelled out because a memberwise initializer never leaves its module.
    package init(system: Bool = false, network: Bool = false, disk: Bool = false, power: Bool = false, powerCard: Bool = false, cpu: Bool = false, gpu: Bool = false, memory: Bool = false, battery: Bool = false, peripheralBattery: Bool = false, cpuTemperature: Bool = false, gpuTemperature: Bool = false, batteryTemperature: Bool = false, fanSpeed: Bool = false, connectedDevices: Bool = false) {
        self.system = system
        self.network = network
        self.disk = disk
        self.power = power
        self.powerCard = powerCard
        self.cpu = cpu
        self.gpu = gpu
        self.memory = memory
        self.battery = battery
        self.peripheralBattery = peripheralBattery
        self.cpuTemperature = cpuTemperature
        self.gpuTemperature = gpuTemperature
        self.batteryTemperature = batteryTemperature
        self.fanSpeed = fanSpeed
        self.connectedDevices = connectedDevices
    }
}

/// Reads temperatures (SMC), CPU/GPU usage, memory, network and power on a
/// background queue. Runs while the panel is visible (full readings) and/or
/// while a menu bar metric is enabled (only the readings that metric needs).
/// When nothing needs it, the timer stops — zero idle cost.
@MainActor
package final class SystemMonitor: ObservableObject {
    package static let shared = SystemMonitor()

    @Published package private(set) var snapshot = SystemSnapshot()

    private let queue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.system-monitor", qos: .utility)
    private var timer: Timer?
    private var intervalSeconds = 2
    private var panelClients = 0
    private var menuPanelNeeds: SystemMonitorPanelNeeds = .none
    private var notchVisible = false
    private var notchDetailNeeds: SystemMonitorPanelNeeds = .none
    private var notchAccessoryMonitoring = false
    private var menuBarActive = false
    private var alertsActive = false
    private let sessionTracker = NotchSessionTracker()
    private var sessionState = NotchSessionState()
    private var refreshInFlight = false
    private var pendingRefresh = false
    private var pendingRefreshSuppressesGPU = false
    private var pendingRefreshForcing: Set<MonitorSamplingKind> = []
    private var suppressGPUReadsUntil: TimeInterval = 0

    // SMC sensors. These, the samplers, the readings and the histories
    // belong to `queue` (the histories are filled in once, in init).
    nonisolated(unsafe) private var smc: SMCClient?
    nonisolated(unsafe) private var smcTried = false
    nonisolated(unsafe) private var cpuKeys: [SMCClient.Key] = []
    /// The platform's known CPU core sensors (what the displayed value is
    /// actually computed from) and everything else, split once at discovery:
    /// each SMC read is a kernel call, so the per-tick read sticks to the
    /// core set and only sweeps the rest when the core set goes silent.
    nonisolated(unsafe) private var preferredCPUKeys: [SMCClient.Key] = []
    nonisolated(unsafe) private var fallbackCPUKeys: [SMCClient.Key] = []
    nonisolated(unsafe) private var gpuKeys: [SMCClient.Key] = []
    nonisolated(unsafe) private var batteryKeys: [SMCClient.Key] = []
    nonisolated(unsafe) private var fanKeys: [SMCClient.Key] = []
    nonisolated(unsafe) private var tempKeysPrepared = false
    nonisolated(unsafe) private var fanKeysPrepared = false
    nonisolated(unsafe) private var cpuTemperaturePlatform: CPUTemperaturePlatform = .generic

    // Samplers
    nonisolated(unsafe) private let networkSampler = NetworkSampler()
    nonisolated(unsafe) private let diskSampler = DiskSampler()
    nonisolated(unsafe) private let cpuCoreSampler = CPUCoreSampler()
    nonisolated(unsafe) private let peripheralBatterySampler = PeripheralBatterySampler()
    nonisolated(unsafe) private var powerSampler: PowerSampler?
    nonisolated(unsafe) private let usbSampler = USBDeviceSampler()

    // Running state
    nonisolated(unsafe) private var previousCPUTicks: (busy: UInt64, total: UInt64, time: TimeInterval)?
    private var tickCount = 0
    /// Timer cadence in base ticks (GCD of the needed strides); 1 = every tick.
    private var scheduledWakeTicks = 1
    /// The plan the cadence was last derived from. Activation setters early
    /// return while their flag is unchanged, but a metric or alert toggle can
    /// still change the plan underneath a slow cadence — the comparison is
    /// what triggers the immediate resample instead of a wait of up to 60 s.
    private var lastSyncedPlan: SamplingPlan?
    nonisolated(unsafe) private var lastCPUUsage: Double?
    nonisolated(unsafe) private var lastCPUUsageReadAt: TimeInterval?
    nonisolated(unsafe) private var missedCPUUsageSamples = 0
    nonisolated(unsafe) private var lastGPUUsage: Double?
    nonisolated(unsafe) private var missedGPUUsageSamples = 0
    nonisolated(unsafe) private var memoryCache: CachedMemoryReading?
    nonisolated(unsafe) private var cpuTemperatureCache: CachedSensorReading?
    nonisolated(unsafe) private var gpuTemperatureCache: CachedSensorReading?
    nonisolated(unsafe) private var batteryTemperatureCache: CachedSensorReading?
    nonisolated(unsafe) private var lastFanSpeeds: [Double] = []
    nonisolated(unsafe) private var missedFanSpeedSamples = 0
    nonisolated(unsafe) private var lastDiskReading: DiskReading?
    nonisolated(unsafe) private var lastPowerReading: PowerReading?
    nonisolated(unsafe) private var lastPeripheralBatterySample = PeripheralBatterySample()
    /// Peripheral batteries sample on a 15 s stride even in the foreground.
    /// When a surface starts them, or a Bluetooth refresh lands, the next
    /// refresh reads them at once instead of showing devices from the last
    /// time they were on until the stride comes round. Main thread only.
    nonisolated(unsafe) private var peripheralSamplingEnabled = false
    nonisolated(unsafe) private var peripheralSampleDue = false
    nonisolated(unsafe) private var lastConnectedDevices: [ConnectedUSBDevice] = []
    private var lastPublishedPlan: SamplingPlan?
    private var lastPublishedForeground: Bool?

    // History
    private let historyCapacity = 120
    nonisolated(unsafe) private var cpuHistory: MetricHistory
    nonisolated(unsafe) private var gpuHistory: MetricHistory
    nonisolated(unsafe) private var memoryHistory: MetricHistory
    nonisolated(unsafe) private var memoryAppHistory: MetricHistory
    nonisolated(unsafe) private var netDownHistory: MetricHistory
    nonisolated(unsafe) private var netUpHistory: MetricHistory
    nonisolated(unsafe) private var diskReadHistory: MetricHistory
    nonisolated(unsafe) private var diskWriteHistory: MetricHistory
    nonisolated(unsafe) private var powerHistory: MetricHistory
    nonisolated(unsafe) private var batteryHistory: MetricHistory
    /// Set once, from init; the deinit reads it.
    nonisolated(unsafe) private var powerSourceRunLoopSource: CFRunLoopSource?

    private init() {
        cpuHistory = MetricHistory(capacity: historyCapacity)
        gpuHistory = MetricHistory(capacity: historyCapacity)
        memoryHistory = MetricHistory(capacity: historyCapacity)
        memoryAppHistory = MetricHistory(capacity: historyCapacity)
        netDownHistory = MetricHistory(capacity: historyCapacity)
        netUpHistory = MetricHistory(capacity: historyCapacity)
        diskReadHistory = MetricHistory(capacity: historyCapacity)
        diskWriteHistory = MetricHistory(capacity: historyCapacity)
        powerHistory = MetricHistory(capacity: historyCapacity)
        batteryHistory = MetricHistory(capacity: historyCapacity)
        if PowerSampler.hasInternalBattery {
            installPowerSourceObserver()
        }
        peripheralBatterySampler.onBluetoothRefresh = { @Sendable [weak self] in
            Task { @MainActor in
                guard let self, self.peripheralSamplingEnabled else { return }
                self.peripheralSampleDue = true
                self.refresh(suppressImmediateGPU: true)
            }
        }
        sessionTracker.start { [weak self] change in
            MainActor.assumeIsolated {
                guard let self else { return }
                let wasPaused = self.sessionPaused
                change(&self.sessionState)
                let isPaused = self.sessionPaused
                guard wasPaused != isPaused else { return }
                if isPaused {
                    self.stopTimerIfIdle()
                } else if self.shouldSample() {
                    self.ensureTimer()
                    self.refresh(suppressImmediateGPU: true)
                }
            }
        }
    }

    deinit {
        if let powerSourceRunLoopSource {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), powerSourceRunLoopSource, .defaultMode)
        }
    }

    // MARK: - Lifecycle

    /// The same system notification used by the reference battery monitor.
    /// It removes the normal background sampling delay after unplugging,
    /// charging changes or a newly calculated time-to-empty value.
    private func installPowerSourceObserver() {
        let context = UnsafeMutableRawPointer(Unmanaged.passUnretained(self).toOpaque())
        powerSourceRunLoopSource = IOPSNotificationCreateRunLoopSource({ context in
            guard let context else { return }
            let monitor = Unmanaged<SystemMonitor>.fromOpaque(context).takeUnretainedValue()
            DispatchQueue.main.async {
                guard monitor.shouldRun,
                      monitor.currentPlan(defaults: .standard).needPower else { return }
                monitor.refresh(forcing: [.power, .powerDraw])
            }
        }, context)?.takeRetainedValue()
        if let powerSourceRunLoopSource {
            CFRunLoopAddSource(CFRunLoopGetMain(), powerSourceRunLoopSource, .defaultMode)
        }
    }

    /// Independent from the menu panel, so either surface can close without
    /// taking the other surface’s readings away.
    package func setNotchDetailNeeds(_ needs: SystemMonitorPanelNeeds) {
        runOnMain { [weak self] in
            guard let self, self.notchDetailNeeds != needs else { return }
            self.notchDetailNeeds = needs
            self.stopTimerIfIdle()
            self.ensureTimer()
            if needs.any { self.refresh(suppressImmediateGPU: true); self.scheduleDeferredGPURefreshIfNeeded() }
        }
    }

    /// This background consumer only requests accessory batteries. It does
    /// not make CPU, graphics, temperature or disk sampling foreground work.
    package func setNotchAccessoryMonitoring(_ enabled: Bool) {
        runOnMain { [weak self] in
            guard let self, self.notchAccessoryMonitoring != enabled else { return }
            self.notchAccessoryMonitoring = enabled
            self.stopTimerIfIdle()
            self.ensureTimer()
            if enabled { self.refresh(suppressImmediateGPU: true) }
        }
    }

    /// Triggers an immediate peripheral battery refresh (including a fresh
    /// Bluetooth sweep) when an accessory connects or disconnects.
    package func refreshPeripheralBatteriesNow() {
        runOnMain { [weak self] in
            guard let self, self.shouldRun,
                  self.currentPlan(defaults: .standard).needPeripheralBattery else { return }
            self.peripheralBatterySampler.invalidateBluetoothCache()
            self.peripheralSampleDue = true
            self.refresh(suppressImmediateGPU: true)
        }
    }

    package func setNotchVisible(_ visible: Bool) {
        runOnMain { [weak self] in
            guard let self, self.notchVisible != visible else { return }
            self.notchVisible = visible
            if visible {
                self.ensureTimer()
                self.refresh(suppressImmediateGPU: true)
                self.scheduleDeferredGPURefreshIfNeeded()
            } else {
                self.stopTimerIfIdle()
                // Foreground cadence can change even when another consumer
                // still needs exactly the same metric families.
                self.ensureTimer()
            }
        }
    }

    /// A full monitor surface became visible.
    package func panelDidAppear() {
        runOnMain { [weak self] in
            guard let self else { return }
            panelClients += 1
            ensureTimer()
            refresh(suppressImmediateGPU: true)
            scheduleDeferredGPURefreshIfNeeded()
        }
    }

    /// A full monitor surface closed: keep going only if the menu panel or menu
    /// bar metrics still need readings.
    package func panelDidDisappear() {
        runOnMain { [weak self] in
            guard let self else { return }
            panelClients = max(0, panelClients - 1)
            stopTimerIfIdle()
        }
    }

    /// The menu popover reports exactly which monitor sections are on screen.
    /// This avoids paying for GPU, network or power reads while the panel is open
    /// on another section.
    package func setMenuPanelNeeds(_ needs: SystemMonitorPanelNeeds) {
        runOnMain { [weak self] in
            guard let self else { return }
            if needs == menuPanelNeeds {
                if shouldRun {
                    ensureTimer()
                } else {
                    stopTimerIfIdle()
                }
                return
            }
            let defaults = UserDefaults.standard
            let previousNeeds = menuPanelNeeds
            let neededGPUBefore = currentPlan(defaults: defaults).needGPUUsage
            menuPanelNeeds = needs
            let needsGPUAfter = currentPlan(defaults: defaults).needGPUUsage
            if shouldRun {
                ensureTimer()
                let panelGPUBecameVisible = needs.system
                    && !previousNeeds.system
                    && defaults[Preferences.monitorSysGPU]
                let suppressImmediateGPU = needsGPUAfter && (!neededGPUBefore || panelGPUBecameVisible)
                refresh(suppressImmediateGPU: suppressImmediateGPU)
                if suppressImmediateGPU {
                    scheduleDeferredGPURefreshIfNeeded()
                }
            } else {
                stopTimerIfIdle()
            }
        }
    }

    /// The menu popover animation can briefly raise compositor GPU usage. When
    /// GPU is pinned to the menu bar, keep the previous value through that short
    /// window instead of sampling the animation itself.
    package func suppressGPUReadsForTransientUI(duration: TimeInterval = 0.9) {
        runOnMain { [weak self] in
            guard let self else { return }
            let until = ProcessInfo.processInfo.systemUptime + max(0.1, duration)
            suppressGPUReadsUntil = max(suppressGPUReadsUntil, until)
            if shouldSample(), currentPlan(defaults: .standard).needGPUUsage {
                scheduleDeferredGPURefreshIfNeeded()
            }
        }
    }

    /// Toggles continuous light sampling for the menu bar metrics.
    package func setMenuBarActive(_ active: Bool) {
        runOnMain { [weak self] in
            guard let self else { return }
            guard active != menuBarActive else {
                if active { resyncIfPlanChanged() }
                return
            }
            menuBarActive = active
            if active {
                ensureTimer()
                refresh()
            } else {
                stopTimerIfIdle()
            }
        }
    }

    /// Optional alert rules can keep only the necessary samplers alive even when
    /// no monitor UI is visible and no metric is pinned to the menu bar.
    package func setAlertsActive(_ active: Bool) {
        runOnMain { [weak self] in
            guard let self else { return }
            guard active != alertsActive else {
                if active { resyncIfPlanChanged() }
                return
            }
            alertsActive = active
            if active {
                ensureTimer()
                refresh()
            } else {
                stopTimerIfIdle()
            }
        }
    }

    /// A settings change can swap which metrics are needed without flipping
    /// any activation flag. On a slow wake cadence the newly pinned metric
    /// would sit on its placeholder until the next wake (up to 60 s), so a
    /// changed plan resamples right away.
    private func resyncIfPlanChanged() {
        syncPeripheralBatterySampling()
        guard shouldSample() else { return }
        let plan = currentPlan(defaults: .standard)
        guard plan != lastSyncedPlan else { return }
        syncTimerCadence(plan: plan)
        refresh()
    }

    /// The hub switching a metric on or off changes the plan without touching
    /// any activation flag; resample right away like any settings change.
    package func planDidChange() {
        runOnMain { [weak self] in self?.resyncIfPlanChanged() }
    }

    /// Changes the sampling cadence (seconds). Restarts a running timer.
    package func setInterval(seconds: Int) {
        runOnMain { [weak self] in
            guard let self else { return }
            let clamped = max(1, seconds)
            guard clamped != intervalSeconds else { return }
            intervalSeconds = clamped
            // Strides are derived from the interval, so the wake cadence must
            // resync before the timer is rebuilt on the new base interval.
            syncTimerCadence(plan: currentPlan(defaults: .standard))
            if timer != nil { restartTimer() }
        }
    }

    private func runOnMain(_ work: @escaping () -> Void) {
        if Thread.isMainThread {
            work()
        } else {
            DispatchQueue.main.async { work() }
        }
    }

    private func scheduleDeferredGPURefreshIfNeeded() {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.9) { [weak self] in
            guard let self,
                  self.shouldRun,
                  self.currentPlan(defaults: .standard).needGPUUsage else { return }
            self.refresh()
        }
    }

    /// True while at least one full monitor surface (Settings or onboarding) is
    /// on screen. A depth count, not a bool, so overlapping appear/disappear from
    /// independent surfaces cannot desync.
    private var fullMonitorVisible: Bool { panelClients > 0 }

    /// Background monitor sampling pauses while no UI can be seen (display asleep,
    /// screen locked, console inactive, or Mac sleeping). When alert rules are
    /// active, sampling continues through display sleep/lock and only pauses on
    /// full system sleep.
    package static func shouldPauseForSession(_ state: NotchSessionState, alertsActive: Bool) -> Bool {
        alertsActive ? state.sleeping : !state.canPresent
    }

    private var sessionPaused: Bool { Self.shouldPauseForSession(sessionState, alertsActive: alertsActive) }

    private var shouldRun: Bool {
        !sessionPaused && (fullMonitorVisible || menuPanelNeeds.any || notchDetailNeeds.any || notchVisible || notchAccessoryMonitoring || menuBarActive || alertsActive)
    }

    private func shouldSample(defaults: UserDefaults = .standard) -> Bool {
        shouldRun && currentPlan(defaults: defaults).any
    }

    private struct SamplingPlan: Equatable {
        var needCPU = false
        var needCPUCores = false
        var needMemory = false
        var needNetwork = false
        var needDisk = false
        var needPower = false
        var needPowerDraw = false
        var needPeripheralBattery = false
        var needGPUUsage = false
        var needGPUUsageMenuBar = false
        var needCPUTemperature = false
        var needGPUTemperature = false
        var needBatteryTemperature = false
        var needChipTemperatureMenuBar = false
        var needFanSpeed = false
        var needFanSpeedMenuBar = false
        var needConnectedDevices = false

        var needSMC: Bool { needPower || needTemperature || needFanSpeed }

        /// The power reading keeps the chosen interval while its watts are in
        /// the menu bar; battery charge and time alone stay on the slow stride.
        var powerKind: MonitorSamplingKind { needPowerDraw ? .powerDraw : .power }

        /// GPU usage, chip temperatures and fan speed pinned to the menu bar
        /// keep the chosen interval too; read only for alerts or the battery
        /// temperature they stay on their slow background strides.
        var gpuUsageKind: MonitorSamplingKind { needGPUUsageMenuBar ? .gpuUsageMenuBar : .gpuUsage }
        var temperatureKind: MonitorSamplingKind {
            needChipTemperatureMenuBar ? .temperatureMenuBar : .temperature
        }
        var fanSpeedKind: MonitorSamplingKind { needFanSpeedMenuBar ? .fanSpeedMenuBar : .fanSpeed }

        var needTemperature: Bool {
            needCPUTemperature || needGPUTemperature || needBatteryTemperature
        }

        var any: Bool {
            needCPU || needMemory || needNetwork || needDisk || needPower ||
                needPeripheralBattery || needGPUUsage || needTemperature || needFanSpeed || needConnectedDevices
        }
    }

    private struct CachedMemoryReading {
        var used: UInt64
        var appUsed: UInt64
        var total: UInt64
        var compressed: UInt64
        var cached: UInt64
        var swapUsed: UInt64?
        var pressure: MemoryPressure
        var updatedAt: TimeInterval
        var missedSamples: Int
    }

    /// Whether connected devices are read. The island preview in Settings
    /// shows the device card too; the panel's System card reads USB only for
    /// its device row's count; the device list and the island's System page
    /// read it whatever that row's toggle says. An uninstalled feature is
    /// never read. `panelNeeds` is the panel's and the island's needs merged.
    package static func readsConnectedDevices(fullMonitorVisible: Bool, panelNeeds: SystemMonitorPanelNeeds,
                                              defaults: UserDefaults) -> Bool {
        defaults.bool(forKey: AppFeature.connectedDevices.availabilityKey)
            && (fullMonitorVisible
                || (panelNeeds.system && defaults[Preferences.monitorSysConnectedDevices])
                || panelNeeds.connectedDevices
                || defaults[Preferences.menuBarConnectedDevices])
    }

    /// Whether every core is read for the panel's per-core bars: only while a
    /// panel or the island shows the System card's CPU row with the bars on,
    /// and the CPU monitor is installed. A CPU shown in the menu bar or
    /// watched by an alert never reads every core.
    package static func readsCPUCores(panelNeeds: SystemMonitorPanelNeeds, defaults: UserDefaults) -> Bool {
        defaults.bool(forKey: AppFeature.monitorCPU.availabilityKey)
            && panelNeeds.system
            && defaults[Preferences.monitorSysCPU]
            && defaults[Preferences.monitorSysCPUCores]
    }

    /// Whether peripheral batteries are read: for the Battery detail's device
    /// list, the island's accessory monitoring, the Power card's peripheral
    /// row while it is on, or the menu bar item. The Power and Battery time
    /// detail and the Settings preview show no peripheral and never read one,
    /// and an uninstalled Power monitor reads none.
    package static func readsPeripheralBatteries(panelNeeds: SystemMonitorPanelNeeds,
                                                 notchAccessoryMonitoring: Bool,
                                                 defaults: UserDefaults) -> Bool {
        defaults.bool(forKey: AppFeature.monitorPower.availabilityKey)
            && (panelNeeds.peripheralBattery || notchAccessoryMonitoring
                || (panelNeeds.powerCard && defaults[Preferences.monitorPwrPeripherals])
                || defaults[Preferences.menuBarPeripheralBattery])
    }

    private func currentPlan(defaults: UserDefaults) -> SamplingPlan {
        let menuPanelNeeds = self.menuPanelNeeds.merging(notchDetailNeeds)
        var plan = SamplingPlan()
        let hasInternalBattery = PowerSampler.hasInternalBattery
        let panelNeedsSystem = fullMonitorVisible || menuPanelNeeds.system
        let panelNeedsNetwork = fullMonitorVisible || menuPanelNeeds.network || notchVisible
        let panelNeedsDisk = fullMonitorVisible || menuPanelNeeds.disk
        let panelNeedsPower = fullMonitorVisible || menuPanelNeeds.power || notchVisible

        let panelCPU = (panelNeedsSystem && defaults[Preferences.monitorSysCPU]) || menuPanelNeeds.cpu || notchVisible
        let panelGPU = (panelNeedsSystem && defaults[Preferences.monitorSysGPU]) || menuPanelNeeds.gpu || notchVisible
        let panelMemory = (panelNeedsSystem && defaults[Preferences.monitorSysMemory]) || menuPanelNeeds.memory || notchVisible
        let panelBattery = hasInternalBattery
            && ((panelNeedsPower && defaults[Preferences.monitorSysBattery]) || menuPanelNeeds.battery)
        let panelTemps = panelNeedsSystem && defaults[Preferences.monitorSysTemps]
        let alertCPU = defaults[Preferences.monitorAlertCPU]
        let alertCPUTemperature = defaults[Preferences.monitorAlertCPUTemperature]
        let alertBatteryTemperature = hasInternalBattery
            && defaults[Preferences.monitorAlertBatteryTemperature]
        let alertMemory = defaults[Preferences.monitorAlertMemory]
        let alertDisk = defaults[Preferences.monitorAlertDisk]
        let alertBattery = hasInternalBattery && defaults[Preferences.monitorAlertBattery]

        plan.needCPU = panelCPU || defaults[Preferences.menuBarCPU] || alertCPU
        // Per-core bars live under the panel's CPU row only: a CPU shown in the
        // menu bar or watched by an alert never reads every core.
        plan.needCPUCores = Self.readsCPUCores(panelNeeds: menuPanelNeeds, defaults: defaults)
        plan.needMemory = panelMemory || defaults[Preferences.menuBarMemory] || alertMemory
        plan.needNetwork = panelNeedsNetwork || defaults[Preferences.menuBarNetwork]
        plan.needDisk = panelNeedsDisk
            || defaults[Preferences.menuBarDiskUsage]
            || defaults[Preferences.menuBarDiskActivity]
            || alertDisk
        plan.needPower = panelNeedsPower || panelBattery
            || defaults[Preferences.menuBarPower]
            || (hasInternalBattery && defaults[Preferences.menuBarBattery])
            || (hasInternalBattery && defaults[Preferences.menuBarBatteryTime])
            || alertBattery
        plan.needPowerDraw = defaults[Preferences.menuBarPower]
        plan.needPeripheralBattery = Self.readsPeripheralBatteries(
            panelNeeds: menuPanelNeeds, notchAccessoryMonitoring: notchAccessoryMonitoring, defaults: defaults)
        plan.needGPUUsage = panelGPU || defaults[Preferences.menuBarGPU]
        plan.needGPUUsageMenuBar = defaults[Preferences.menuBarGPU]
        plan.needCPUTemperature = panelTemps || menuPanelNeeds.cpuTemperature ||
            defaults[Preferences.menuBarCPUTemperature] || alertCPUTemperature
        plan.needGPUTemperature = panelTemps || menuPanelNeeds.gpuTemperature ||
            defaults[Preferences.menuBarGPUTemperature]
        plan.needBatteryTemperature = hasInternalBattery && (
            (panelNeedsPower && defaults[Preferences.monitorPwrTemperature])
                || menuPanelNeeds.batteryTemperature
                || defaults[Preferences.menuBarBatteryTemperature] || alertBatteryTemperature)
        if defaults.bool(forKey: AppFeature.fanControl.availabilityKey),
           Self.fanTelemetryAvailable {
            plan.needFanSpeed = fullMonitorVisible || menuPanelNeeds.fanSpeed
                || defaults[Preferences.menuBarFanSpeed]
            plan.needFanSpeedMenuBar = defaults[Preferences.menuBarFanSpeed]
        }
        plan.needConnectedDevices = Self.readsConnectedDevices(
            fullMonitorVisible: fullMonitorVisible, panelNeeds: menuPanelNeeds, defaults: defaults)

        // The hub gates whole metric families: an unavailable metric never
        // samples, no matter what is pinned, shown or alerting.
        func available(_ feature: AppFeature) -> Bool {
            defaults.bool(forKey: feature.availabilityKey)
        }
        if !available(.monitorCPU) {
            plan.needCPU = false
            plan.needCPUCores = false
            plan.needCPUTemperature = false
        }
        if !available(.monitorGPU) {
            plan.needGPUUsage = false
            plan.needGPUUsageMenuBar = false
            plan.needGPUTemperature = false
        }
        // A pinned chip temperature only counts while that chip's metric
        // family is still available.
        plan.needChipTemperatureMenuBar =
            (available(.monitorCPU) && defaults[Preferences.menuBarCPUTemperature])
            || (available(.monitorGPU) && defaults[Preferences.menuBarGPUTemperature])
        if !available(.monitorMemory) { plan.needMemory = false }
        if !available(.monitorNetwork) { plan.needNetwork = false }
        if !available(.monitorDisk) { plan.needDisk = false }
        if !available(.monitorPower) {
            plan.needPower = false
            plan.needPowerDraw = false
            plan.needPeripheralBattery = false
            plan.needBatteryTemperature = false
        }
        if !available(.fanControl) {
            plan.needFanSpeed = false
            plan.needFanSpeedMenuBar = false
        }
        if !available(.connectedDevices) { plan.needConnectedDevices = false }
        return plan
    }

    private func syncPeripheralBatterySampling() {
        let enabled = shouldRun && currentPlan(defaults: .standard).needPeripheralBattery
        if enabled != peripheralSamplingEnabled { peripheralSampleDue = enabled }
        peripheralSamplingEnabled = enabled
        peripheralBatterySampler.setEnabled(enabled)
    }

    private func ensureTimer() {
        syncPeripheralBatterySampling()
        guard shouldSample() else { return }
        syncTimerCadence(plan: currentPlan(defaults: .standard))
        guard timer == nil else { return }
        startTimer()
    }

    private func stopTimerIfIdle() {
        syncPeripheralBatterySampling()
        guard !shouldSample() else { return }
        timer?.invalidate()
        timer = nil
    }

    /// Keeps the timer waking only when the next needed sample can be due.
    /// The cadence is the GCD of the needed strides, so every sample still
    /// lands exactly on its original schedule; the tick counter is realigned
    /// onto the new grid or `tick % stride` could become unreachable.
    private func syncTimerCadence(plan: SamplingPlan) {
        lastSyncedPlan = plan
        let foreground = fullMonitorVisible || menuPanelNeeds.any || notchDetailNeeds.any || notchVisible
        let desired = MonitorSamplingPolicy.wakeTicks(for: Self.neededKinds(of: plan),
                                                      intervalSeconds: intervalSeconds,
                                                      foreground: foreground)
        guard desired != scheduledWakeTicks else { return }
        scheduledWakeTicks = desired
        tickCount = MonitorSamplingPolicy.alignedTick(tickCount, wakeTicks: desired)
        if timer != nil {
            restartTimer()
        }
    }

    private static func neededKinds(of plan: SamplingPlan) -> [MonitorSamplingKind] {
        var kinds: [MonitorSamplingKind] = []
        if plan.needCPU { kinds.append(.cpu) }
        if plan.needMemory { kinds.append(.memory) }
        if plan.needNetwork { kinds.append(.network) }
        if plan.needDisk { kinds.append(.disk) }
        if plan.needPower { kinds.append(plan.powerKind) }
        if plan.needPeripheralBattery { kinds.append(.peripheralBattery) }
        if plan.needGPUUsage { kinds.append(plan.gpuUsageKind) }
        if plan.needTemperature { kinds.append(plan.temperatureKind) }
        if plan.needFanSpeed { kinds.append(plan.fanSpeedKind) }
        if plan.needConnectedDevices { kinds.append(.connectedDevices) }
        return kinds
    }

    private func startTimer() {
        let cadenceSeconds = TimeInterval(intervalSeconds * scheduledWakeTicks)
        let t = Timer(timeInterval: cadenceSeconds, repeats: true) { [weak self] _ in
            // Added to the main run loop below, so it fires on the main thread.
            MainActor.assumeIsolated {
                self?.refresh()
            }
        }
        t.tolerance = cadenceSeconds * 0.15
        RunLoop.main.add(t, forMode: .common)
        timer = t
    }

    private func restartTimer() {
        timer?.invalidate()
        timer = nil
        startTimer()
    }

    // MARK: - Refresh

    private func refresh(suppressImmediateGPU: Bool = false, forcing: Set<MonitorSamplingKind> = []) {
        if !Thread.isMainThread {
            DispatchQueue.main.async { [weak self] in self?.refresh(suppressImmediateGPU: suppressImmediateGPU, forcing: forcing) }
            return
        }
        let defaults = UserDefaults.standard
        let plan = currentPlan(defaults: defaults)
        syncPeripheralBatterySampling()
        guard shouldRun, plan.any else {
            stopTimerIfIdle()
            return
        }
        if refreshInFlight {
            pendingRefresh = true
            pendingRefreshSuppressesGPU = pendingRefreshSuppressesGPU || suppressImmediateGPU
            pendingRefreshForcing.formUnion(forcing)
            return
        }
        syncTimerCadence(plan: plan)
        refreshInFlight = true
        let suppressGPUReadsUntil = self.suppressGPUReadsUntil
        let foregroundSampling = fullMonitorVisible || menuPanelNeeds.any || notchDetailNeeds.any || notchVisible
        let intervalSeconds = self.intervalSeconds
        // Ticks advance by the timer's cadence so `tick % stride` keeps
        // measuring base intervals; mutated on main only, read by the queue
        // through the captured value.
        let tick = tickCount
        tickCount &+= scheduledWakeTicks
        let forcePeripheralSample = plan.needPeripheralBattery && peripheralSampleDue
        if forcePeripheralSample { peripheralSampleDue = false }
        queue.async { [weak self] in
            guard let self else { return }
            self.prepareIfNeeded(needSMC: plan.needSMC,
                                 needTemperature: plan.needTemperature,
                                 needFanSpeed: plan.needFanSpeed)
            let now = ProcessInfo.processInfo.systemUptime

            var next = SystemSnapshot()

            // Publishing a snapshot redraws the menu bar (attributed-string
            // rebuild + width measurement); on ticks where every needed metric
            // was stride-skipped the values are pure carry-over, so the publish
            // is skipped below to save that work.
            var sampledAnything = false
            func take(_ kind: MonitorSamplingKind) -> Bool {
                let sample = MonitorSamplingPolicy.shouldSample(kind,
                                                                tick: tick,
                                                                intervalSeconds: intervalSeconds,
                                                                foreground: foregroundSampling,
                                                                forced: forcing)
                if sample { sampledAnything = true }
                return sample
            }

            // Per-core reads that pause restart from a fresh baseline.
            if !plan.needCPUCores {
                self.cpuCoreSampler.reset()
            }
            if plan.needCPU {
                let readsCPU = take(.cpu)
                if readsCPU, plan.needCPUCores {
                    next.cpuCoreUsage = self.cpuCoreSampler.sample(now: now)
                }
                if readsCPU,
                   let cpu = self.readCPUUsage(now: now) {
                    self.lastCPUUsage = cpu
                    self.lastCPUUsageReadAt = now
                    self.missedCPUUsageSamples = 0
                    self.cpuHistory.push(cpu)
                } else if self.missedCPUUsageSamples < 3 {
                    self.missedCPUUsageSamples += 1
                } else {
                    self.lastCPUUsage = nil
                    self.lastCPUUsageReadAt = nil
                }
                next.cpuUsage = self.lastCPUUsage
                next.cpuUsageReadAt = self.lastCPUUsageReadAt
            }

            if plan.needMemory {
                if take(.memory),
                   let (memory, isFresh) = self.stabilizedMemoryReading(now: now) {
                    next.memoryUsed = memory.used
                    next.memoryAppUsed = memory.appUsed
                    next.memoryTotal = memory.total
                    next.memoryCompressed = memory.compressed
                    next.memoryCached = memory.cached
                    next.memorySwapUsed = memory.swapUsed
                    next.memoryPressure = memory.pressure
                    if isFresh, memory.total > 0 {
                        self.memoryHistory.push(Double(memory.used) / Double(memory.total))
                        self.memoryAppHistory.push(Double(memory.appUsed) / Double(memory.total))
                    }
                }
            }

            if plan.needNetwork {
                if take(.network) {
                    let network = self.networkSampler.sample(now: now)
                    next.netDownBytesPerSec = network.downBytesPerSec
                    next.netUpBytesPerSec = network.upBytesPerSec
                    next.netTotalDown = network.totalDown
                    next.netTotalUp = network.totalUp
                    if let down = network.downBytesPerSec { self.netDownHistory.push(down) }
                    if let up = network.upBytesPerSec { self.netUpHistory.push(up) }
                }
            }

            if plan.needDisk {
                if take(.disk) {
                    let disk = self.diskSampler.sample(now: now, refreshMetadata: foregroundSampling)
                    self.lastDiskReading = disk
                    next.disk = disk
                    let ioDevices = disk.uniqueIODevices
                    let readValues = ioDevices.compactMap(\.readBytesPerSec)
                    let writeValues = ioDevices.compactMap(\.writeBytesPerSec)
                    if !readValues.isEmpty {
                        self.diskReadHistory.push(readValues.reduce(0, +))
                    }
                    if !writeValues.isEmpty {
                        self.diskWriteHistory.push(writeValues.reduce(0, +))
                    }
                } else {
                    next.disk = self.lastDiskReading
                }
            }

            if plan.needPower, let powerSampler = self.powerSampler {
                if take(plan.powerKind) {
                    let power = powerSampler.sample()
                    self.lastPowerReading = power
                    next.power = power
                    if let watts = power.systemWatts { self.powerHistory.push(watts) }
                    if let charge = power.chargePercent { self.batteryHistory.push(Double(charge) / 100.0) }
                } else {
                    next.power = self.lastPowerReading
                }
            }

            if plan.needPeripheralBattery {
                if take(.peripheralBattery) || forcePeripheralSample {
                    sampledAnything = true
                    self.lastPeripheralBatterySample = self.peripheralBatterySampler.sample(now: now)
                }
                next.peripheralBatterySample = self.lastPeripheralBatterySample
                next.peripheralBatteries = self.lastPeripheralBatterySample.devices
            }

            // GPU usage is the priciest normal monitor read. When the panel first
            // opens, skip the immediate read so the popover animation does not
            // become a visible one-sample GPU spike. A deferred refresh follows.
            if plan.needGPUUsage {
                let suppressGPUForUI = suppressImmediateGPU || now < suppressGPUReadsUntil
                let shouldSampleGPU = !suppressGPUForUI && take(plan.gpuUsageKind)
                if shouldSampleGPU {
                    if let rawGPU = Self.readGPUUsage() {
                        self.lastGPUUsage = MetricFormat.stabilizedGPUUsage(previous: self.lastGPUUsage,
                                                                            current: rawGPU)
                        self.missedGPUUsageSamples = 0
                        if let gpu = self.lastGPUUsage { self.gpuHistory.push(gpu) }
                    } else if self.missedGPUUsageSamples < 3 {
                        self.missedGPUUsageSamples += 1
                    } else {
                        self.lastGPUUsage = nil
                    }
                }
                next.gpuUsage = self.lastGPUUsage
            }
            // The anti-glitch bridge must span a couple of sampling gaps or it
            // is useless on the slow background cadence (15 s): one bad SMC
            // read would land past the window and blank the metric.
            let temperatureGap = TimeInterval(MonitorSamplingPolicy.sampleStride(
                for: plan.temperatureKind,
                intervalSeconds: intervalSeconds,
                foreground: foregroundSampling) * intervalSeconds)
            let temperatureBridge = max(12, temperatureGap * 2.2)
            if plan.needCPUTemperature {
                if take(plan.temperatureKind) {
                    next.cpuTemperature = TemperatureSensorSelector.stabilizedTemperature(
                        self.cpuTemperature(),
                        cache: &self.cpuTemperatureCache,
                        now: now,
                        maxAge: temperatureBridge,
                        minimum: TemperatureSensorSelector.minimumChipTemperature)
                } else {
                    next.cpuTemperature = self.cpuTemperatureCache?.value
                }
                // The cache timestamp only moves on a real read, which is
                // exactly what marks a value as fresh for the alert.
                next.cpuTemperatureReadAt = self.cpuTemperatureCache?.updatedAt
            }
            if plan.needGPUTemperature {
                if take(plan.temperatureKind) {
                    next.gpuTemperature = TemperatureSensorSelector.stabilizedTemperature(
                        self.maxTemperature(of: self.gpuKeys),
                        cache: &self.gpuTemperatureCache,
                        now: now,
                        maxAge: temperatureBridge,
                        minimum: TemperatureSensorSelector.minimumChipTemperature)
                } else {
                    next.gpuTemperature = self.gpuTemperatureCache?.value
                }
            }
            if plan.needBatteryTemperature {
                if take(plan.temperatureKind) {
                    next.batteryTemperature = TemperatureSensorSelector.stabilizedTemperature(
                        self.maxTemperature(of: self.batteryKeys),
                        cache: &self.batteryTemperatureCache,
                        now: now,
                        maxAge: temperatureBridge)
                } else {
                    next.batteryTemperature = self.batteryTemperatureCache?.value
                }
                next.batteryTemperatureReadAt = self.batteryTemperatureCache?.updatedAt
            }
            if plan.needFanSpeed {
                if take(plan.fanSpeedKind) {
                    if let speeds = self.readFanSpeeds() {
                        self.lastFanSpeeds = speeds
                        self.missedFanSpeedSamples = 0
                    } else if self.missedFanSpeedSamples < 3 {
                        self.missedFanSpeedSamples += 1
                    } else {
                        self.lastFanSpeeds = []
                    }
                }
                next.fanSpeeds = self.lastFanSpeeds
            }

            if plan.needConnectedDevices {
                if take(.connectedDevices) {
                    self.lastConnectedDevices = self.usbSampler.sample()
                }
                next.connectedDevices = self.lastConnectedDevices
            }

            next.cpuHistory = plan.needCPU
                ? self.cpuHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.gpuHistory = plan.needGPUUsage
                ? self.gpuHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.memoryHistory = plan.needMemory
                ? self.memoryHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.memoryAppHistory = plan.needMemory
                ? self.memoryAppHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.netDownHistory = plan.needNetwork
                ? self.netDownHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.netUpHistory = plan.needNetwork
                ? self.netUpHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.diskReadHistory = plan.needDisk
                ? self.diskReadHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.diskWriteHistory = plan.needDisk
                ? self.diskWriteHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.systemPowerHistory = plan.needPower
                ? self.powerHistory.publishedValues(whileVisible: foregroundSampling) : []
            next.batteryHistory = plan.needPower
                ? self.batteryHistory.publishedValues(whileVisible: foregroundSampling) : []

            DispatchQueue.main.async {
                // Skip pure carry-over publishes (nothing sampled, same plan,
                // same mode): the values are identical to the ones on screen.
                let planChanged = plan != self.lastPublishedPlan
                    || foregroundSampling != self.lastPublishedForeground
                if sampledAnything || planChanged {
                    self.snapshot = next
                    self.lastPublishedPlan = plan
                    self.lastPublishedForeground = foregroundSampling
                }
                self.refreshInFlight = false
                let shouldRunPendingRefresh = self.pendingRefresh
                let suppressGPU = self.pendingRefreshSuppressesGPU
                let pendingForcing = self.pendingRefreshForcing
                self.pendingRefresh = false
                self.pendingRefreshSuppressesGPU = false
                self.pendingRefreshForcing = []
                if shouldRunPendingRefresh, self.shouldRun {
                    self.refresh(suppressImmediateGPU: suppressGPU, forcing: pendingForcing)
                }
            }
        }
    }

    nonisolated private func stabilizedMemoryReading(now: TimeInterval) -> (CachedMemoryReading, isFresh: Bool)? {
        let pressure = Self.readMemoryPressure()
        if let memory = SystemInfo.memoryUsage(), memory.total > 0 {
            let swapUsed = memory.swapUsed ?? memoryCache?.swapUsed
            let stablePressure: MemoryPressure
            switch pressure {
            case .unknown:
                stablePressure = memoryCache?.pressure ?? .unknown
            case .normal, .warning, .critical:
                stablePressure = pressure
            }
            let reading = CachedMemoryReading(used: memory.used,
                                              appUsed: memory.appUsed,
                                              total: memory.total,
                                              compressed: memory.compressed,
                                              cached: memory.cached,
                                              swapUsed: swapUsed,
                                              pressure: stablePressure,
                                              updatedAt: now,
                                              missedSamples: 0)
            memoryCache = reading
            return (reading, true)
        }

        guard var held = memoryCache else { return nil }
        held.missedSamples += 1
        guard held.missedSamples <= 4, now - held.updatedAt <= 12 else {
            memoryCache = nil
            return nil
        }

        switch pressure {
        case .normal, .warning, .critical:
            held.pressure = pressure
        case .unknown:
            break
        }
        memoryCache = held
        return (held, false)
    }

    // MARK: - Sensor preparation

    /// Opens the SMC lazily. Temperature key discovery is heavier (it enumerates
    /// every SMC key) so it waits until the panel or a pinned temperature metric
    /// actually needs it.
    nonisolated private func prepareIfNeeded(needSMC: Bool,
                                 needTemperature: Bool,
                                 needFanSpeed: Bool) {
        if needSMC, !smcTried {
            smcTried = true
            smc = SMCClient()
            cpuTemperaturePlatform = TemperatureSensorSelector.currentPlatform()
            powerSampler = PowerSampler(smc: smc)
        }
        guard let client = smc else { return }

        if needFanSpeed, !fanKeysPrepared {
            fanKeysPrepared = true
            let count = Self.fanTelemetryCount
            if count > 0 {
                let keys = (0..<count).compactMap { client.key(named: "F\($0)Ac") }
                if keys.count == count { fanKeys = keys }
            }
        }

        guard needTemperature, !tempKeysPrepared else { return }
        tempKeysPrepared = true

        let all = client.keys { name in
            TemperatureSensorSelector.isCPUTemperatureKey(name, platform: cpuTemperaturePlatform)
                || name.hasPrefix("Tg")
                || name.range(of: "^TB[0-9]T$", options: .regularExpression) != nil
        }
        cpuKeys = all.filter {
            TemperatureSensorSelector.isCPUTemperatureKey($0.name,
                                                          platform: cpuTemperaturePlatform)
        }
        preferredCPUKeys = cpuKeys.filter {
            TemperatureSensorSelector.isCPUCoreKey($0.name, platform: cpuTemperaturePlatform)
        }
        // Everything that is not a verified core of this chip, swept only when
        // the core set goes silent. 3.3.3 emptied this list for every mapped
        // chip, which is what left a Mac carrying none of its generation's
        // core sensors with no reading at all.
        let preferredNames = Set(preferredCPUKeys.map(\.name))
        fallbackCPUKeys = cpuKeys.filter { !preferredNames.contains($0.name) }
        gpuKeys = all.filter { $0.name.hasPrefix("Tg") }
        batteryKeys = all.filter { $0.name.hasPrefix("TB") }
    }

    nonisolated package static let fanTelemetryCount: Int = {
        guard let client = SMCClient(),
              let countKey = client.key(named: "FNum"),
              let countValue = client.readValue(countKey),
              let count = FanControlPolicy.fanCount(from: countValue) else { return 0 }
        let readings = (0..<count).map { index -> Double? in
            guard let key = client.key(named: "F\(index)Ac") else { return nil }
            return client.readValue(key)
        }
        guard FanControlPolicy.telemetryReadings(expectedCount: count,
                                                 readings: readings) != nil else { return 0 }
        return count
    }()

    nonisolated package static var fanTelemetryAvailable: Bool { fanTelemetryCount > 0 }

    nonisolated private func readFanSpeeds() -> [Double]? {
        guard let smc, !fanKeys.isEmpty else { return nil }
        return FanControlPolicy.telemetryReadings(expectedCount: fanKeys.count,
                                                  readings: fanKeys.map { smc.readValue($0) })
    }

    nonisolated private func cpuTemperature() -> Double? {
        guard smc != nil else { return nil }
        // The core set decides the displayed value whenever it answers, so a
        // normal tick reads only those keys; the remaining Tp/Te keys are
        // swept exactly when they would have mattered before the split — a
        // Mac without this chip's core sensors, or a tick with no plausible
        // core reading.
        var readings = temperatureReadings(of: preferredCPUKeys)
        if let value = TemperatureSensorSelector.displayedCPUTemperature(readings: readings,
                                                                         platform: cpuTemperaturePlatform) {
            return value
        }
        readings += temperatureReadings(of: fallbackCPUKeys)
        return TemperatureSensorSelector.displayedCPUTemperature(readings: readings,
                                                                 platform: cpuTemperaturePlatform)
    }

    nonisolated private func temperatureReadings(of keys: [SMCClient.Key]) -> [(key: String, value: Double)] {
        guard let smc else { return [] }
        return keys.compactMap { key -> (key: String, value: Double)? in
            guard let value = smc.readValue(key) else { return nil }
            return (key.name, value)
        }
    }

    nonisolated private func maxTemperature(of keys: [SMCClient.Key]) -> Double? {
        guard let smc else { return nil }
        let values = keys.compactMap { key -> Double? in
            guard let v = smc.readValue(key), v > 1, v < 125 else { return nil }
            return v
        }
        return values.max()
    }

    // MARK: - CPU usage

    /// Aggregated load from HOST_CPU_LOAD_INFO; usage is the busy-tick share
    /// since the previous refresh. After a gap (CPU was not needed, or the Mac
    /// slept) the old ticks only serve as a baseline: their average over the
    /// whole gap is not a current reading and must not reach the history.
    nonisolated
    private func readCPUUsage(now: TimeInterval) -> Double? {
        var info = host_cpu_load_info()
        var count = mach_msg_type_number_t(MemoryLayout<host_cpu_load_info>.stride / MemoryLayout<integer_t>.stride)
        // mach_host_self() returns a send right the caller owns; release it or each
        // call leaks a mach port (this runs on every sampling tick).
        let host = mach_host_self()
        defer { mach_port_deallocate(mach_task_self_, host) }
        let kr = withUnsafeMutablePointer(to: &info) { ptr in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics(host, HOST_CPU_LOAD_INFO, $0, &count)
            }
        }
        guard kr == KERN_SUCCESS else { return nil }
        return Self.cpuUsage(ticks: info.cpu_ticks, now: now, previous: &previousCPUTicks,
                             held: &lastCPUUsage, heldReadAt: &lastCPUUsageReadAt)
    }

    /// The busy share of `ticks` (user, system, idle, nice) since `previous`,
    /// which they then replace. `readCPUUsage` hands it the host's counters
    /// and its own state; the tests hand it scripted ones (REFACTOR.md step 4b).
    nonisolated
    package static func cpuUsage(ticks: (UInt32, UInt32, UInt32, UInt32), now: TimeInterval,
                                 previous previousCPUTicks: inout (busy: UInt64, total: UInt64, time: TimeInterval)?,
                                 held lastCPUUsage: inout Double?,
                                 heldReadAt lastCPUUsageReadAt: inout TimeInterval?) -> Double? {
        let user = UInt64(ticks.0)
        let system = UInt64(ticks.1)
        let idle = UInt64(ticks.2)
        let nice = UInt64(ticks.3)
        let busy = user + system + nice
        let total = busy + idle

        defer { previousCPUTicks = (busy, total, now) }
        guard let previous = previousCPUTicks, total > previous.total else { return nil }
        guard now - previous.time <= 12.5 else {
            // The held value and its read time predate the gap: drop them so the
            // UI and the CPU alert wait for a fresh reading, as after launch.
            lastCPUUsage = nil
            lastCPUUsageReadAt = nil
            return nil
        }
        return Double(busy - previous.busy) / Double(total - previous.total)
    }

    // MARK: - GPU usage

    /// "Device Utilization %" published by the graphics accelerator
    /// (AGXAccelerator on Apple Silicon).
    nonisolated private static func readGPUUsage() -> Double? {
        var iterator = io_iterator_t()
        guard IOServiceGetMatchingServices(kIOMainPortDefault,
                                           IOServiceMatching("IOAccelerator"),
                                           &iterator) == kIOReturnSuccess else { return nil }
        defer { IOObjectRelease(iterator) }

        // The advance lives in the `while` condition so the `defer` only
        // releases. With the advance inside the defer, returning from the loop
        // ran it: it released the entry it was done with and then took a
        // reference on the next service that nothing released. Machines with a
        // second IOAccelerator (Intel dual graphics, an eGPU) leaked one
        // io_object_t per sampling tick that way.
        while case let entry = IOIteratorNext(iterator), entry != 0 {
            defer { IOObjectRelease(entry) }
            // Fetch ONLY PerformanceStatistics, not the whole (large) property
            // tree. Copying every property each tick is what made continuous GPU
            // sampling for the menu bar expensive.
            guard let ref = IORegistryEntryCreateCFProperty(entry, "PerformanceStatistics" as CFString,
                                                            kCFAllocatorDefault, 0),
                  let stats = ref.takeRetainedValue() as? [String: Any],
                  let utilization = stats["Device Utilization %"] as? Int
            else { continue }
            return Double(utilization) / 100.0
        }
        return nil
    }

    // MARK: - Memory pressure

    nonisolated private static func readMemoryPressure() -> MemoryPressure {
        var level: Int32 = 0
        var size = MemoryLayout<Int32>.size
        guard sysctlbyname("kern.memorystatus_vm_pressure_level", &level, &size, nil, 0) == 0 else {
            return .unknown
        }
        return MemoryPressure(kernelLevel: level)
    }
}
