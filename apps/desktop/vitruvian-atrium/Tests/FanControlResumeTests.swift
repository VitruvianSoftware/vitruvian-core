// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import Foundation
import FanControlKit
import SwiftUI
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianAtriumUI

/// Resuming fan control after a restart or wake runs the production lifecycle
/// against a recording host and a defaults domain of its own: nothing here
/// can reach the helper or the fans.
enum FanControlResumeContract {
    /// What the lifecycle reads from the service and asks it to do.
    final class Service {
        var helperEnabled = true
        var awaitingSystemControl = false
        var snapshot = FanControlSnapshot.empty
        var panelIsVisible = false
        var timerStopped = false
        var observing = true
        var applied: [FanControlConfiguration] = []
        var events: [String] = []
        var isWorking = false
        var thermallyDeferred = false
        /// The delay of every resume attempt scheduled and not cancelled.
        var scheduledResumes: [TimeInterval] = []
        var resumeFailed = false
    }

    static func run(_ suite: TestSuite) {
        let domain = "com.vitruviansoftware.vitruvian.tests.fan-control-resume"
        let defaults = ScratchDefaults.suite(named: domain)!
        defaults.removePersistentDomain(forName: domain)
        defer { defaults.removePersistentDomain(forName: domain) }
        let service = Service()
        let lifecycle = FanControlLifecycle(defaults: defaults, helperVersion: "bundled", host: .init(
            helperEnabled: { service.helperEnabled },
            snapshot: { service.snapshot },
            panelIsVisible: { service.panelIsVisible },
            apply: { configuration, _ in service.applied.append(configuration) },
            restore: { service.events.append($0 ? "restore superseding" : "restore") },
            restoreThenUnregister: { service.events.append("unregister") },
            refresh: { service.events.append("refresh") },
            stopTimer: { service.timerStopped = true },
            stopObservingSystemState: { service.observing = false },
            startObservingSystemState: { service.observing = true },
            isWorking: { service.isWorking },
            defersResume: { service.thermallyDeferred },
            scheduleResumeAttempt: { service.scheduledResumes.append($0) },
            cancelResumeAttempt: { service.scheduledResumes.removeAll() },
            awaitingSystemControl: { service.awaitingSystemControl },
            startRecoveryPolling: { service.events.append("recovery-poll") },
            resumeFailedChanged: { service.resumeFailed = $0 }))
        let manual = FanControlConfiguration.manual(level: 100)
        func reset(resume: Bool = true, stored: FanControlConfiguration? = manual,
                   recovery: Bool = false) {
            defaults.removePersistentDomain(forName: domain)
            defaults.set(true, forKey: AppFeature.fanControl.availabilityKey)
            defaults.set(resume, forKey: DefaultsKey.fanControlResume)
            defaults.set(recovery, forKey: DefaultsKey.fanControlRecoveryNeeded)
            defaults.set(FanControlMode.manual.rawValue, forKey: DefaultsKey.fanControlMode)
            if let stored {
                defaults.set(FanControlConfiguration.encodeResume(stored),
                             forKey: DefaultsKey.fanControlResumeConfiguration)
            }
            service.helperEnabled = true
            service.awaitingSystemControl = false
            service.snapshot = .empty
            service.panelIsVisible = false
            service.timerStopped = false
            service.observing = true
            service.applied = []
            service.events = []
            service.isWorking = false
            service.thermallyDeferred = false
            lifecycle.cancelResumeRetry()
            service.scheduledResumes = []
        }
        var storedResume: String? { defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) }

        reset(resume: false, recovery: true)
        lifecycle.recoverIfNeeded()
        suite.expect(service.applied.isEmpty && service.events == ["restore"],
                     "without resume, a launch after an interrupted session only returns the fans to the system")
        reset(recovery: true)
        lifecycle.recoverIfNeeded()
        suite.expect(service.applied == [manual] && service.events.isEmpty,
                     "with resume on, a launch re-applies the kept control instead of restoring first")
        reset()
        service.helperEnabled = false
        lifecycle.recoverIfNeeded()
        suite.expect(service.applied.isEmpty && service.events.isEmpty,
                     "a resume never asks for helper approval on its own")
        reset()
        defaults.set(false, forKey: AppFeature.fanControl.availabilityKey)
        lifecycle.recoverIfNeeded()
        suite.expect(service.applied.isEmpty, "a feature removed from the hub resumes nothing")
        reset()
        defaults.set(#"{"curves":[],"manualLevel":100,"mode":"system"}"#,
                     forKey: DefaultsKey.fanControlResumeConfiguration)
        lifecycle.recoverIfNeeded()
        suite.expect(service.applied.isEmpty, "a damaged or System value is never re-applied")
        reset()
        defaults.set(FanControlMode.system.rawValue, forKey: DefaultsKey.fanControlMode)
        lifecycle.recoverIfNeeded()
        lifecycle.workspaceDidWake()
        lifecycle.stopIdleWorkIfPossible()
        suite.expect(service.applied.isEmpty && !service.observing,
                     "picking System in the card, with the fans already back there, is never undone by a resume")
        reset()
        defaults.set("registered before the update", forKey: DefaultsKey.fanControlHelperVersion)
        lifecycle.recoverIfNeeded()
        lifecycle.workspaceDidWake()
        suite.expect(service.applied.isEmpty,
                     "a helper replaced by an update is registered anew before any resume holds the fans")
        reset()
        defaults.set("bundled", forKey: DefaultsKey.fanControlHelperVersion)
        lifecycle.recoverIfNeeded()
        suite.expect(service.applied == [manual], "the registered helper resumes as before")

        reset(resume: false, stored: nil)
        lifecycle.rememberForResume(manual)
        suite.expect(storedResume == nil, "applied control is not kept while resume is off")
        reset(stored: nil)
        lifecycle.rememberForResume(.manual(level: 60))
        suite.expect(FanControlConfiguration.decodeResume(storedResume ?? "") == .manual(level: 60),
                     "applied control is kept while resume is on")

        reset(stored: nil)
        service.snapshot.isCooling = true
        service.snapshot.configuration = manual
        lifecycle.resumePreferenceDidChange()
        suite.expect(FanControlConfiguration.decodeResume(storedResume ?? "") == manual,
                     "turning resume on keeps the control already running")
        defaults.set(false, forKey: DefaultsKey.fanControlResume)
        lifecycle.resumePreferenceDidChange()
        suite.expect(storedResume == nil, "turning resume off forgets the kept control")
        reset(stored: nil)
        lifecycle.resumePreferenceDidChange()
        suite.expect(storedResume == nil, "turning resume on with the fans on System keeps nothing")
        reset(stored: nil)
        service.snapshot.configuration = manual
        lifecycle.resumePreferenceDidChange()
        suite.expect(storedResume == nil,
                     "turning resume on keeps nothing once a control has stopped cooling")
        reset()
        lifecycle.resumePreferenceDidChange()
        suite.expect(storedResume == nil,
                     "turning resume on with the fans on System drops an older kept control, such as a restored one")

        reset()
        lifecycle.returnToSystem()
        suite.expect(storedResume == nil && service.events == ["restore"],
                     "returning to System forgets the kept control and restores the fans")

        reset()
        lifecycle.stopIdleWorkIfPossible()
        suite.expect(service.timerStopped && service.observing,
                     "idle work stops while a pending resume keeps watching for the next wake")
        reset(resume: false)
        lifecycle.stopIdleWorkIfPossible()
        suite.expect(!service.observing, "without a pending resume the sleep observers stop too")
        reset(resume: false)
        service.panelIsVisible = true
        lifecycle.stopIdleWorkIfPossible()
        suite.expect(!service.timerStopped && service.observing, "an open panel keeps its updates running")

        reset()
        lifecycle.workspaceDidWake()
        suite.expect(service.applied == [manual] && service.events.isEmpty,
                     "waking re-applies the kept control")
        reset(resume: false, recovery: true)
        lifecycle.workspaceDidWake()
        suite.expect(service.applied.isEmpty && service.events == ["restore superseding"],
                     "without resume, waking still returns an interrupted session to the system")
        reset(resume: false)
        service.panelIsVisible = true
        lifecycle.workspaceDidWake()
        suite.expect(service.applied.isEmpty && service.events == ["refresh"],
                     "without resume, waking only refreshes a visible panel")
        reset(resume: false)
        lifecycle.workspaceDidWake()
        suite.expect(service.applied.isEmpty && service.events.isEmpty,
                     "without resume, waking with the panel closed does nothing")

