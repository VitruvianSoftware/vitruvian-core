// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AppKit
import Foundation
import ServiceManagement
import VitruvianAtriumCore
import VitruvianAtriumDesign

@MainActor
package final class FanControlService: ObservableObject {
    package enum AccessState: Equatable {
        case notRegistered
        case requiresApproval
        case enabled
        case unavailable
    }

    /// External dependencies injected for tests; `.live` uses macOS services.
    package struct Environment {
        package var defaults: UserDefaults
        package var featureAvailable: @MainActor () -> Bool
        package var thermalState: @MainActor () -> ProcessInfo.ThermalState
        package var accessState: (@MainActor () -> AccessState)?
        package var register: (@MainActor () throws -> Void)?
        package var unregister: (@MainActor () throws -> Void)?
        package var openApprovalSettings: (@MainActor () -> Void)?
        package var send: (@MainActor (_ operation: @escaping (FanControlXPCProtocol, @escaping (Data) -> Void) -> Void,
                                       _ completion: @escaping (FanControlResponse?) -> Void) -> Void)?
        package var dropConnection: (@MainActor () -> Void)?
        package var scheduleTimer: (@MainActor (@escaping @MainActor () -> Void) -> @Sendable () -> Void)?
        package var scheduleResumeAttempt: (@MainActor (_ delay: TimeInterval,
                                                        _ work: @escaping @MainActor () -> Void) -> @Sendable () -> Void)?
        package var startObservingSystemState: (@MainActor () -> Void)?
        package var stopObservingSystemState: (@MainActor () -> Void)?

        package static var live: Environment {
            Environment(defaults: .standard,
                        featureAvailable: { AppFeature.fanControl.isAvailable },
                        thermalState: { ProcessInfo.processInfo.thermalState })
        }

        package init(defaults: UserDefaults = .standard,
                     featureAvailable: @escaping @MainActor () -> Bool = { AppFeature.fanControl.isAvailable },
                     thermalState: @escaping @MainActor () -> ProcessInfo.ThermalState = { ProcessInfo.processInfo.thermalState },
                     accessState: (@MainActor () -> AccessState)? = nil,
                     register: (@MainActor () throws -> Void)? = nil,
                     unregister: (@MainActor () throws -> Void)? = nil,
                     openApprovalSettings: (@MainActor () -> Void)? = nil,
                     send: (@MainActor (_ operation: @escaping (FanControlXPCProtocol, @escaping (Data) -> Void) -> Void,
                                        _ completion: @escaping (FanControlResponse?) -> Void) -> Void)? = nil,
                     dropConnection: (@MainActor () -> Void)? = nil,
                     scheduleTimer: (@MainActor (@escaping @MainActor () -> Void) -> @Sendable () -> Void)? = nil,
                     scheduleResumeAttempt: (@MainActor (_ delay: TimeInterval,
                                                         _ work: @escaping @MainActor () -> Void) -> @Sendable () -> Void)? = nil,
                     startObservingSystemState: (@MainActor () -> Void)? = nil,
                     stopObservingSystemState: (@MainActor () -> Void)? = nil) {
            self.defaults = defaults
            self.featureAvailable = featureAvailable
            self.thermalState = thermalState
            self.accessState = accessState
            self.register = register
            self.unregister = unregister
            self.openApprovalSettings = openApprovalSettings
            self.send = send
            self.dropConnection = dropConnection
            self.scheduleTimer = scheduleTimer
            self.scheduleResumeAttempt = scheduleResumeAttempt
            self.startObservingSystemState = startObservingSystemState
            self.stopObservingSystemState = stopObservingSystemState
        }
    }

    package static let shared = FanControlService()

    @Published package private(set) var accessState: AccessState = .notRegistered
    @Published package private(set) var snapshot: FanControlSnapshot = .empty
    @Published package private(set) var error: FanControlErrorCode?
    @Published package private(set) var isWorking = false
    // Any safety stop, dismissed diagnosis, or apply/resume failure shown by the card.
    @Published package private(set) var interruption: FanControlInterruption?

    private let environment: Environment
    private let probeQueue = DispatchQueue(label: "com.vitruviansoftware.vitruvian.fan-control.probe",
                                           qos: .utility)
    // Only probeQueue touches it.
    nonisolated(unsafe) private var probeHardware: FanControlHardware?
    // `nonisolated(unsafe)`: `deinit` reads them too, once nothing else holds the object.
    nonisolated(unsafe) private var connection: NSXPCConnection?
    private var activeTestConnection: UUID?
    nonisolated(unsafe) private var timer: Timer?
    nonisolated(unsafe) private var stopInjectedTimer: (@Sendable () -> Void)?
    private var panelIsVisibleStorage = false
    package var panelIsVisible: Bool {
        get { panelIsVisibleStorage }
        set { panelIsVisibleStorage = newValue }
    }
    package private(set) var requestInFlight: FanControlRequest?
    private var requestGeneration = 0
    private var tickCount = 0
    private var hadActiveControl = false
    private var recoveryPollInterval = 2
    private var registrationAttemptedVersion: String?
    private var observingWorkspace = false
    private var resumeAttempt: DispatchWorkItem?
    private var cancelInjectedResumeAttempt: (@Sendable () -> Void)?

    // Kept until the next accepted Apply. An empty reason means the handoff
    // failed before the helper could report why.
    package var interruptedStop: String? {
        environment.defaults.string(forKey: DefaultsKey.fanControlInterruptedStop)
    }

    // Reconstruct the pending handoff once at launch. A later manual Apply
    // sets the normal recovery marker for its own, separate request.
    package private(set) var awaitingSystemControl: Bool

    package var isTimerRunning: Bool { timer != nil || stopInjectedTimer != nil }
    package private(set) var scheduledResumeDelays: [TimeInterval] = []
    package var resumableConfiguration: FanControlConfiguration? { lifecycle.resumableConfiguration }

    private lazy var lifecycle = FanControlLifecycle(
        defaults: environment.defaults,
        helperVersion: Self.helperVersion,
        host: .init(
            helperEnabled: { [weak self] in
                guard let self else { return false }
                self.refreshAccessState()
                return self.accessState == .enabled
            },
            snapshot: { [weak self] in self?.snapshot ?? .empty },
            panelIsVisible: { [weak self] in self?.panelIsVisibleStorage ?? false },
            apply: { [weak self] in self?.applyConfiguration($0, resuming: $1) },
            restore: { [weak self] in self?.restoreAutomatic(supersedingCurrentRequest: $0) },
            restoreThenUnregister: { [weak self] in self?.restoreThenUnregister() },
            refresh: { [weak self] in self?.refresh() },
            stopTimer: { [weak self] in
                self?.invalidateActiveTimer()
                self?.closeConnection()
            },
            stopObservingSystemState: { [weak self] in self?.stopObservingSystemState() },
            startObservingSystemState: { [weak self] in self?.startObservingSystemState() },
            isWorking: { [weak self] in self?.isWorking ?? false },
            defersResume: { [weak self] in
                FanControlResumePolicy.defersResume(thermalState: self?.environment.thermalState() ?? .nominal)
            },
            scheduleResumeAttempt: { [weak self] in self?.scheduleResumeAttempt(after: $0) },
            cancelResumeAttempt: { [weak self] in self?.cancelResumeAttempt() },
            awaitingSystemControl: { [weak self] in self?.awaitingSystemControl ?? false },
            startRecoveryPolling: { [weak self] in self?.startTimerIfNeeded() },
            resumeFailedChanged: { [weak self] failed in
                guard let self else { return }
                if failed {
                    self.interruption = .resumeFailed
                } else if case .resumeFailed = self.interruption {
                    self.interruption = nil
                }
            }))

    nonisolated private static var appService: SMAppService {
        SMAppService.daemon(plistName: FanControlIdentifiers.plistName)
    }

    nonisolated package static var helperVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "VitruvianAtriumFanControlHelperVersion") as? String
            ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String
            ?? AppInfo.version
    }

    private let observesLiveWorkspace: Bool

    package init(environment: Environment = .live) {
        self.environment = environment
        self.observesLiveWorkspace = environment.startObservingSystemState == nil
        self.awaitingSystemControl = environment.defaults[Preferences.fanControlRecoveryNeeded]
            && environment.defaults.string(forKey: DefaultsKey.fanControlInterruptedStop) != nil
        if let dismissed = environment.defaults.string(forKey: DefaultsKey.fanControlDismissedStop) {
            self.interruption = .dismissed(FanControlStopReason(rawValue: dismissed))
        } else {
            self.interruption = environment.defaults.string(forKey: DefaultsKey.fanControlInterruptedStop)
                .flatMap(FanControlInterruption.init(storedStop:))
        }
        refreshAccessState()
    }

    deinit {
        if observesLiveWorkspace {
            NSWorkspace.shared.notificationCenter.removeObserver(self)
        }
        connection?.invalidate()
        timer?.invalidate()
        stopInjectedTimer?()
    }

    package static func recoverIfNeeded() {
        shared.recoverIfNeeded()
    }

    package func recoverIfNeeded() {
        lifecycle.recoverIfNeeded()
    }

    package func syncWithPreferences() {
        lifecycle.syncWithPreferences()
    }

    package func panelDidAppear() {
        panelIsVisible = true
        startObservingSystemState()
        refresh()
        startTimerIfNeeded()
    }

    package func panelDidDisappear() {
        panelIsVisible = false
        stopIdleWorkIfPossible()
    }

    package func refresh() {
        refreshAccessState()
        if accessState == .enabled {
            guard !replaceRegistrationIfNeeded() else { return }
            requestStatus()
        } else {
            refreshLocalProbe()
        }
    }

    package func authorize() {
        refreshAccessState()
        switch accessState {
        case .requiresApproval:
            if let openApprovalSettings = environment.openApprovalSettings {
                openApprovalSettings()
            } else {
                SMAppService.openSystemSettingsLoginItems()
            }
        case .enabled:
            requestStatus()
        case .unavailable:
            error = .helperUnavailable
        case .notRegistered:
            isWorking = true
            do {
                if let register = environment.register {
                    try register()
                } else {
                    try Self.appService.register()
                }
                environment.defaults[Preferences.fanControlHelperVersion] = Self.helperVersion
                refreshAccessState()
                isWorking = false
                if accessState == .requiresApproval {
                    if let openApprovalSettings = environment.openApprovalSettings {
                        openApprovalSettings()
                    } else {
                        SMAppService.openSystemSettingsLoginItems()
                    }
                } else if accessState == .enabled {
                    requestStatus()
                }
            } catch {
                isWorking = false
                refreshAccessState()
                if accessState == .requiresApproval {
                    if let openApprovalSettings = environment.openApprovalSettings {
                        openApprovalSettings()
                    } else {
                        SMAppService.openSystemSettingsLoginItems()
                    }
                } else {
                    self.error = .helperUnavailable
                }
            }
        }
        startTimerIfNeeded()
    }

    package func applyConfiguration(_ configuration: FanControlConfiguration) {
        guard !isWorking, !awaitingSystemControl else { return }
        // The user's own choice replaces any resume still waiting to retry.
        cancelResumeRetry(keepingInterruption: interruptedStop != nil)
        applyConfiguration(configuration, resuming: false)
    }

    private func cancelResumeRetry(keepingInterruption: Bool = false) {
        lifecycle.cancelResumeRetry()
        if case .dismissed = interruption { return }
        if !keepingInterruption { interruption = nil }
    }

    private func applyConfiguration(_ configuration: FanControlConfiguration, resuming: Bool) {
        guard FanControlPolicy.validConfiguration(configuration) else {
            error = .controlFailed
            return
        }
        if configuration.mode == .system {
            returnToSystem()
            return
        }
        guard accessState == .enabled else { authorize(); return }
        guard let encodedConfiguration = FanControlIPC.encode(configuration) else {
            error = .controlFailed
            return
        }
        error = nil
        let retrySnapshot = snapshot
        startObservingSystemState()
        let generation = beginRequest(.apply)
        environment.defaults[Preferences.fanControlRecoveryNeeded] = true
        isWorking = true
        send({ proxy, reply in
            proxy.applyConfiguration(encodedConfiguration, withReply: reply)
        }) { response in
            guard self.finishRequest(generation, response: response) else { return }
            self.isWorking = false
            guard let response else {
                // The helper may already have applied the setting. Its watchdog
                // owns recovery, including when a different client connects.
                self.observeFailedHandoff(nil)
                return
            }
            self.apply(response, request: .apply)
            if response.succeeded, response.snapshot.isCooling {
                self.hadActiveControl = true
                self.environment.defaults.removeObject(forKey: DefaultsKey.fanControlInterruptedStop)
                self.environment.defaults.removeObject(forKey: DefaultsKey.fanControlDismissedStop)
                self.lifecycle.resumeSucceeded()
                self.interruption = nil
                self.lifecycle.rememberForResume(configuration)
                self.startTimerIfNeeded()
            } else {
                self.restoreAutomatic(supersedingCurrentRequest: false,
                                      preserving: response.error ?? .controlFailed,
                                      retrySnapshot: retrySnapshot, resuming: resuming)
                if resuming { self.lifecycle.resumeDidFail(response.error ?? .controlFailed, stopReason: response.snapshot.stopReason) }
            }
        }
    }

    package func restoreAutomatic() {
        restoreAutomatic(supersedingCurrentRequest: false)
    }

    /// Picking System in the card forgets the kept control and its retries.
    package func forgetResume() {
        if let reason = snapshot.stopReason {
            dismissStop(reason)
        } else if case .stopped(let reason) = interruption {
            dismissStop(reason)
        } else if interruption == .applyFailed {
            dismissStop(nil)
        }
        lifecycle.forgetResume()
    }

    private func dismissStop(_ reason: FanControlStopReason?) {
        interruption = .dismissed(reason)
        environment.defaults.set(reason?.rawValue ?? "", forKey: DefaultsKey.fanControlDismissedStop)
    }

    /// The user's own return to System, the one stop a resume must honor.
    package func returnToSystem() {
        lifecycle.returnToSystem()
    }

    private func restoreAutomatic(supersedingCurrentRequest: Bool,
                                  preserving failure: FanControlErrorCode? = nil,
                                  retrySnapshot: FanControlSnapshot? = nil,
                                  resuming: Bool = false) {
        if awaitingSystemControl { startTimerIfNeeded(); return }
        guard requestInFlight != .restore, supersedingCurrentRequest || !isWorking else { return }
        if requestInFlight == .apply {
            // Disconnect only our session when sleep or disabling the feature
            // supersedes an Apply whose result is still unknown.
            requestGeneration += 1
            requestInFlight = nil
            observeFailedHandoff(nil)
            closeConnection()
            return
        }
        refreshAccessState()
        guard accessState == .enabled else { return }
        let generation = beginRequest(.restore)
        isWorking = true
        startTimerIfNeeded()
        send { proxy, reply in proxy.restoreAutomatic(withReply: reply) } completion: { response in
            guard self.finishRequest(generation, response: response) else { return }
            self.isWorking = false
            if self.hadActiveControl, response?.succeeded != true || response?.snapshot.isCooling == true {
                self.observeFailedHandoff(response?.snapshot.stopReason)
            }
            guard let response else { return }
            self.apply(response, request: .restore)
            if response.succeeded, !response.snapshot.isCooling {
                if self.snapshot.fans.isEmpty, let retrySnapshot {
                    self.snapshot.fans = retrySnapshot.fans
                }
                if failure == .controlFailed, !resuming {
                    self.interruption = .applyFailed
                } else if let failure {
                    self.error = failure
                }
                self.finishSystemHandoff()
            }
        }
    }

    private func finishSystemHandoff() {
        awaitingSystemControl = false
        environment.defaults.removeValue(for: Preferences.fanControlRecoveryNeeded)
        if !environment.featureAvailable() {
            do {
                if let unregister = environment.unregister {
                    try unregister()
                } else {
                    try Self.appService.unregister()
                }
                environment.defaults.removeValue(for: Preferences.fanControlHelperVersion)
                refreshAccessState()
            } catch {
                self.error = .helperUnavailable
            }
        }
        stopIdleWorkIfPossible()
    }

    package static func restoreBeforeTerminationIfNeeded() {
        shared.restoreBeforeTerminationIfNeeded()
    }

    package func restoreBeforeTerminationIfNeeded() {
        guard environment.defaults[Preferences.fanControlRecoveryNeeded] else { return }
        restoreBeforeTermination()
    }

    private func restoreBeforeTermination() {
        if requestInFlight == .apply { observeFailedHandoff(nil) }
        // Stop monitoring before intentionally closing our own session.
        invalidateActiveTimer()
        requestGeneration += 1
        requestInFlight = nil
        hadActiveControl = false
        if !awaitingSystemControl {
            send { proxy, reply in proxy.restoreAutomatic(withReply: reply) } completion: { response in
                if let response, response.succeeded, !response.snapshot.isCooling {
                    self.environment.defaults.removeValue(for: Preferences.fanControlRecoveryNeeded)
                }
            }
        }
        // On disconnect the helper restores only its owning connection's session.
        closeConnection()
    }

    /// Remember whether the attempted uninstall is removing a registration
    /// that must be restored if the app remains installed.
    nonisolated package static var hasRegisteredHelperForRemoval: Bool {
        switch appService.status {
        case .notRegistered, .notFound: return false
        case .enabled, .requiresApproval: return true
        @unknown default: return true
        }
    }

    /// A failed permission reset leaves the app installed after the helper was
    /// removed. Try to restore its registration and report whether it can run;
    /// macOS may require approval again even when registration succeeds.
    nonisolated package static func restoreRegistrationAfterFailedRemoval() -> Bool {
        let service = appService
        if service.status == .notRegistered || service.status == .notFound {
            try? service.register()
        }
        let status = service.status
        if status == .enabled || status == .requiresApproval {
            UserDefaults.standard[Preferences.fanControlHelperVersion] = helperVersion
        } else {
            UserDefaults.standard.removeValue(for: Preferences.fanControlHelperVersion)
        }
        DispatchQueue.main.async { shared.refresh() }
        return status == .enabled
    }

    /// Used by the complete-uninstall path from its background queue. The
    /// daemon is removed only after it confirms automatic control, so teardown
    /// can never kill the recovery mechanism while a manual session remains.
    ///
    /// Reports whether the daemon is actually gone. A caller that tells someone
    /// the app was fully removed has no other way to know: the registration
    /// outlives the bundle, so a silent failure here reads as success forever.
    @discardableResult
    nonisolated package static func restoreAndUnregisterForRemoval() -> Bool {
        let service = appService
        guard service.status == .enabled else {
            guard service.status != .notRegistered else { return true }
            // A pending recovery keeps the daemon deliberately: it is the only
            // thing that can put the fans back. Still not a clean detach.
            guard !UserDefaults.standard[Preferences.fanControlRecoveryNeeded]
            else { return false }
            return unregisterForRemoval(service)
        }
        let connection = NSXPCConnection(machServiceName: FanControlIdentifiers.helperID,
                                         options: .privileged)
        connection.remoteObjectInterface = NSXPCInterface(with: FanControlXPCProtocol.self)
        connection.setCodeSigningRequirement(FanControlIdentifiers.helperCodeRequirement)
        let semaphore = DispatchSemaphore(value: 0)
        let resultLock = NSLock()
        var restored = false
        connection.activate()
        let proxy = connection.remoteObjectProxyWithErrorHandler { _ in semaphore.signal() }
            as? FanControlXPCProtocol
        guard let proxy else {
            connection.invalidate()
            return false
        }
        proxy.restoreAutomatic { data in
            if let response = FanControlIPC.decode(data) {
                resultLock.withLock {
                    restored = response.succeeded && !response.snapshot.isCooling
                }
            }
            semaphore.signal()
        }
        _ = semaphore.wait(timeout: .now() + 20)
        connection.invalidate()
        guard resultLock.withLock({ restored }) else { return false }
        return unregisterForRemoval(service)
    }

    nonisolated private static func unregisterForRemoval(_ service: SMAppService) -> Bool {
        do {
            try service.unregister()
            return true
        } catch {
            return false
        }
    }

    // MARK: - Resume

    /// Turning resume on keeps the control already running; turning it off
    /// forgets it, so no later restart brings back an old choice.
    package func resumePreferenceDidChange() {
        lifecycle.resumePreferenceDidChange()
    }

    package func resumeDidFail(_ failure: FanControlErrorCode, stopReason: FanControlStopReason? = nil) {
        lifecycle.resumeDidFail(failure, stopReason: stopReason)
    }

    /// Both panel refreshes and heartbeats can be the first to see a stopped session.
    private func applyStatus(_ response: FanControlResponse) {
        let wasControlling = hadActiveControl
        apply(response)
        guard response.succeeded, !response.snapshot.isCooling else { return }
        if awaitingSystemControl {
            // Status confirms automatic control. Its last stop is global to all clients.
            isWorking = false
            finishSystemHandoff()
            return
        }
        environment.defaults.removeValue(for: Preferences.fanControlRecoveryNeeded)
        stopIdleWorkIfPossible()
        guard wasControlling else { return }
        lifecycle.sessionStopped(wasCooling: true, reason: response.snapshot.stopReason)
        if lifecycle.resumableConfiguration == nil {
            interruption = snapshot.stopReason.map(FanControlInterruption.stopped)
        } else if snapshot.stopReason != .heartbeatLost {
            interruption = .stopped(snapshot.stopReason)
        }
    }

    package func retryResume() {
        lifecycle.retryResume()
    }

    private func scheduleResumeAttempt(after delay: TimeInterval) {
        cancelResumeAttempt()
        scheduledResumeDelays.append(delay)
        if let schedule = environment.scheduleResumeAttempt {
            cancelInjectedResumeAttempt = schedule(delay) { [weak self] in
                self?.cancelInjectedResumeAttempt = nil
                self?.lifecycle.retryResume()
            }
            return
        }
        let attempt = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated {
                self?.resumeAttempt = nil
                self?.lifecycle.retryResume()
            }
        }
        resumeAttempt = attempt
        DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: attempt)
    }

    private func cancelResumeAttempt() {
        cancelInjectedResumeAttempt?()
        cancelInjectedResumeAttempt = nil
        resumeAttempt?.cancel()
        resumeAttempt = nil
        scheduledResumeDelays.removeAll()
    }

    // MARK: - Requests

    package func requestStatus() {
        guard requestInFlight == nil else { return }
        let generation = beginRequest()
        send { proxy, reply in proxy.status(withReply: reply) } completion: { response in
            guard self.finishRequest(generation, response: response), let response else { return }
            self.applyStatus(response)
            // Bootstrap unversioned registrations. A compatible reply can also
            // come from an older daemon awaiting replacement after recovery.
            if self.environment.defaults[Preferences.fanControlHelperVersion].isEmpty,
               self.environment.featureAvailable() {
                self.environment.defaults[Preferences.fanControlHelperVersion] = Self.helperVersion
            }
        }
    }

    private func send(_ operation: @escaping (FanControlXPCProtocol, @escaping (Data) -> Void) -> Void,
                      completion: @escaping (FanControlResponse?) -> Void) {
        if let injectedSend = environment.send {
            if activeTestConnection == nil { activeTestConnection = UUID() }
            injectedSend(operation, completion)
            return
        }
        var finished = false
        let finish: (FanControlResponse?) -> Void = { response in
            DispatchQueue.main.async {
                guard !finished else { return }
                finished = true
                completion(response)
            }
        }
        guard let proxy = proxy(errorHandler: { [weak self] failedConnection in
            DispatchQueue.main.async {
                if self?.connection === failedConnection {
                    failedConnection.invalidate()
                    self?.connectionLost(failedConnection)
                }
                finish(nil)
            }
        }) else {
            finish(nil)
            return
        }
        operation(proxy) { data in
            finish(FanControlIPC.decode(data))
        }
    }

    private func proxy(errorHandler: @escaping (NSXPCConnection) -> Void) -> FanControlXPCProtocol? {
        if connection == nil {
            let connection = NSXPCConnection(machServiceName: FanControlIdentifiers.helperID,
                                             options: .privileged)
            connection.remoteObjectInterface = NSXPCInterface(with: FanControlXPCProtocol.self)
            connection.setCodeSigningRequirement(FanControlIdentifiers.helperCodeRequirement)
            connection.interruptionHandler = { [weak self, weak connection] in
                DispatchQueue.main.async {
                    guard let connection, self?.connection === connection else { return }
                    connection.invalidate()
                    self?.connectionLost(connection)
                }
            }
            connection.invalidationHandler = { [weak self, weak connection] in
                DispatchQueue.main.async {
                    guard let connection else { return }
                    self?.connectionLost(connection)
                }
            }
            connection.activate()
            self.connection = connection
        }
        guard let connection else { return nil }
        return Self.remoteProxy(of: connection, errorHandler: errorHandler)
    }

    /// XPC calls the error handler on its own queue, so the handler is
    /// written here, outside the main actor. `errorHandler` only hops to the
    /// main queue.
    nonisolated private static func remoteProxy(of connection: NSXPCConnection,
                                                errorHandler: @escaping (NSXPCConnection) -> Void)
        -> FanControlXPCProtocol? {
        connection.remoteObjectProxyWithErrorHandler { _ in errorHandler(connection) }
            as? FanControlXPCProtocol
    }

    package var activeTestConnectionID: UUID? { activeTestConnection }

    package func openTestConnection() -> UUID {
        let id = UUID()
        activeTestConnection = id
        return id
    }

    package func loseTestConnection(_ id: UUID) {
        guard activeTestConnection == id else { return }
        activeTestConnection = nil
        handleConnectionLoss()
    }

    private func connectionLost(_ lost: NSXPCConnection) {
        guard connection === lost else { return }
        connection = nil
        handleConnectionLoss()
    }

    private func handleConnectionLoss() {
        let request = requestInFlight
        guard hadActiveControl || request != nil else { return }
        // The helper ties ownership to the connection, even between requests.
        // A replacement can confirm automatic control but cannot identify our stop.
        _ = finishRequest(requestGeneration, response: nil)
        requestGeneration += 1
        if hadActiveControl || request == .apply {
            observeFailedHandoff(nil)
        } else if request == .restore {
            isWorking = false
        }
    }

    package func heartbeat() {
        guard snapshot.isCooling, requestInFlight == nil, !isWorking else { return }
        let generation = beginRequest()
        send { proxy, reply in proxy.heartbeat(withReply: reply) } completion: { response in
            guard self.finishRequest(generation, response: response), let response else { return }
            self.applyStatus(response)
        }
    }

    private func apply(_ response: FanControlResponse, request: FanControlRequest = .read) {
        // An idle helper may have lost its history. Rearm the notice only
        // when a new session or a different reported stop is observed.
        let reason = response.snapshot.stopReason
        if !awaitingSystemControl, response.succeeded, case .dismissed(let dismissed) = interruption {
            if response.snapshot.isCooling || (dismissed != nil && reason != nil && reason != dismissed) {
                if interruptedStop != nil {
                    environment.defaults.set(FanControlInterruption.acknowledgedStop,
                                             forKey: DefaultsKey.fanControlInterruptedStop)
                }
                environment.defaults.removeObject(forKey: DefaultsKey.fanControlDismissedStop)
                interruption = nil
            } else if dismissed == nil, let reason {
                dismissStop(reason)
            }
        }
        // A first Apply can also leave partially changed hardware with the watchdog.
        if !awaitingSystemControl, response.error == .controlFailed, !response.snapshot.isCooling,
           hadActiveControl || (request != .read && reason == .recovery) {
            // A refused first Apply can echo an old .recovery after rolling back.
            let manual = response.snapshot.fans.contains(where: \.isManuallyControlled)
            if hadActiveControl || manual {
                observeFailedHandoff(reason)
            } else {
                observeFailedHandoff(nil, applyFailed: request == .apply)
            }
        }
        if !response.snapshot.isCooling || response.error == .alreadyControlled { hadActiveControl = false }
        snapshot = response.snapshot
        error = response.error
    }

    private func observeFailedHandoff(_ reason: FanControlStopReason?, applyFailed: Bool = false) {
        awaitingSystemControl = true
        interruption = applyFailed ? .applyFailed : .stopped(reason)
        hadActiveControl = false
        let stored = applyFailed ? FanControlInterruption.refusedApply : reason?.rawValue ?? ""
        environment.defaults.set(stored, forKey: DefaultsKey.fanControlInterruptedStop)
        environment.defaults.removeObject(forKey: DefaultsKey.fanControlDismissedStop)
        environment.defaults[Preferences.fanControlRecoveryNeeded] = true
        environment.defaults.removeValue(for: Preferences.fanControlResumeConfiguration)
        cancelResumeAttempt()
        tickCount = 0
        recoveryPollInterval = 2
        startTimerIfNeeded()
    }

    package func beginRequest(_ request: FanControlRequest = .read) -> Int {
        requestGeneration += 1
        requestInFlight = request
        return requestGeneration
    }

    package func finishRequest(_ generation: Int, response: FanControlResponse?) -> Bool {
        guard generation == requestGeneration else { return false }
        requestInFlight = nil
        if response == nil {
            snapshot = snapshot.withoutLiveReadings
            error = .helperUnavailable
        }
        return true
    }

    // MARK: - Registration and local reads

    private func refreshAccessState() {
        if let accessState = environment.accessState {
            self.accessState = accessState()
            return
        }
        switch Self.appService.status {
        case .notRegistered: accessState = .notRegistered
        case .enabled: accessState = .enabled
        case .requiresApproval: accessState = .requiresApproval
        // A bundled daemon can report notFound before its first registration.
        // register() then moves it to the user-approval state.
        case .notFound: accessState = .notRegistered
        @unknown default: accessState = .unavailable
        }
    }

    /// Apple requires a changed embedded daemon to be unregistered before it
    /// is registered again. This runs once per app build and only when the user
    /// opens an already-authorized Fan Control surface.
    private func replaceRegistrationIfNeeded() -> Bool {
        let installed = environment.defaults[Preferences.fanControlHelperVersion]
        let current = Self.helperVersion
        guard !installed.isEmpty, installed != current,
              registrationAttemptedVersion != current,
              !environment.defaults[Preferences.fanControlRecoveryNeeded] else { return false }
        registrationAttemptedVersion = current
        isWorking = true
        Self.appService.unregister { error in
            DispatchQueue.main.async {
                guard error == nil else {
                    self.isWorking = false
                    self.error = .helperUnavailable
                    return
                }
                do {
                    try Self.appService.register()
                    UserDefaults.standard[Preferences.fanControlHelperVersion] = current
                    self.isWorking = false
                    self.refreshAccessState()
                    if self.accessState == .enabled { self.requestStatus() }
                } catch {
                    self.isWorking = false
                    self.refreshAccessState()
                    self.error = .helperUnavailable
                }
            }
        }
        return true
    }

    private func refreshLocalProbe() {
        probeQueue.async {
            if self.probeHardware == nil { self.probeHardware = FanControlHardware() }
            let result: Result<FanControlSnapshot, FanControlErrorCode>
            guard let probe = self.probeHardware else {
                result = .failure(.unsupportedHardware)
                DispatchQueue.main.async { self.applyProbe(result) }
                return
            }
            do {
                result = .success(try probe.readOnlySnapshot())
            } catch FanControlHardwareError.noFans {
                result = .failure(.noFans)
            } catch FanControlHardwareError.alreadyControlled {
                if let snapshot = try? probe.telemetrySnapshot() {
                    DispatchQueue.main.async {
                        self.applyProbeSnapshot(snapshot, error: .alreadyControlled)
                    }
                    return
                }
                result = .failure(.alreadyControlled)
            } catch {
                if let snapshot = try? probe.telemetrySnapshot() {
                    DispatchQueue.main.async {
                        self.applyProbeSnapshot(snapshot, error: .unsupportedHardware)
                    }
                    return
                }
                result = .failure(.unsupportedHardware)
            }
            DispatchQueue.main.async { self.applyProbe(result) }
        }
    }

    private func applyProbe(_ result: Result<FanControlSnapshot, FanControlErrorCode>) {
        guard accessState != .enabled else { return }
        switch result {
        case .success(let snapshot):
            applyProbeSnapshot(snapshot,
                               error: snapshot.fans.contains(where: \.isManuallyControlled)
                                   ? .alreadyControlled : nil)
        case .failure(let error):
            snapshot = .empty
            self.error = error
        }
    }

    private func applyProbeSnapshot(_ snapshot: FanControlSnapshot,
                                    error: FanControlErrorCode?) {
        guard accessState != .enabled else { return }
        self.snapshot = snapshot
        self.error = error
    }

    private func restoreThenUnregister() {
        refreshAccessState()
        guard accessState != .notRegistered else { return }
        if accessState != .enabled {
            guard !environment.defaults[Preferences.fanControlRecoveryNeeded] else {
                error = .authorizationRequired
                return
            }
            do {
                if let unregister = environment.unregister {
                    try unregister()
                } else {
                    try Self.appService.unregister()
                }
                environment.defaults.removeValue(for: Preferences.fanControlHelperVersion)
                refreshAccessState()
            } catch {
                self.error = .helperUnavailable
            }
            return
        }
        restoreAutomatic(supersedingCurrentRequest: true)
    }

    // MARK: - Timers and system state

    private func closeConnection() {
        activeTestConnection = nil
        environment.dropConnection?()
        connection?.invalidate()
        connection = nil
    }

    private func invalidateActiveTimer() {
        stopInjectedTimer?()
        stopInjectedTimer = nil
        timer?.invalidate()
        timer = nil
    }

    private func startTimerIfNeeded() {
        guard panelIsVisibleStorage || snapshot.isCooling
                || environment.defaults[Preferences.fanControlRecoveryNeeded] else { return }
        startObservingSystemState()
        if awaitingSystemControl { isWorking = true }
        guard timer == nil, stopInjectedTimer == nil else { return }
        if let schedule = environment.scheduleTimer {
            stopInjectedTimer = schedule { [weak self] in self?.poll() }
            return
        }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            // Scheduled from here, on the main run loop.
            MainActor.assumeIsolated {
                self?.poll()
            }
        }
        // The helper drops cooling once a heartbeat is `heartbeatLimit` seconds
        // old, so a second's cadence has six to spare; matching the leeway the
        // helper's own watchdog already takes lets these wakes coalesce with
        // everything else on the run loop instead of standing alone.
        timer?.tolerance = 0.1
    }

    package func poll() {
        tickCount += 1
        if awaitingSystemControl {
            guard requestInFlight == nil, tickCount.isMultiple(of: recoveryPollInterval) else { return }
            refreshAccessState()
            if accessState == .enabled { requestStatus() }
            recoveryPollInterval = min(recoveryPollInterval * 2, 60)
        } else if snapshot.isCooling {
            heartbeat()
        } else if panelIsVisibleStorage, error != .controlFailed, tickCount.isMultiple(of: 2) {
            refresh()
        }
    }

    package func stopIdleWorkIfPossible() {
        lifecycle.stopIdleWorkIfPossible()
    }

    private func startObservingSystemState() {
        guard !observingWorkspace else { return }
        if let start = environment.startObservingSystemState {
            start()
        } else {
            let center = NSWorkspace.shared.notificationCenter
            center.addObserver(self, selector: #selector(workspaceWillSleep),
                               name: NSWorkspace.willSleepNotification, object: nil)
            center.addObserver(self, selector: #selector(workspaceDidWake),
                               name: NSWorkspace.didWakeNotification, object: nil)
        }
        observingWorkspace = true
    }

    private func stopObservingSystemState() {
        guard observingWorkspace else { return }
        if let stop = environment.stopObservingSystemState {
            stop()
        } else {
            NSWorkspace.shared.notificationCenter.removeObserver(self)
        }
        observingWorkspace = false
    }

    @objc package func workspaceWillSleep() {
        // A retry must not re-apply control on the way into sleep; the wake
        // starts a fresh resume.
        lifecycle.workspaceWillSleep()
        if environment.defaults[Preferences.fanControlRecoveryNeeded] {
            restoreAutomatic(supersedingCurrentRequest: true)
        }
    }

    @objc package func workspaceDidWake() {
        lifecycle.workspaceDidWake()
    }
}
