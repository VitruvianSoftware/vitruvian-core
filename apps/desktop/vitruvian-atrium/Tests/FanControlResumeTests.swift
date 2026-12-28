// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Foundation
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
    private final class StatusProxy: NSObject, FanControlXPCProtocol {
        var statusReads = 0
        var heartbeats = 0
        var restores = 0
        var holdRestore = false
        var heldRestore: (() -> Void)?
        var holdNextStatus = false
        var heldStatus: (() -> Void)?
        var writes: [FanControlConfiguration] = []
        var statusResponse: FanControlResponse?

        private func encodedResponse() -> Data {
            statusResponse.map(FanControlIPC.encode) ?? Data()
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
            if holdRestore {
                heldRestore = { reply(self.encodedResponse()) }
            } else {
                reply(encodedResponse())
            }
        }

        func applyConfiguration(_ data: Data, withReply reply: @escaping (Data) -> Void) {
            if let configuration = FanControlIPC.decodeConfiguration(data) { writes.append(configuration) }
            reply(encodedResponse())
        }
    }

    private nonisolated final class TimerHandle: @unchecked Sendable {
        var invalidated = false
    }

    @MainActor private static func runServiceRecoveryChecks(_ suite: TestSuite) {
        let domain = "com.vitruviansoftware.vitruvian.tests.fan-control-service-recovery"
        let defaults = ScratchDefaults.suite(named: domain)!
        defaults.removePersistentDomain(forName: domain)
        defer { defaults.removePersistentDomain(forName: domain) }

        var available = true
        var accessState = FanControlService.AccessState.enabled
        var unregisterCalls = 0
        var connectionDropped = false
        var activeTimer: TimerHandle?
        var events: [String] = []
        var proxy = StatusProxy()

        func makeService() -> FanControlService {
            connectionDropped = false
            activeTimer = nil
            proxy = StatusProxy()
            let currentProxy = proxy
            return FanControlService(environment: .init(
                defaults: defaults,
                featureAvailable: { available },
                accessState: {
                    if unregisterCalls > 0 { return .notRegistered }
                    return accessState
                },
                unregister: { unregisterCalls += 1 },
                openApprovalSettings: { events.append("authorize") },
                send: { operation, completion in
                    operation(currentProxy) { data in
                        completion(FanControlIPC.decode(data))
                    }
                },
                dropConnection: { connectionDropped = true },
                scheduleTimer: { _ in
                    let handle = TimerHandle()
                    activeTimer = handle
                    return { handle.invalidated = true }
                },
                scheduleResumeAttempt: { _, _ in {} }))
        }

        let manual = FanControlConfiguration.manual(level: 100)
        var service = makeService()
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
            available = true
            accessState = .enabled
            unregisterCalls = 0
            events = []
            service = makeService()
        }

        var active = FanControlSnapshot.empty
        active.isCooling = true
        active.configuration = manual

        for reason: FanControlStopReason? in [.hardwareChanged, .temperatureUnavailable, .thermalPressure,
                                               .recovery, .appDisconnected, .timeLimit, nil, .heartbeatLost] {
            reset()
            proxy.statusResponse = .success(active)
            service.applyConfiguration(manual)
            var stopped = FanControlSnapshot.empty
            stopped.stopReason = reason
            proxy.statusResponse = .success(stopped)
            service.poll()
            service.requestStatus()
            suite.expect(proxy.heartbeats == 1 && service.scheduledResumeDelays.count == (reason == .heartbeatLost ? 1 : 0)
                            && service.resumeFailed == (reason != .heartbeatLost),
                         "polling a stopped service session twice honors its reason and schedules at most once")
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
            service.panelIsVisible = panelOpen
            defaults.set(FanControlMode.curve.rawValue, forKey: DefaultsKey.fanControlMode)
            defaults.set(storedCurves, forKey: DefaultsKey.fanControlCurves)
            defaults.set(65, forKey: DefaultsKey.fanControlCoolingLevel)
            proxy.statusResponse = .success(running)
            service.applyConfiguration(selection)
            proxy.statusResponse = .failure(.controlFailed, snapshot: stopped)
            service.poll()
            var readTicks: [Int] = []
            for tick in 1...32 {
                let reads = proxy.statusReads
                service.poll()
                if proxy.statusReads > reads { readTicks.append(tick) }
            }
            let gaps = zip(readTicks.dropFirst(), readTicks).map { $0.0 - $0.1 }
            suite.expect(readTicks.count >= 3 && readTicks.count < 10 && (gaps.last ?? 0) > (gaps.first ?? 0),
                         "repeated unconfirmed handoffs back off between status checks")
            suite.expect(proxy.writes == [selection] && proxy.heartbeats == 1 && storedResume == nil
                            && defaults.bool(forKey: DefaultsKey.fanControlResume) == !panelOpen
                            && service.isWorking && service.isTimerRunning
                            && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                         "a failed heartbeat handoff keeps polling for automatic control through another failed read")
            if panelOpen {
                proxy.statusResponse = .success(active) // An unrelated active session during recovery.
                service.requestStatus()
                let exitingTimer = activeTimer
                proxy.holdNextStatus = true
                service.requestStatus()
                service.restoreBeforeTerminationIfNeeded()
                proxy.statusResponse = .success(.empty)
                let late = proxy.heldStatus
                proxy.heldStatus = nil
                late?()
                suite.expect(late != nil && !service.requestInFlight && exitingTimer?.invalidated == true
                                && connectionDropped && proxy.restores == 0
                                && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                                && service.interruptedStop == stopped.stopReason?.rawValue,
                             "quitting while another session is active only closes the client, and a late idle reply preserves the handoff markers")
                service = makeService() // Preserve only the preferences across relaunch.
                service.panelIsVisible = true
                accessState = .requiresApproval
                service.recoverIfNeeded()
                service.workspaceWillSleep()
                service.workspaceDidWake()
                service.applyConfiguration(manual)
                for _ in 0..<8 { service.poll() }
                suite.expect(proxy.statusReads == 0 && proxy.restores == 0,
                             "a relaunched client without approval waits without contacting the helper")
                accessState = .enabled
                proxy.holdNextStatus = true
                service.requestStatus()
                for _ in 0..<60 { service.poll() }
                suite.expect(proxy.statusReads == 1 && service.requestInFlight, "polling leaves the in-flight status request alone")
                proxy.statusResponse = .success(active) // An unrelated session now controls the fans.
                let reply = proxy.heldStatus
                proxy.heldStatus = nil
                reply?()
                defaults.set(false, forKey: DefaultsKey.fanControlResume)
                service.resumePreferenceDidChange()
                defaults.set(true, forKey: DefaultsKey.fanControlResume)
                service.resumePreferenceDidChange()
                proxy.statusResponse = nil
                service.requestStatus()
                service.retryResume()
                suite.expect(proxy.writes.isEmpty && proxy.heartbeats == 0
                                && proxy.restores == 0 && !events.contains("authorize")
                                && storedResume == nil && defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                             "relaunch, missing approval, sleep and an external session cannot interrupt the pending handoff")
            }
            let priorWrites = proxy.writes
            let readsBeforeConfirmation = proxy.statusReads
            proxy.statusResponse = .success(.empty)
            for _ in 0..<120 { service.poll() }
            if !panelOpen {
                suite.expect(proxy.statusReads == readsBeforeConfirmation + 1 && !service.isTimerRunning,
                             "the first idle confirmation stops all closed-panel status polling")
            }
            service.requestStatus() // Duplicate idle telemetry.
            service.workspaceDidWake()
            service.retryResume()
            suite.expect(service.snapshot.stopReason == .heartbeatLost && !service.isWorking
                            && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                            && proxy.writes == priorWrites && service.scheduledResumeDelays.isEmpty,
                         "confirmed automatic control ends the wait without reapplying the failed curve on a later wake")
            suite.expect(storedResume == nil && defaults.bool(forKey: DefaultsKey.fanControlResume)
                            && defaults.string(forKey: DefaultsKey.fanControlMode) == FanControlMode.curve.rawValue
                            && defaults.string(forKey: DefaultsKey.fanControlCurves) == storedCurves
                            && defaults.integer(forKey: DefaultsKey.fanControlCoolingLevel) == 65,
                         "loss of session consent preserves the user's selected mode, curves, manual speed and resume setting")
            proxy.statusResponse = .failure(.controlFailed)
            service.applyConfiguration(selection)
            suite.expect(proxy.restores == 1 && !service.awaitingSystemControl && storedResume == nil && service.interruptedStop != nil,
                         "a refused explicit application uses the ordinary restore path without granting new resume consent")
            proxy.statusResponse = .success(running)
            service.applyConfiguration(selection)
            suite.expect(proxy.writes == priorWrites + [selection, selection] && service.snapshot.isCooling && service.interruptedStop == nil
                            && FanControlConfiguration.decodeResume(storedResume ?? "") == selection,
                         "a new explicit application works once the system handoff has been confirmed")
        }
        for restored in [true, false] {
            reset(stored: nil)
            proxy.statusResponse = .success(active)
            service.applyConfiguration(manual)
            proxy.holdRestore = true
            service.workspaceWillSleep()
            service.workspaceWillSleep()
            let reply = proxy.heldRestore
            proxy.heldRestore = nil
            proxy.statusResponse = restored ? .success(.empty) : .failure(.controlFailed, snapshot: stopped)
            reply?()
            if restored { proxy.statusResponse = .success(active) }
            service.workspaceDidWake()
            suite.expect(reply != nil && proxy.restores == 1 && service.isWorking == !restored && (storedResume != nil) == restored
                            && service.scheduledResumeDelays.isEmpty
                            && proxy.writes == (restored ? [manual, manual] : [manual]),
                         "duplicate sleep notifications preserve the first restore reply and only a successful handoff resumes on wake")
        }
        reset(stored: nil)
        proxy.statusResponse = .success(active)
        service.applyConfiguration(manual)
        proxy.statusResponse = .success(.empty)
        service.restoreBeforeTerminationIfNeeded()
        suite.expect(proxy.restores == 1 && connectionDropped && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded),
                     "normal termination still restores an active local session and closes its connection")

        for failureDuringRemoval in [false, true] {
            for reenable in [false, true] {
                reset(stored: nil)
                defaults.set(FanControlService.helperVersion, forKey: DefaultsKey.fanControlHelperVersion)
                proxy.statusResponse = .success(active)
                service.applyConfiguration(manual)
                proxy.statusResponse = .failure(.controlFailed, snapshot: stopped)
                if !failureDuringRemoval { service.heartbeat() }
                available = false
                service.syncWithPreferences()
                suite.expect(service.awaitingSystemControl && storedResume == nil && unregisterCalls == 0
                                && service.interruptedStop == stopped.stopReason?.rawValue && service.isTimerRunning && service.isWorking,
                             "removing the feature waits for confirmed automatic control even when its own restore first fails")
                if reenable {
                    available = true
                    service.syncWithPreferences()
                }
                proxy.statusResponse = .success(.empty)
                service.requestStatus()
                service.requestStatus()
                suite.expect(!service.awaitingSystemControl && !defaults.bool(forKey: DefaultsKey.fanControlRecoveryNeeded)
                                && unregisterCalls == (reenable ? 0 : 1) && proxy.restores == (failureDuringRemoval ? 1 : 0)
                                && defaults.string(forKey: DefaultsKey.fanControlHelperVersion) == (reenable ? FanControlService.helperVersion : nil),
                             "duplicate status confirmations preserve the registration only when the feature was reenabled")
            }
        }
        reset()
    }
}