        // A resume can fail for a moment right after a wake, before the fans and
        // sensors answer again. One refusal must not leave the fans on System
        // while the card still shows the curve as chosen.
        reset()
        lifecycle.workspaceDidWake()
        lifecycle.resumeDidFail(.controlFailed)
        suite.expect(service.scheduledResumes == [FanControlResumePolicy.retryDelays[0]],
                     "a resume refused right after a wake is tried again shortly")
        lifecycle.retryResume()
        suite.expect(service.applied == [manual, manual],
                     "the retry re-applies the kept control")
        reset()
        for _ in FanControlResumePolicy.retryDelays { lifecycle.resumeDidFail(.controlFailed) }
        suite.expect(service.scheduledResumes == FanControlResumePolicy.retryDelays && !service.resumeFailed,
                     "failed resumes back off through every planned retry")
        lifecycle.resumeDidFail(.controlFailed)
        suite.expect(service.scheduledResumes == FanControlResumePolicy.retryDelays && service.resumeFailed,
                     "resuming gives up after the last retry and says so instead of looking active")
        lifecycle.workspaceDidWake()
        suite.expect(lifecycle.resumeFailures == 0 && !service.resumeFailed && service.applied == [manual],
                     "a later wake starts a fresh resume with the full retry budget")
        reset(resume: false, stored: nil)
        lifecycle.resumeDidFail(.controlFailed)
        suite.expect(service.scheduledResumes.isEmpty && !service.resumeFailed,
                     "without resume a failed apply is never retried")
        reset()
        lifecycle.resumeDidFail(.controlFailed)
        lifecycle.returnToSystem()
        lifecycle.retryResume()
        suite.expect(service.scheduledResumes.isEmpty && service.applied.isEmpty,
                     "returning to System cancels a pending resume retry")
        reset()
        lifecycle.resumeDidFail(.controlFailed)
        defaults.set(false, forKey: DefaultsKey.fanControlResume)
        lifecycle.resumePreferenceDidChange()
        suite.expect(service.scheduledResumes.isEmpty, "turning resume off cancels a pending retry")
        reset()
        lifecycle.resumeDidFail(.controlFailed)
        lifecycle.workspaceWillSleep()
        suite.expect(service.scheduledResumes.isEmpty, "sleep cancels a pending retry; the wake resumes anew")
        reset()
        service.snapshot.isCooling = true
        lifecycle.retryResume()
        suite.expect(service.applied.isEmpty, "a retry does nothing once the control is running again")
        reset()
        service.thermallyDeferred = true
        lifecycle.retryResume()
        suite.expect(service.applied.isEmpty
                        && service.scheduledResumes == [FanControlResumePolicy.retryDelays[0]],
                     "under thermal pressure a retry waits instead of fighting the system")
        reset()
        service.isWorking = true
        lifecycle.retryResume()
        suite.expect(service.applied.isEmpty && service.scheduledResumes.count == 1,
                     "a retry waits for a request already in flight")
        service.snapshot.isCooling = true
        lifecycle.retryResume()
        suite.expect(service.scheduledResumes.count == 2 && lifecycle.resumeFailures == 0,
                     "a stale active snapshot during restoration does not lose the retry")
        service.isWorking = false
        service.snapshot = .empty
        service.thermallyDeferred = true
        for _ in 0..<20 { lifecycle.retryResume() }
        service.thermallyDeferred = false
        lifecycle.retryResume()
        suite.expect(service.applied == [manual] && lifecycle.resumeFailures == 0,
                     "waiting for restoration and thermal pressure preserves the full retry budget")
        reset()
        service.thermallyDeferred = true
        lifecycle.workspaceDidWake()
        suite.expect(service.applied.isEmpty && service.scheduledResumes.count == 1,
                     "a wake under thermal pressure defers even its initial application")
        reset()
        lifecycle.resumeDidFail(.controlFailed)
        lifecycle.forgetResume()
        defaults.set(FanControlMode.manual.rawValue, forKey: DefaultsKey.fanControlMode)
        lifecycle.retryResume()
        suite.expect(storedResume == nil && service.applied.isEmpty,
                     "selecting System then Manual cannot bring back an unapplied curve")

        var active = FanControlSnapshot.empty
        active.isCooling = true
        active.configuration = manual
        for reason: FanControlStopReason? in [.hardwareChanged, .temperatureUnavailable, .thermalPressure,
                                               .recovery, .appDisconnected, .timeLimit, nil, .heartbeatLost] {
            reset()
            lifecycle.sessionStopped(wasCooling: true, reason: reason)
            // The second poll finds the session already stopped.
            lifecycle.sessionStopped(wasCooling: false, reason: reason)
            suite.expect(service.scheduledResumes.count == (reason == .heartbeatLost ? 1 : 0)
                            && service.resumeFailed == (reason != .heartbeatLost),
                         "polling a stopped session twice honors its reason and schedules at most once")
        }
        reset()
        lifecycle.resumeDidFail(.controlFailed, stopReason: .hardwareChanged)
        suite.expect(service.resumeFailed && service.scheduledResumes.isEmpty,
                     "a refused application that lost hardware ownership leaves control with the system")
        reset(resume: false, stored: nil)
        lifecycle.sessionStopped(wasCooling: true, reason: .heartbeatLost)
        suite.expect(service.scheduledResumes.isEmpty, "a heartbeat loss only resumes opted-in control")
        suite.expect(FanControlResumePolicy.defersResume(thermalState: .serious)
                        && FanControlResumePolicy.defersResume(thermalState: .critical)
                        && !FanControlResumePolicy.defersResume(thermalState: .fair)
                        && FanControlResumePolicy.retryDelay(afterFailures: FanControlResumePolicy.retryDelays.count) == nil,
                     "serious thermal pressure defers a resume, and the retries run out")

        reset()
        defaults.set(false, forKey: AppFeature.fanControl.availabilityKey)
        lifecycle.syncWithPreferences()
        suite.expect(storedResume == nil && service.events == ["unregister"],
                     "removing the feature forgets the kept control before unregistering the helper")

        reset(recovery: true)
        service.awaitingSystemControl = true
        lifecycle.recoverIfNeeded()
        lifecycle.workspaceDidWake()
        lifecycle.syncWithPreferences()
        suite.expect(service.applied.isEmpty && service.events == ["recovery-poll", "recovery-poll", "recovery-poll"],
                     "a lifecycle waiting for system recovery only keeps recovery polling alive")
        reset(stored: nil)
        defaults.set(FanControlStopReason.heartbeatLost.rawValue, forKey: DefaultsKey.fanControlInterruptedStop)
        defaults.set(true, forKey: DefaultsKey.fanControlResume)
        lifecycle.resumePreferenceDidChange()
        suite.expect(storedResume == nil,
                     "an interrupted handoff prevents resume preference changes from keeping a stale control")
        reset()
        MainActor.assumeIsolated {
            runServiceRecoveryChecks(suite)
        }
    }

    @MainActor
    private final class HelperController {
        var hardwareIsManual = true
        var writeUnsafe = false
        var failNextRPMRead = false
        var temperatures = [FanControlTemperatureReading(source: .hottestSoC, celsius: 60)]
        var restoreResults = [true]
        var restores = 0
        var marker = true
        var isCooling = true
        var isRecovering = false
        var owner: UUID? = UUID()
        var lastStopReason: FanControlStopReason?
        var activeConfiguration: FanControlConfiguration? = .curve([FanControlConfiguration.defaultCurve])
        var coolingLevel: Int? = 0

        @discardableResult
        func performRestore(reason: FanControlStopReason?) -> Bool {
            isCooling = false
            owner = nil
            activeConfiguration = nil
            coolingLevel = nil
            lastStopReason = reason
            restores += 1
            let succeeded = restoreResults.count > 1 ? restoreResults.removeFirst() : restoreResults[0]
            if succeeded {
                hardwareIsManual = false
                marker = false
                isRecovering = false
            } else {
                isRecovering = true
            }
            return succeeded
        }

        func applyConfiguration(session: UUID, configuration: FanControlConfiguration) -> FanControlResponse {
            if writeUnsafe {
                hardwareIsManual = true
                marker = true
                _ = performRestore(reason: .recovery)
                return .failure(.controlFailed, snapshot: currentSnapshot())
            }
            isCooling = true
            isRecovering = false
            owner = session
            activeConfiguration = configuration
            coolingLevel = configuration.manualLevel
            hardwareIsManual = true
            marker = true
            lastStopReason = nil
            return statusResponse()
        }

        func watchdogTick() {
            if isRecovering {
                restores += 1
                let succeeded = restoreResults.count > 1 ? restoreResults.removeFirst() : restoreResults[0]
                if succeeded {
                    hardwareIsManual = false
                    marker = false
                    isRecovering = false
                }
            } else if isCooling && temperatures.isEmpty {
                _ = performRestore(reason: .temperatureUnavailable)
            }
        }

        func heartbeatTimedOut() {
            _ = performRestore(reason: .heartbeatLost)
        }

        func connectionClosed(_ session: UUID) {
            if owner == session {
                _ = performRestore(reason: .appDisconnected)
            }
        }

        func currentSnapshot() -> FanControlSnapshot {
            let fans: [FanControlFanReading]
            if failNextRPMRead {
                failNextRPMRead = false
                fans = []
            } else {
                fans = [FanControlFanReading(index: 0, actualRPM: 1_800, minimumRPM: 1_200,
                                             maximumRPM: 5_800, targetRPM: 1_800, isManuallyControlled: hardwareIsManual)]
            }
            return FanControlSnapshot(fans: fans, isCooling: isCooling, endsAt: nil, stopReason: lastStopReason,
                                      coolingLevel: coolingLevel, configuration: activeConfiguration,
                                      temperatures: temperatures, gpuPoweredDown: false)
        }

        func statusResponse() -> FanControlResponse {
            if isRecovering { return .failure(.controlFailed, snapshot: currentSnapshot()) }
            if isCooling { return .success(currentSnapshot()) }
            if failNextRPMRead {
                failNextRPMRead = false
                return .failure(.controlFailed)
            }
            return .success(currentSnapshot())
        }
    }

    @MainActor
    private final class StatusProxy: NSObject, FanControlXPCProtocol {
        var statusReads = 0
        var heartbeats = 0
        var restores = 0
        var holdRestore = false
        var heldRestore: (() -> Void)?
        var holdNextStatus = false
        var heldStatus: (() -> Void)?
        var holdNextApply = false
        var heldApply: (() -> Void)?
        var onApply: ((FanControlConfiguration) -> Void)?
        var onRestore: (() -> Void)?
        var writes: [FanControlConfiguration] = []
        var statusResponse: FanControlResponse?
        var responseProvider: (() -> FanControlResponse?)?

        private func encodedResponse() -> Data {
            (responseProvider?() ?? statusResponse).map(FanControlIPC.encode) ?? Data()
        }

        func status(withReply reply: @escaping (Data) -> Void) {
            statusReads += 1
            if holdNextStatus {
                holdNextStatus = false
                heldStatus = { reply(self.encodedResponse()) }
            } else {
                reply(encodedResponse())
            }
        }

        func startMaximumCooling(withReply reply: @escaping (Data) -> Void) {
            reply(encodedResponse())
        }

        func heartbeat(withReply reply: @escaping (Data) -> Void) {
            heartbeats += 1
            reply(encodedResponse())
        }

        func restoreAutomatic(withReply reply: @escaping (Data) -> Void) {
            restores += 1
            onRestore?()
            if holdRestore {
                heldRestore = { reply(self.encodedResponse()) }
            } else {
                reply(encodedResponse())
            }
        }

        func applyConfiguration(_ data: Data, withReply reply: @escaping (Data) -> Void) {
            if let configuration = FanControlIPC.decodeConfiguration(data) {
                writes.append(configuration)
                onApply?(configuration)
            }
            if holdNextApply {
                holdNextApply = false
                heldApply = { reply(self.encodedResponse()) }
            } else {
                reply(encodedResponse())
            }
        }
    }

    private nonisolated final class TimerHandle: @unchecked Sendable {
        var invalidated = false
        var tick: (@MainActor () -> Void)?

        @MainActor func fire() {
            if !invalidated { tick?() }
        }
    }

    @MainActor
    private final class ServiceBox {
        let defaults: UserDefaults
        var available = true
        var accessState = FanControlService.AccessState.enabled
        var unregisterCalls = 0
        var connectionDropped = false
        var activeTimer: TimerHandle?
        var onDropConnection: (@MainActor () -> Void)?
        var events: [String] = []
        var proxy = StatusProxy()
        var controller: HelperController?
        lazy var service: FanControlService = makeService()

        init(defaults: UserDefaults) {
            self.defaults = defaults
        }

        func makeService() -> FanControlService {
            connectionDropped = false
            activeTimer = nil
            onDropConnection = nil
            controller = nil
            proxy = StatusProxy()
            proxy.responseProvider = { [weak self] in
                self?.controller?.statusResponse()
            }
            return FanControlService(environment: .init(
                defaults: defaults,
                featureAvailable: { [weak self] in self?.available ?? true },
                accessState: { [weak self] in
                    guard let self else { return .notRegistered }
                    if self.unregisterCalls > 0 { return .notRegistered }
                    return self.accessState
                },
                unregister: { [weak self] in self?.unregisterCalls += 1 },
                openApprovalSettings: { [weak self] in self?.events.append("authorize") },
                send: { [weak self] operation, completion in
                    guard let self else { completion(nil); return }
                    operation(self.proxy) { data in
                        completion(FanControlIPC.decode(data))
                    }
                },
                dropConnection: { [weak self] in
                    self?.connectionDropped = true
                    self?.onDropConnection?()
                },
                scheduleTimer: { [weak self] tick in
                    let handle = TimerHandle()
                    handle.tick = tick
                    self?.activeTimer = handle
                    return { handle.invalidated = true }
                },
                scheduleResumeAttempt: { _, _ in {} }))
        }

        func relaunch() {
            service = makeService()
        }
    }

    @MainActor private static func runServiceRecoveryChecks(_ suite: TestSuite) {
        let domain = "com.vitruviansoftware.vitruvian.tests.fan-control-service-recovery"
        let defaults = ScratchDefaults.suite(named: domain)!
        defaults.removePersistentDomain(forName: domain)
        defer { defaults.removePersistentDomain(forName: domain) }

        let box = ServiceBox(defaults: defaults)
        let manual = FanControlConfiguration.manual(level: 100)
        var storedResume: String? { defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) }

        func reset(resume: Bool = true, stored: FanControlConfiguration? = manual, recovery: Bool = false) {
            defaults.removePersistentDomain(forName: domain)
            defaults.set(true, forKey: AppFeature.fanControl.availabilityKey)
            defaults.set(resume, forKey: DefaultsKey.fanControlResume)
            defaults.set(recovery, forKey: DefaultsKey.fanControlRecoveryNeeded)
            defaults.set(FanControlMode.manual.rawValue, forKey: DefaultsKey.fanControlMode)
            if let stored {
                defaults.set(FanControlConfiguration.encodeResume(stored),
                             forKey: DefaultsKey.fanControlResumeConfiguration)
            }
            box.available = true
            box.accessState = .enabled
            box.unregisterCalls = 0
            box.events = []
            box.relaunch()
        }

        var active = FanControlSnapshot.empty
        active.isCooling = true
        active.configuration = manual

        for reason: FanControlStopReason? in [.hardwareChanged, .temperatureUnavailable, .thermalPressure,
                                               .recovery, .appDisconnected, .timeLimit, nil, .heartbeatLost] {
            reset()
            box.proxy.statusResponse = .success(active)
            box.service.applyConfiguration(manual)
            var stopped = FanControlSnapshot.empty
            stopped.stopReason = reason
            box.proxy.statusResponse = .success(stopped)
            box.service.poll()
            box.service.requestStatus()
            suite.expect(box.proxy.heartbeats == 1 && box.service.scheduledResumeDelays.count == (reason == .heartbeatLost ? 1 : 0)
                            && (box.service.interruption != nil) == (reason != .heartbeatLost),
                         "polling a stopped service session twice honors its reason and schedules at most once")
        }

        for keepControl in [false, true] {
            reset(resume: keepControl, stored: nil)
            let controller = HelperController()
            controller.activeConfiguration = manual
            box.controller = controller
            box.service.applyConfiguration(manual)
            controller.heartbeatTimedOut()
            box.activeTimer?.fire()
            suite.expect(controller.restores == 1 && !controller.isRecovering
                            && box.service.snapshot.stopReason == .heartbeatLost && box.service.interruptedStop == nil
                            && !box.service.awaitingSystemControl && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                         "a handoff that succeeds on the first watchdog attempt needs no further confirmation")
            suite.expect(box.service.scheduledResumeDelays == (keepControl ? [FanControlResumePolicy.retryDelays[0]] : [])
                            && box.service.interruption == (keepControl ? nil : .stopped(.heartbeatLost))
                            && FanControlConfiguration.decodeResume(storedResume ?? "") == (keepControl ? manual : nil),
                         "a confirmed heartbeat loss preserves the usual opt-in retry and the selected configuration")
        }

        var stopped = FanControlSnapshot.empty
        stopped.stopReason = .heartbeatLost
        var customCurve = FanControlConfiguration.defaultCurve
        customCurve.sensor = .hottestGPU
        let selection = FanControlConfiguration.curve([customCurve])
        let storedCurves = FanControlConfiguration.encodeCurves([customCurve])
        var running = active
        running.configuration = selection
        for panelOpen in [false, true] {
            reset(resume: !panelOpen, stored: nil)
            box.service.panelIsVisible = panelOpen
            defaults.set(FanControlMode.curve.rawValue, forKey: DefaultsKey.fanControlMode)
            defaults.set(storedCurves, forKey: DefaultsKey.fanControlCurves)
            defaults.set(65, forKey: DefaultsKey.fanControlCoolingLevel)
            box.proxy.statusResponse = .success(running)
            box.service.applyConfiguration(selection)
            box.proxy.statusResponse = .failure(.controlFailed, snapshot: stopped)
            box.service.poll()
            var readTicks: [Int] = []
            for tick in 1...32 {
                let reads = box.proxy.statusReads
                box.service.poll()
                if box.proxy.statusReads > reads { readTicks.append(tick) }
            }
            let gaps = zip(readTicks.dropFirst(), readTicks).map { $0.0 - $0.1 }
            suite.expect(readTicks.count >= 3 && readTicks.count < 10 && (gaps.last ?? 0) > (gaps.first ?? 0),
                         "repeated unconfirmed handoffs back off between status checks")
            suite.expect(box.proxy.writes == [selection] && box.proxy.heartbeats == 1 && storedResume == nil
                            && defaults.bool(forKey: DefaultsKey.fanControlResume) == !panelOpen
                            && box.service.isWorking && box.service.isTimerRunning
                            && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                         "a failed heartbeat handoff keeps polling for automatic control through another failed read")
            if panelOpen {
                box.proxy.statusResponse = .success(active) // An unrelated active session during recovery.
                box.service.requestStatus()
                let exitingTimer = box.activeTimer
                box.proxy.holdNextStatus = true
                box.service.requestStatus()
                box.service.restoreBeforeTerminationIfNeeded()
                box.proxy.statusResponse = .success(.empty)
                let late = box.proxy.heldStatus
                box.proxy.heldStatus = nil
                late?()
                suite.expect(late != nil && box.service.requestInFlight == nil && exitingTimer?.invalidated == true
                                && box.connectionDropped && box.proxy.restores == 0
                                && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                                && box.service.interruptedStop == stopped.stopReason?.rawValue,
                             "quitting while another session is active only closes the client, and a late idle reply preserves the handoff markers")
                box.relaunch() // Preserve only the preferences across relaunch.
                box.service.panelIsVisible = true
                box.accessState = .requiresApproval
                box.service.recoverIfNeeded()
                box.service.workspaceWillSleep()
                box.service.workspaceDidWake()
                box.service.applyConfiguration(manual)
                for _ in 0..<8 { box.service.poll() }
                suite.expect(box.proxy.statusReads == 0 && box.proxy.restores == 0,
                             "a relaunched client without approval waits without contacting the helper")
                box.accessState = .enabled
                box.proxy.holdNextStatus = true
                box.service.requestStatus()
                for _ in 0..<60 { box.service.poll() }
                suite.expect(box.proxy.statusReads == 1 && box.service.requestInFlight != nil, "polling leaves the in-flight status request alone")
                box.proxy.statusResponse = .success(active) // An unrelated session now controls the fans.
                let reply = box.proxy.heldStatus
                box.proxy.heldStatus = nil
                reply?()
                defaults.set(false, forKey: DefaultsKey.fanControlResume)
                box.service.resumePreferenceDidChange()
                defaults.set(true, forKey: DefaultsKey.fanControlResume)
                box.service.resumePreferenceDidChange()
                box.proxy.statusResponse = nil
                box.service.requestStatus()
                box.service.retryResume()
                suite.expect(box.proxy.writes.isEmpty && box.proxy.heartbeats == 0
                                && box.proxy.restores == 0 && !box.events.contains("authorize")
                                && storedResume == nil && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                             "relaunch, missing approval, sleep and an external session cannot interrupt the pending handoff")
            }
            let priorWrites = box.proxy.writes
            let readsBeforeConfirmation = box.proxy.statusReads
            box.proxy.statusResponse = .success(.empty)
            for _ in 0..<120 { box.service.poll() }
            if !panelOpen {
                suite.expect(box.proxy.statusReads == readsBeforeConfirmation + 1 && !box.service.isTimerRunning,
                             "the first idle confirmation stops all closed-panel status polling")
            }
            box.service.requestStatus() // Duplicate idle telemetry.
            box.service.workspaceDidWake()
            box.service.retryResume()
            suite.expect(box.service.snapshot == .empty && box.service.interruption == .stopped(.heartbeatLost)
                            && !box.service.isWorking && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                            && box.proxy.writes == priorWrites && box.service.scheduledResumeDelays.isEmpty,
                         "confirmed automatic control ends the wait without reapplying the failed curve on a later wake")
            suite.expect(storedResume == nil && defaults.bool(forKey: DefaultsKey.fanControlResume)
                            && defaults.string(forKey: DefaultsKey.fanControlMode) == FanControlMode.curve.rawValue
                            && defaults.string(forKey: DefaultsKey.fanControlCurves) == storedCurves
                            && defaults.integer(forKey: DefaultsKey.fanControlCoolingLevel) == 65,
                         "loss of session consent preserves the user's selected mode, curves, manual speed and resume setting")
            box.proxy.statusResponse = .failure(.controlFailed)
            box.service.applyConfiguration(selection)
            suite.expect(box.proxy.restores == 1 && !box.service.awaitingSystemControl && storedResume == nil
                            && box.service.interruptedStop == FanControlStopReason.heartbeatLost.rawValue
                            && box.service.interruption == .stopped(.heartbeatLost),
                         "a refused explicit application uses the ordinary restore path without granting new resume consent")
            box.proxy.statusResponse = .success(running)
            box.service.applyConfiguration(selection)
            suite.expect(box.proxy.writes == priorWrites + [selection, selection] && box.service.snapshot.isCooling && box.service.interruptedStop == nil
                            && FanControlConfiguration.decodeResume(storedResume ?? "") == selection,
                         "a new explicit application works once the system handoff has been confirmed")
        }
        for restored in [true, false] {
            reset(stored: nil)
            box.proxy.statusResponse = .success(active)
            box.service.applyConfiguration(manual)
            box.proxy.holdRestore = true
            box.service.workspaceWillSleep()
            box.service.workspaceWillSleep()
            let reply = box.proxy.heldRestore
            box.proxy.heldRestore = nil
            box.proxy.statusResponse = restored ? .success(.empty) : .failure(.controlFailed, snapshot: stopped)
            reply?()
            if restored { box.proxy.statusResponse = .success(active) }
            box.service.workspaceDidWake()
            suite.expect(reply != nil && box.proxy.restores == 1 && box.service.isWorking == !restored && (storedResume != nil) == restored
                            && box.service.scheduledResumeDelays.isEmpty
                            && box.proxy.writes == (restored ? [manual, manual] : [manual]),
                         "duplicate sleep notifications preserve the first restore reply and only a successful handoff resumes on wake")
        }
        reset(stored: nil)
        box.proxy.statusResponse = .success(active)
        box.service.applyConfiguration(manual)
        let ownedConnection = box.service.activeTestConnectionID ?? box.service.openTestConnection()
        let exitingService = box.service
        let ownedTimer = box.activeTimer
        box.onDropConnection = { [weak exitingService] in
            exitingService?.loseTestConnection(ownedConnection)
        }
        box.proxy.holdNextStatus = true
        box.service.requestStatus()
        let lateReadAtExit = box.proxy.heldStatus
        box.proxy.heldStatus = nil
        box.proxy.statusResponse = .success(.empty)
        box.service.restoreBeforeTerminationIfNeeded()
        box.proxy.statusResponse = .success(stopped) // A late idle reply would otherwise schedule a heartbeat retry.
        lateReadAtExit?()
        ownedTimer?.fire()
        suite.expect(lateReadAtExit != nil && box.proxy.restores == 1 && box.connectionDropped
                        && ownedTimer?.invalidated == true && box.service.requestInFlight == nil && !box.service.awaitingSystemControl
                        && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded) && box.service.interruptedStop == nil
                        && FanControlConfiguration.decodeResume(storedResume ?? "") == manual
                        && box.service.scheduledResumeDelays.isEmpty && box.proxy.heartbeats == 0 && box.proxy.writes == [manual],
                     "intentional termination restores once and ignores synchronous invalidation and a late status without revoking consent")

        for failureDuringRemoval in [false, true] {
            for reenable in [false, true] {
                reset(stored: nil)
                defaults.set(FanControlService.helperVersion, forKey: DefaultsKey.fanControlHelperVersion)
                box.proxy.statusResponse = .success(active)
                box.service.applyConfiguration(manual)
                box.proxy.statusResponse = .failure(.controlFailed, snapshot: stopped)
                if !failureDuringRemoval { box.service.heartbeat() }
                box.available = false
                box.service.syncWithPreferences()
                suite.expect(box.service.awaitingSystemControl && storedResume == nil && box.unregisterCalls == 0
                                && box.service.interruptedStop == stopped.stopReason?.rawValue && box.service.isTimerRunning && box.service.isWorking,
                             "removing the feature waits for confirmed automatic control even when its own restore first fails")
                if reenable {
                    box.available = true
                    box.service.syncWithPreferences()
                }
                box.proxy.statusResponse = .success(.empty)
                box.service.requestStatus()
                box.service.requestStatus()
                suite.expect(!box.service.awaitingSystemControl && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                                && box.unregisterCalls == (reenable ? 0 : 1) && box.proxy.restores == (failureDuringRemoval ? 1 : 0)
                                && defaults.string(forKey: DefaultsKey.fanControlHelperVersion) == (reenable ? FanControlService.helperVersion : nil),
                             "duplicate status confirmations preserve the registration only when the feature was reenabled")
            }
        }
        for panelOpen in [false, true] {
            reset(resume: panelOpen, stored: nil)
            checkCardFeedback(suite, box: box, scenario: .sensorStop(panelOpen: panelOpen))
        }
        for scenario: CardScenario in [.applyAvailability(.manual), .applyAvailability(.curve),
                                       .activeConnectionLost(statusInFlight: false), .activeConnectionLost(statusInFlight: true),
                                       .failedFirstApply, .acceptedApplyReplyLost(sleepDuringApply: false),
                                       .acceptedApplyReplyLost(sleepDuringApply: true), .confirm(.missingReason),
                                       .confirm(.unobservedSession), .confirm(.knownReason)] {
            reset(stored: nil)
            checkCardFeedback(suite, box: box, scenario: scenario)
        }
        reset()
    }

    private enum Confirmation { case missingReason, unobservedSession, knownReason }
    private enum CardScenario {
        case sensorStop(panelOpen: Bool), failedFirstApply, acceptedApplyReplyLost(sleepDuringApply: Bool), confirm(Confirmation)
        case activeConnectionLost(statusInFlight: Bool), applyAvailability(FanControlMode)
    }

    @MainActor private static func checkCardFeedback(_ suite: TestSuite, box: ServiceBox, scenario: CardScenario) {
        let defaults = box.defaults
        _ = NSApplication.shared
        let attribute = "AXEnhancedUserInterface"
        let getter = NSSelectorFromString("accessibilityAttributeValue:")
        let setter = NSSelectorFromString("accessibilitySetValue:forAttribute:")
        let previous = NSApp.perform(getter, with: attribute)?.takeUnretainedValue() as? NSNumber ?? false
        NSApp.perform(setter, with: true, with: attribute)
        defer { NSApp.perform(setter, with: previous, with: attribute) }
        let window = NSWindow(contentRect: NSRect(x: -10000, y: -10000, width: 340, height: 420),
                              styleMask: [], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.contentView = nil; window.close() }
        let strings = FanControlFeatureStrings.enUS
        func texts(_ node: AnyObject) -> [(id: String?, text: String)] {
            let value = NSSelectorFromString("accessibilityValue")
            if node.accessibilityRole?() == .staticText, let object = node as? NSObject,
               object.responds(to: value), let text = object.perform(value)?.takeUnretainedValue() as? String {
                return [(node.accessibilityIdentifier?(), text)]
            }
            return (node.accessibilityChildren?() ?? []).flatMap { texts($0 as AnyObject) }
        }
        var mode: Binding<FanControlMode> {
            FanControlSection.modeBinding(
                modeRaw: Binding(
                    get: { defaults.string(forKey: DefaultsKey.fanControlMode) ?? FanControlMode.system.rawValue },
                    set: { defaults.set($0, forKey: DefaultsKey.fanControlMode) }
                ),
                forgetResume: { box.service.forgetResume() }
            )
        }
        func renderCard(apply: ((FanControlConfiguration) -> Void)? = nil) -> NSHostingView<FanControlCardContent> {
            let card = FanControlCardContent(
                strings: strings, betaLabel: "Beta", snapshot: box.service.snapshot, fallbackFanSpeeds: [],
                accessState: box.service.accessState, error: box.service.error, isWorking: box.service.isWorking,
                systemControlUnconfirmed: box.service.awaitingSystemControl, interruption: box.service.interruption,
                mode: mode, coolingLevel: .constant(defaults.object(forKey: DefaultsKey.fanControlCoolingLevel) as? Int ?? 100),
                curves: .constant([FanControlConfiguration.defaultCurve]),
                resume: .constant(defaults.bool(forKey: DefaultsKey.fanControlResume)),
                temperatureUnit: .celsius, authorize: {},
                applyConfiguration: apply ?? { box.service.applyConfiguration($0) },
                stopCooling: { box.service.returnToSystem() }
            )
            let host: NSHostingView<FanControlCardContent>
            if let mounted = window.contentView as? NSHostingView<FanControlCardContent> {
                host = mounted
                host.rootView = card
            } else {
                host = NSHostingView(rootView: card)
                window.contentView = host
            }
            host.layoutSubtreeIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.05))
            return host
        }
        func button(labeled label: String, in node: AnyObject) -> AnyObject? {
            if node.accessibilityRole?() == .button, node.accessibilityLabel?() == label { return node }
            for child in node.accessibilityChildren?() ?? [] {
                if let match = button(labeled: label, in: child as AnyObject) { return match }
            }
            return nil
        }
        func expectFeedback(status: String, message: String?, _ context: String) {
            let warnings = [strings.temperatureUnavailable, strings.safetyStopped, strings.failed, strings.applyFailed,
                            strings.helperUnavailable, strings.awaitingSystemControl, strings.alreadyControlled]
            let rendered = texts(renderCard())
            let headers = rendered.filter { $0.id == "fanControl.status" }.map { $0.text }
            let messages = rendered.map { $0.text }.filter(warnings.contains)
            suite.expect(headers == [status] && messages == (message.map { [$0] } ?? []),
                         "\(context): got headers \(headers), messages \(messages)")
        }
        func pollUntilStatusRead() {
            let previousReads = box.proxy.statusReads
            for _ in 0..<60 {
                box.activeTimer?.fire()
                if box.proxy.statusReads > previousReads { break }
            }
            suite.expect(box.proxy.statusReads == previousReads + 1,
                         "the scheduled timer polls the helper while waiting for confirmation")
        }

        let panelOpen: Bool
        switch scenario {
        case .applyAvailability(let selection):
            mode.wrappedValue = selection
            defaults.set(65, forKey: DefaultsKey.fanControlCoolingLevel)
            let controller = HelperController()
            let active = controller.statusResponse()
            let manual = selection == .manual
            let label = manual ? strings.applyManual : strings.applyCurve
            let configuration = manual ? FanControlConfiguration.manual(level: 65) : .curve([FanControlConfiguration.defaultCurve])
            func expectApply(enabled: Bool, _ context: String) {
                var applications: [FanControlConfiguration] = []
                let host = renderCard { applications.append($0) }
                guard let apply = button(labeled: label, in: host) else {
                    suite.expect(false, "\(label) is missing \(context)")
                    return
                }
                suite.expect(apply.isAccessibilityEnabled?() == enabled, "\(label) reports the wrong availability \(context)")
                _ = apply.accessibilityPerformPress?()
                RunLoop.main.run(until: Date().addingTimeInterval(0.05))
                suite.expect(applications == (enabled ? [configuration] : []), "\(label) dispatched \(applications) \(context)")
            }
            box.controller = controller
            box.service.applyConfiguration(configuration)
            expectApply(enabled: true, "during normal control")
            controller.restoreResults = [false]
            _ = controller.performRestore(reason: nil)
            box.activeTimer?.fire()
            // A relaunched service remembers the pending handoff independently of isWorking.
            box.relaunch()
            box.proxy.statusResponse = active
            box.service.requestStatus()
            suite.expect(box.service.awaitingSystemControl && !box.service.isWorking, "the card awaits confirmation with no work in flight")
            expectApply(enabled: false, "while system control is unconfirmed")
            controller.restoreResults = [true]
            _ = controller.performRestore(reason: nil)
            box.controller = controller
            box.service.requestStatus()
            expectApply(enabled: true, "after confirmed automatic control")
            box.proxy.holdNextApply = true
            box.service.applyConfiguration(configuration)
            expectApply(enabled: false, "while a request is in progress")
            let held = box.proxy.heldApply
            box.proxy.heldApply = nil
            held?()
            var blind = active.snapshot
            blind.temperatures = []
            box.controller = nil
            box.proxy.statusResponse = .success(blind)
            box.service.requestStatus()
            expectApply(enabled: manual, "without a curve sensor")
            return
        case .activeConnectionLost(let statusInFlight):
            checkActiveConnectionLoss(suite, box: box, statusInFlight: statusInFlight, expect: expectFeedback, poll: pollUntilStatusRead)
            return
        case .failedFirstApply:
            checkFailedFirstApply(suite, box: box, mode: mode, expect: expectFeedback, poll: pollUntilStatusRead)
            return
        case .acceptedApplyReplyLost(let sleepDuringApply):
            checkLostApplyReply(suite, box: box, sleepDuringApply: sleepDuringApply, expect: expectFeedback, poll: pollUntilStatusRead)
            return
        case .confirm(let source):
            checkConfirmation(suite, box: box, source: source, expect: expectFeedback, poll: pollUntilStatusRead)
            return
        case .sensorStop(let open):
            panelOpen = open
        }

        let controller = HelperController()
        let curves = [FanControlConfiguration.defaultCurve]
        let curve = FanControlConfiguration.curve(curves)
        let manual = FanControlConfiguration.manual(level: 65)
        controller.activeConfiguration = curve
        controller.restoreResults = [false, true]
        box.controller = controller
        let active = controller.statusResponse().snapshot
        defaults.set(FanControlConfiguration.encodeCurves(curves), forKey: DefaultsKey.fanControlCurves)
        defaults.set(65, forKey: DefaultsKey.fanControlCoolingLevel)
        mode.wrappedValue = .curve
        box.service.panelIsVisible = true
        box.proxy.holdNextApply = true
        box.service.applyConfiguration(curve)
        expectFeedback(status: strings.systemControl, message: nil,
                       "an initial Apply keeps the last status while waiting for the controller")
        let applied = box.proxy.heldApply
        box.proxy.heldApply = nil
        applied?()
        suite.expect(applied != nil && box.service.snapshot.isCooling && box.service.isTimerRunning,
                     "an accepted curve starts the scheduled heartbeat")
        box.service.panelIsVisible = panelOpen
        box.service.stopIdleWorkIfPossible()

        controller.temperatures = []
        controller.watchdogTick()
        box.activeTimer?.fire()
        suite.expect(controller.isRecovering && controller.lastStopReason == .temperatureUnavailable
                        && box.proxy.heartbeats == 1 && box.service.awaitingSystemControl
                        && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                     "the watchdog's failed restore enters confirmation through the scheduled heartbeat")
        expectFeedback(status: strings.controlUnconfirmed, message: strings.awaitingSystemControl,
                       "a stopped sensor cannot announce system control before the helper confirms it")
        box.service.applyConfiguration(manual)
        suite.expect(box.proxy.writes == [curve] && box.service.scheduledResumeDelays.isEmpty,
                     "a pending handoff allows neither a manual write nor a retry")
        box.controller = nil // A transport failure between two helper replies.
        pollUntilStatusRead()
        expectFeedback(status: strings.controlUnconfirmed, message: strings.helperUnavailable,
                       "losing the helper during recovery leaves the status unconfirmed")

        if panelOpen {
            box.controller = HelperController() // Another active session.
            pollUntilStatusRead()
            expectFeedback(status: strings.controlUnconfirmed, message: strings.awaitingSystemControl,
                           "an unrelated active session does not confirm our handoff")
            box.service.restoreBeforeTerminationIfNeeded()
            box.relaunch()
            box.service.panelIsVisible = true
            box.service.recoverIfNeeded()
            expectFeedback(status: strings.controlUnconfirmed, message: strings.awaitingSystemControl,
                           "relaunching remembers the pending handoff before a new helper reply")
        }
        controller.watchdogTick()
        box.controller = controller
        pollUntilStatusRead()
        let stopped = controller.statusResponse().snapshot
        suite.expect(!controller.isRecovering && !controller.marker && !box.service.awaitingSystemControl
                        && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                        && box.service.snapshot == stopped && stopped.stopReason == .temperatureUnavailable,
                     "the timer observes the controller's successful restore with its original stop reason")
        expectFeedback(status: strings.systemControl, message: strings.temperatureUnavailable,
                       "the card explains the sensor stop once restoration succeeds")
        suite.expect(defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) == nil
                        && defaults.bool(forKey: DefaultsKey.fanControlResume) == panelOpen
                        && defaults.string(forKey: DefaultsKey.fanControlCurves) == FanControlConfiguration.encodeCurves(curves)
                        && defaults.integer(forKey: DefaultsKey.fanControlCoolingLevel) == 65
                        && mode.wrappedValue == .curve && box.service.scheduledResumeDelays.isEmpty,
                     "a failed session keeps the user's choices without authorizing another write")
        if !panelOpen {
            suite.expect(!box.service.isTimerRunning && box.connectionDropped,
                         "confirmation stops closed-panel polling when resume is off")
            box.service.panelIsVisible = true
            box.controller = nil
            var idle = stopped
            idle.stopReason = nil // A newly started helper has no prior stop.
            box.proxy.statusResponse = .success(idle)
            box.service.requestStatus()
            expectFeedback(status: strings.systemControl, message: strings.temperatureUnavailable,
                           "reopening after the helper exits preserves the sensor cause without a retry")
        }

        let rawSnapshot = box.service.snapshot
        mode.wrappedValue = .system
        expectFeedback(status: strings.systemControl, message: nil,
                       "selecting System immediately dismisses the confirmed stop")
        suite.expect(box.service.snapshot == rawSnapshot, "selecting System preserves the helper's actual snapshot")
        for _ in 0..<2 {
            box.service.requestStatus()
            expectFeedback(status: strings.systemControl, message: nil,
                           "idle replies after dismissal do not redisplay the old sensor stop")
            suite.expect(box.service.snapshot == rawSnapshot, "dismissing the diagnosis preserves the helper's snapshot")
        }
        box.relaunch() // Keep only the preferences after dismissing the confirmed handoff.
        box.service.panelIsVisible = true
        _ = box.service.openTestConnection()
        box.service.recoverIfNeeded()
        expectFeedback(status: strings.systemControl, message: nil,
                       "relaunching does not resurrect the dismissed diagnosis before the first status reply")
        box.controller = controller
        box.service.requestStatus()
        expectFeedback(status: strings.systemControl, message: nil,
                       "the helper's old sensor stop stays dismissed after relaunch")
        suite.expect(!box.service.awaitingSystemControl && box.proxy.writes.isEmpty && box.service.scheduledResumeDelays.isEmpty
                        && box.service.resumableConfiguration == nil
                        && defaults.bool(forKey: DefaultsKey.fanControlResume) == panelOpen
                        && mode.wrappedValue == .system,
                     "relaunching preserves the user's choice without retrying control")
        box.controller = nil
        box.proxy.statusResponse = .failure(.controlFailed)
        box.service.requestStatus()
        box.proxy.statusResponse = .success(stopped)
        box.service.requestStatus()
        expectFeedback(status: strings.systemControl, message: nil,
                       "a failed read between idle replies does not turn the old reason into a new stop")

        if !panelOpen {
            var laterStop = stopped
            laterStop.stopReason = .hardwareChanged
            box.proxy.statusResponse = .success(laterStop)
            box.service.requestStatus()
            expectFeedback(status: strings.systemControl, message: strings.safetyStopped,
                           "a different reported cause retires the dismissed sensor diagnosis")
            box.relaunch()
            box.service.recoverIfNeeded()
            expectFeedback(status: strings.systemControl, message: nil,
                           "relaunch does not resurrect the retired cause of the failed handoff")
            box.proxy.statusResponse = .success(laterStop)
            box.service.requestStatus()
            suite.expect(box.service.interruptedStop != nil && box.service.resumableConfiguration == nil
                            && defaults.string(forKey: DefaultsKey.fanControlDismissedStop) == nil,
                         "retiring the old diagnosis preserves the requirement for a new manual Apply")
        }
        mode.wrappedValue = .manual
        var manuallyControlled = active
        manuallyControlled.configuration = manual
        manuallyControlled.coolingLevel = 65
        box.proxy.statusResponse = .success(manuallyControlled)
        let previousWrites = box.proxy.writes
        let pressed = button(labeled: strings.applyManual, in: renderCard())?.accessibilityPerformPress?() ?? false
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        suite.expect(pressed && box.proxy.writes == previousWrites + [manual] && box.service.interruptedStop == nil
                        && FanControlConfiguration.decodeResume(defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) ?? "")
                            == (panelOpen ? manual : nil),
                     "an explicit manual Apply starts a fresh session and respects the resume preference")
        expectFeedback(status: "\(strings.manualControl) · 65%", message: nil,
                       "the card shows the newly accepted manual speed")
        guard panelOpen else { return }

        func runCurveUntilStop(_ reason: FanControlStopReason) {
            mode.wrappedValue = .curve
            box.proxy.statusResponse = .success(active)
            box.service.applyConfiguration(curve)
            var interrupted = stopped
            interrupted.stopReason = reason
            box.proxy.statusResponse = .success(interrupted)
            box.activeTimer?.fire()
        }
        runCurveUntilStop(.temperatureUnavailable)
        expectFeedback(status: strings.systemControl, message: strings.temperatureUnavailable,
                       "a new curve session reports the same sensor stop again")
        mode.wrappedValue = .system
        let otherClient = UUID()
        let otherApply = controller.applyConfiguration(session: otherClient, configuration: manual)
        let interrupted = controller.performRestore(reason: .thermalPressure)
        suite.expect(otherApply.succeeded && interrupted && controller.lastStopReason == .thermalPressure,
                     "a later session genuinely stops for a different reason")
        box.controller = controller
        box.service.requestStatus()
        expectFeedback(status: strings.systemControl, message: strings.safetyStopped,
                       "an idle reply reporting a different cause still explains the stop")
        controller.temperatures = [.init(source: .hottestSoC, celsius: 60)]
        let otherCurve = controller.applyConfiguration(session: otherClient, configuration: curve)
        controller.temperatures = []
        controller.watchdogTick()
        suite.expect(otherCurve.succeeded && controller.lastStopReason == .temperatureUnavailable,
                     "the watchdog detects a new loss of the same sensor")
        box.service.requestStatus()
        expectFeedback(status: strings.systemControl, message: strings.temperatureUnavailable,
                       "after a different stop, the same sensor can be reported again")
        box.relaunch()
        box.service.panelIsVisible = true
        box.service.recoverIfNeeded()
        box.controller = controller
        box.service.requestStatus()
        expectFeedback(status: strings.systemControl, message: strings.temperatureUnavailable,
                       "relaunch does not dismiss the new sensor stop that followed a different diagnosis")
        box.controller = nil
        runCurveUntilStop(.hardwareChanged)
        expectFeedback(status: strings.systemControl, message: strings.safetyStopped,
                       "a safety stop also explains why a kept curve stopped")
        box.service.workspaceDidWake()
        for _ in 0...FanControlResumePolicy.retryDelays.count { box.service.resumeDidFail(.controlFailed) }
        box.proxy.statusResponse = .success(stopped)
        box.service.requestStatus()
        expectFeedback(status: strings.systemControl, message: strings.failed,
                       "a later exhausted resume takes precedence over the helper's last stop")
    }

    @MainActor private static func checkFailedFirstApply(_ suite: TestSuite, box: ServiceBox, mode: Binding<FanControlMode>,
                                                         expect: (String, String?, String) -> Void,
                                                         poll: () -> Void) {
        let defaults = box.defaults
        let strings = FanControlFeatureStrings.enUS
        let manual = FanControlConfiguration.manual(level: 65)
        let controller = HelperController()
        controller.isCooling = false
        controller.owner = nil
        controller.coolingLevel = nil
        controller.activeConfiguration = nil
        controller.marker = false
        controller.hardwareIsManual = false
        controller.writeUnsafe = true
        controller.restoreResults = [false]
        let session = UUID()
        box.proxy.onApply = { [unowned box] configuration in
            box.proxy.statusResponse = controller.applyConfiguration(session: session, configuration: configuration)
        }
        box.proxy.onRestore = { [unowned box] in
            let restored = controller.performRestore(reason: nil)
            let snapshot = controller.currentSnapshot()
            box.proxy.statusResponse = restored ? .success(snapshot) : .failure(.controlFailed, snapshot: snapshot)
        }
        box.service.applyConfiguration(manual)
        suite.expect(controller.isRecovering && controller.hardwareIsManual && controller.marker
                        && controller.lastStopReason == .recovery && box.service.awaitingSystemControl && box.service.isWorking
                        && box.proxy.restores == 0
                        && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded) && box.service.isTimerRunning,
                     "the first Apply can leave hardware changed and recovery pending without an earlier accepted session")
        expect(strings.controlUnconfirmed, strings.awaitingSystemControl,
               "a partial first Apply reports unconfirmed system control")
        box.service.applyConfiguration(manual)
        box.service.workspaceDidWake()
        suite.expect(box.proxy.writes == [manual] && box.service.scheduledResumeDelays.isEmpty,
                     "an unconfirmed first Apply blocks another write and an automatic resume")
        box.controller = controller
        poll()
        expect(strings.controlUnconfirmed, strings.awaitingSystemControl,
               "the timer keeps observing a failed first Apply while the controller is recovering")
        controller.restoreResults = [true]
        controller.watchdogTick()
        poll()
        suite.expect(!controller.isRecovering && !controller.hardwareIsManual
                        && !box.service.awaitingSystemControl && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                        && box.service.snapshot.stopReason == .recovery && box.proxy.writes == [manual],
                     "only a confirmed return to automatic control completes recovery after a failed first Apply")
        expect(strings.systemControl, strings.safetyStopped, "the confirmed first-Apply recovery keeps its diagnosis")

        // The helper can repeat .recovery from the previous stop even after this attempt restores successfully.
        mode.wrappedValue = .system
        expect(strings.systemControl, nil, "selecting System dismisses the old recovery")
        mode.wrappedValue = .manual
        box.controller = nil
        box.service.applyConfiguration(manual)
        suite.expect(!controller.hardwareIsManual && !controller.isRecovering && box.service.awaitingSystemControl
                        && box.proxy.restores == 0,
                     "a refusal repeating recovery waits for a fresh status without requesting another restore")
        let reopened = FanControlService(environment: .init(defaults: defaults, featureAvailable: { true }, accessState: { .enabled }))
        suite.expect(reopened.awaitingSystemControl && reopened.interruption == .applyFailed,
                     "relaunch during confirmation remembers the new refusal instead of the old dismissal")
        box.controller = controller
        poll()
        suite.expect(!controller.isRecovering && !controller.marker && box.service.snapshot.stopReason == .recovery
                        && !box.service.awaitingSystemControl && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                        && box.proxy.restores == 0,
                     "current idle telemetry confirms a refusal that repeated the previous recovery")
        expect(strings.systemControl, strings.applyFailed, "a new refused Apply explains its own failure after confirmation")

        mode.wrappedValue = .system
        mode.wrappedValue = .manual
        controller.restoreResults = [false, true]
        controller.failNextRPMRead = true
        controller.writeUnsafe = true
        box.controller = nil
        box.service.applyConfiguration(manual)
        suite.expect(box.service.snapshot.fans.isEmpty && box.service.awaitingSystemControl,
                     "a failed RPM read leaves the repeated reason unverified until the next status")
        box.controller = controller
        poll()
        controller.watchdogTick()
        poll()
        box.service.requestStatus()
        expect(strings.systemControl, strings.applyFailed,
               "later recovery telemetry cannot revive the dismissed reason after the refused Apply returned no RPM")

        mode.wrappedValue = .system
        mode.wrappedValue = .manual
        controller.restoreResults = [false, true]
        controller.writeUnsafe = true
        box.controller = nil
        box.service.applyConfiguration(manual)
        suite.expect(box.service.snapshot.fans.contains(where: \.isManuallyControlled) && box.service.awaitingSystemControl,
                     "the refused Apply itself reports a manual fan during the new recovery")
        controller.watchdogTick()
        box.controller = controller
        poll()
        expect(strings.systemControl, strings.safetyStopped,
               "a new recovery identified by the refused Apply can report the same stop after confirmation")
    }

    @MainActor private static func checkActiveConnectionLoss(_ suite: TestSuite, box: ServiceBox, statusInFlight: Bool,
                                                            expect: (String, String?, String) -> Void,
                                                            poll: () -> Void) {
        let defaults = box.defaults
        let strings = FanControlFeatureStrings.enUS
        let controller = HelperController()
        controller.isCooling = false
        controller.owner = nil
        controller.activeConfiguration = nil
        controller.marker = false
        controller.hardwareIsManual = false
        let sessionA = UUID()
        let sessionB = UUID()
        var rule = FanControlConfiguration.defaultCurve
        rule.sensor = .hottestCPU
        controller.temperatures = [.init(source: .hottestCPU, celsius: 60)]
        let curve = FanControlConfiguration.curve([rule])
        let storedCurves = FanControlConfiguration.encodeCurves([rule])
        defaults.set(storedCurves, forKey: DefaultsKey.fanControlCurves)
        defaults.set(FanControlMode.curve.rawValue, forKey: DefaultsKey.fanControlMode)
        defaults.set(65, forKey: DefaultsKey.fanControlCoolingLevel)

        let previous = box.service.openTestConnection()
        let connection = box.service.openTestConnection()
        box.proxy.onApply = { [unowned box] choice in
            box.proxy.statusResponse = controller.applyConfiguration(session: sessionA, configuration: choice)
        }
        box.service.applyConfiguration(curve)
        let active = controller.statusResponse()
        box.service.loseTestConnection(previous) // A late notification from the previous connection.
        suite.expect(box.service.activeTestConnectionID == connection && controller.owner == sessionA && active.succeeded
                        && active.snapshot.isCooling && box.service.snapshot == active.snapshot && !box.service.awaitingSystemControl
                        && box.service.resumableConfiguration == curve && box.service.isTimerRunning,
                     "an acknowledged Apply owns the fans and carries resume consent until its own connection breaks")
        if statusInFlight {
            box.proxy.holdNextStatus = true
            box.service.requestStatus()
        }
        let lateReply = box.proxy.heldStatus
        box.proxy.heldStatus = nil
        suite.expect((lateReply != nil) == statusInFlight && box.service.requestInFlight == (statusInFlight ? .read : nil),
                     "the connection breaks with the requested status-read state")
        controller.connectionClosed(sessionA)
        box.service.loseTestConnection(connection)
        suite.expect(box.service.requestInFlight == nil && box.service.awaitingSystemControl && box.service.isWorking
                        && controller.lastStopReason == .appDisconnected && !controller.isCooling
                        && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                        && defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) == nil,
                     "losing an acknowledged session immediately revokes resume consent and waits for system control")
        expect(strings.controlUnconfirmed, strings.helperUnavailable, "the card reports loss of the active connection")

        let manual = FanControlConfiguration.manual(level: 65)
        let secondApply = controller.applyConfiguration(session: sessionB, configuration: manual)
        suite.expect(secondApply.succeeded && controller.owner == sessionB && box.proxy.writes == [curve]
                        && box.proxy.restores == 0,
                     "B takes control before A sends another request")
        controller.heartbeatTimedOut()
        let stopped = controller.statusResponse()
        suite.expect(stopped.succeeded && !stopped.snapshot.isCooling && stopped.snapshot.stopReason == .heartbeatLost
                        && box.proxy.statusReads == (statusInFlight ? 1 : 0) && box.proxy.heartbeats == 0,
                     "B loses its heartbeat before A next polls the same helper")

        _ = box.service.openTestConnection()
        box.controller = controller
        box.proxy.holdNextStatus = true
        poll()
        let currentReply = box.proxy.heldStatus
        box.proxy.heldStatus = nil
        let pendingSnapshot = box.service.snapshot
        box.controller = nil
        box.proxy.statusResponse = active
        lateReply?()
        suite.expect(currentReply != nil && box.service.requestInFlight == .read && box.service.awaitingSystemControl
                        && box.service.snapshot == pendingSnapshot && box.service.error == .helperUnavailable,
                     "a late reply from A's lost connection cannot complete the current poll or change the diagnosis")
        box.controller = controller
        currentReply?()
        suite.expect(box.service.scheduledResumeDelays.isEmpty,
                     "B's stop must leave A without a retry, got delays \(box.service.scheduledResumeDelays)")
        expect(strings.systemControl, strings.failed, "confirmation does not attribute B's stop to A")
        box.service.requestStatus() // The idle helper still reports B's stop.
        box.service.workspaceDidWake()
        box.service.retryResume()
        suite.expect(!box.service.awaitingSystemControl && !box.service.isWorking && box.service.snapshot == stopped.snapshot
                        && box.service.interruption == .stopped(nil) && box.service.interruptedStop == ""
                        && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                        && defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) == nil
                        && defaults.bool(forKey: DefaultsKey.fanControlResume)
                        && defaults.string(forKey: DefaultsKey.fanControlMode) == FanControlMode.curve.rawValue
                        && defaults.string(forKey: DefaultsKey.fanControlCurves) == storedCurves
                        && defaults.integer(forKey: DefaultsKey.fanControlCoolingLevel) == 65,
                     "confirming A's handoff keeps only B's raw telemetry and preserves the user's settings")
        suite.expect(box.proxy.writes == [curve] && box.proxy.restores == 0 && box.proxy.heartbeats == 0
                        && box.service.scheduledResumeDelays.isEmpty,
                     "later status and wake perform no restore, write, heartbeat, or resume on behalf of A")
        expect(strings.systemControl, strings.failed, "after wake the card still shows no cause attributable to A")
    }

    @MainActor private static func checkLostApplyReply(_ suite: TestSuite, box: ServiceBox, sleepDuringApply: Bool,
                                                      expect: (String, String?, String) -> Void,
                                                      poll: () -> Void) {
        let defaults = box.defaults
        let strings = FanControlFeatureStrings.enUS
        let manual = FanControlConfiguration.manual(level: 65)
        let controller = HelperController()
        controller.isCooling = false
        controller.owner = nil
        controller.coolingLevel = nil
        controller.activeConfiguration = nil
        controller.marker = false
        controller.hardwareIsManual = false
        controller.restoreResults = [false, false, true]
        let session = UUID()
        let connection = box.service.openTestConnection()
        box.onDropConnection = {
            controller.connectionClosed(session)
        }
        var accepted: FanControlResponse?
        box.proxy.holdNextApply = true
        box.proxy.onApply = { [unowned box] configuration in
            accepted = controller.applyConfiguration(session: session, configuration: configuration)
            if !sleepDuringApply {
                controller.connectionClosed(session)
                box.service.loseTestConnection(connection)
            }
            box.proxy.statusResponse = nil
        }
        box.service.applyConfiguration(manual)
        if !sleepDuringApply {
            suite.expect(box.proxy.heldApply != nil && box.service.awaitingSystemControl && box.service.requestInFlight == nil,
                         "the closed connection starts confirmation even when the accepted Apply never replies")
            expect(strings.controlUnconfirmed, strings.helperUnavailable,
                   "connection loss immediately makes control unconfirmed before the Apply callback")
            box.proxy.heldApply = nil
        }
        if sleepDuringApply {
            box.service.applyConfiguration(manual)
            suite.expect(box.service.requestInFlight == .apply && controller.owner == session && !controller.isRecovering,
                         "the helper accepted the first Apply while the client still awaits its reply")
            suite.expect(box.proxy.writes == [manual], "a second Apply cannot supersede the unresolved write")
            box.service.workspaceWillSleep()
            let lateApply = box.proxy.heldApply
            box.proxy.heldApply = nil
            suite.expect(box.connectionDropped && lateApply != nil
                            && box.service.requestInFlight == nil && box.proxy.restores == 0 && controller.isRecovering,
                         "sleep closes only the pending Apply's connection and the helper restores its owner")
            box.proxy.statusResponse = accepted
            lateApply?()
            suite.expect(!box.service.snapshot.isCooling && box.service.requestInFlight == nil
                            && defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) == nil,
                         "the old accepted reply cannot reclaim the fans or grant resume consent after sleep")
            box.proxy.statusResponse = nil
        }
        suite.expect(accepted?.succeeded == true && accepted?.snapshot.configuration == manual
                        && accepted?.snapshot.isCooling == true && controller.isRecovering
                        && controller.hardwareIsManual && controller.lastStopReason == .appDisconnected
                        && box.service.awaitingSystemControl && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                        && box.service.isTimerRunning && box.proxy.restores == 0,
                     "losing an accepted Apply reply observes recovery without claiming or restoring the fans")
        poll() // Status is unavailable too.
        expect(strings.controlUnconfirmed, strings.helperUnavailable,
               "the card still awaits automatic control when neither Apply nor status replied")
        box.service.workspaceDidWake()
        box.service.retryResume()
        let writesBeforeRetry = box.proxy.writes
        box.proxy.onApply = nil
        box.service.applyConfiguration(manual)
        suite.expect(writesBeforeRetry == [manual] && box.proxy.writes == writesBeforeRetry
                        && box.proxy.restores == 0 && box.service.scheduledResumeDelays.isEmpty,
                     "no write, blind restore, or resume is allowed while the accepted request is unconfirmed")
        controller.watchdogTick()
        box.controller = controller
        poll()
        expect(strings.controlUnconfirmed, strings.awaitingSystemControl,
               "a failed watchdog restore still cannot confirm system control")
        controller.watchdogTick()
        poll()
        suite.expect(!controller.marker && !controller.hardwareIsManual
                        && !box.service.awaitingSystemControl && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                        && box.service.snapshot.stopReason == .appDisconnected && box.proxy.restores == 0
                        && defaults.string(forKey: DefaultsKey.fanControlResumeConfiguration) == nil,
                     "automatic telemetry ends the wait while preserving the helper's raw snapshot")
        expect(strings.systemControl, strings.failed, "a later status cannot attribute the lost request's stop reason")
    }

    @MainActor private static func checkConfirmation(_ suite: TestSuite, box: ServiceBox, source: Confirmation,
                                                    expect: (String, String?, String) -> Void,
                                                    poll: () -> Void) {
        let strings = FanControlFeatureStrings.enUS
        let controller = HelperController()
        let curve = FanControlConfiguration.curve([FanControlConfiguration.defaultCurve])
        controller.activeConfiguration = curve
        controller.restoreResults = source == .knownReason ? [false, true] : [true]
        box.controller = controller
        box.service.applyConfiguration(curve)
        controller.temperatures = []
        if source != .knownReason { controller.failNextRPMRead = true }
        controller.watchdogTick()
        box.activeTimer?.fire()
        suite.expect(box.service.awaitingSystemControl && controller.lastStopReason == .temperatureUnavailable
                        && box.service.snapshot.stopReason == (source == .knownReason ? .temperatureUnavailable : nil)
                        && box.service.error == .controlFailed,
                     "the first stopped heartbeat reports only the diagnosis available from hardware")
        expect(strings.controlUnconfirmed, strings.awaitingSystemControl,
               "the first failed reading waits for confirmation")

        switch source {
        case .missingReason:
            box.proxy.holdNextStatus = true
            box.service.requestStatus()
            let superseding = box.service.beginRequest()
            let obsolete = box.proxy.heldStatus
            box.proxy.heldStatus = nil
            obsolete?()
            suite.expect(obsolete != nil && box.service.awaitingSystemControl && box.service.interruptedStop == ""
                            && box.service.snapshot.stopReason == nil && box.service.requestInFlight != nil,
                         "a superseded status reply cannot add a cause to the pending handoff")
            _ = box.service.finishRequest(superseding, response: nil)
        case .unobservedSession:
            let otherClient = UUID()
            let accepted = controller.applyConfiguration(session: otherClient, configuration: .manual(level: 65))
            let owned = controller.owner == otherClient && controller.isCooling
            let restored = controller.performRestore(reason: .appDisconnected)
            suite.expect(accepted.succeeded && owned && restored && controller.lastStopReason == .appDisconnected
                            && box.proxy.statusReads == 0 && box.service.awaitingSystemControl,
                         "another client starts and stops on the same helper between our failed heartbeat and first status")
        case .knownReason:
            controller.watchdogTick()
            let later = HelperController()
            _ = later.performRestore(reason: .thermalPressure)
            box.controller = later
        }
        poll()
        let expected: FanControlStopReason? = source == .knownReason ? .temperatureUnavailable : nil
        let reported = box.controller?.statusResponse().snapshot
        suite.expect(!box.service.awaitingSystemControl && reported == box.service.snapshot
                        && box.service.interruption == .stopped(expected) && box.service.interruptedStop == (expected?.rawValue ?? "")
                        && !box.defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                     "confirmation (\(source)) keeps the raw reply and stores only a cause attributable to this handoff")
        let message = expected == nil ? strings.failed : strings.temperatureUnavailable
        expect(strings.systemControl, message, "the confirmed handoff (\(source)) shows its attributable diagnosis")
        box.relaunch()
        expect(strings.systemControl, message, "the confirmed diagnosis (\(source)) survives a relaunch")
    }
}
