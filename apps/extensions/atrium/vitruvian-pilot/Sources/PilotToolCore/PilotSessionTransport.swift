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
import FreefallClient
import FreefallCore

/// Events pushed from a Pilot brain session up to `PilotTool`.
public enum PilotSessionEvent: Equatable, Sendable {
    case startingBrain
    case connecting(URL)
    case connected(brain: String, provider: String)
    case disconnected(String)
    case label(String, detail: String?)
    case taskUpdated(id: String, state: String, title: String, notes: [String])
    case say(String)
    case commandDone(verb: String, ok: Bool, via: String, error: String?)
    case error(code: String, message: String)
}

/// Abstracts the session backend so tests can drive `PilotTool` without
/// launching `pilot-brain` or touching ScreenCaptureKit/WebSockets.
public protocol PilotSessionTransport: AnyObject {
    func connect(settings: PilotSettings, onEvent: @escaping @Sendable (PilotSessionEvent) -> Void)
    func sendText(_ text: String)
    func stopTask()
    func disconnect()
}

/// Error returned when an external brain URL fails validation.
public struct BrainEndpointError: Error, Equatable, Sendable {
    public let message: String

    public init(_ message: String) {
        self.message = message
    }
}

/// Validates user-supplied external brain URLs with Freefall's loopback-only
/// rule for cleartext `ws://`.
public enum BrainEndpointValidator {
    private static let loopbackHosts: Set<String> = ["127.0.0.1", "localhost", "::1", "[::1]"]

    public static func validate(_ raw: String) -> Result<URL, BrainEndpointError> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let components = URLComponents(string: trimmed),
              let scheme = components.scheme?.lowercased(),
              scheme == "ws" || scheme == "wss",
              let host = components.host?.lowercased(),
              !host.isEmpty
        else {
            return .failure(BrainEndpointError("External brain URL must start with ws:// or wss:// and include a host."))
        }
        if components.user != nil || components.password != nil {
            return .failure(BrainEndpointError("External brain URL must not embed credentials."))
        }
        if scheme == "ws" && !loopbackHosts.contains(host) {
            return .failure(BrainEndpointError("Cleartext ws:// is allowed only for loopback addresses; use wss:// for remote hosts."))
        }
        guard let url = components.url else {
            return .failure(BrainEndpointError("External brain URL is not valid."))
        }
        return .success(url)
    }
}

/// Live transport backed by `PilotBrainProcess` + `FreefallClient.ClientSession`.
public final class LivePilotSessionTransport: PilotSessionTransport, @unchecked Sendable {
    private let brainProcess = PilotBrainProcess()
    private let stateLock = NSLock()
    private var generation: UInt64 = 0
    private var session: ClientSession?

    public init() {}

    deinit {
        brainProcess.stop()
    }

    public func connect(settings: PilotSettings, onEvent: @escaping @Sendable (PilotSessionEvent) -> Void) {
        let gen = advanceAndTearDown()
        let trimmedURL = settings.brainURL.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedURL.isEmpty {
            switch BrainEndpointValidator.validate(trimmedURL) {
            case .success(let url):
                onEvent(.connecting(url))
                startClientSession(url: url, settings: settings, gen: gen, onEvent: onEvent)
            case .failure(let err):
                onEvent(.error(code: "invalid_brain_url", message: err.message))
            }
            return
        }

        onEvent(.startingBrain)
        brainProcess.start(settings: settings) { [weak self] result in
            guard let self, self.isCurrent(gen) else { return }
            switch result {
            case .success(let url):
                onEvent(.connecting(url))
                self.startClientSession(url: url, settings: settings, gen: gen, onEvent: onEvent)
            case .failure(let err):
                onEvent(.error(code: "brain_start", message: err.plainMessage))
            }
        }
    }

    public func sendText(_ text: String) {
        DispatchQueue.main.async { [weak self] in
            self?.session?.sendText(text)
        }
    }

    public func stopTask() {
        DispatchQueue.main.async { [weak self] in
            self?.session?.userStop()
        }
    }

    public func disconnect() {
        _ = advanceAndTearDown()
    }

    private func advanceAndTearDown() -> UInt64 {
        stateLock.lock()
        generation &+= 1
        let gen = generation
        stateLock.unlock()

        brainProcess.stop()
        if Thread.isMainThread {
            session?.close()
            session = nil
        } else {
            DispatchQueue.main.async { [weak self] in
                guard let self, self.isCurrent(gen) else { return }
                self.session?.close()
                self.session = nil
            }
        }
        return gen
    }

    private func isCurrent(_ gen: UInt64) -> Bool {
        stateLock.lock()
        defer { stateLock.unlock() }
        return generation == gen
    }

    private func startClientSession(
        url: URL,
        settings: PilotSettings,
        gen: UInt64,
        onEvent: @escaping @Sendable (PilotSessionEvent) -> Void
    ) {
        DispatchQueue.main.async { [weak self] in
            guard let self, self.isCurrent(gen) else { return }
            self.session?.close()
            self.session = nil

            var config = SessionConfig()
            config.brainURL = url
            config.mode = settings.mode
            config.driveConsent = (settings.mode == .drive)
            config.captureEnabled = ScreenCapturer.hasPermission
            config.inputTap = (settings.mode == .drive || settings.mode == .background)

            // Keep overlay nil until UPSTREAM.md branding patches cover companion labels and cards.
            let client = ClientSession(config: config, overlay: nil)
            client.events.connected = { [weak self] created in
                guard let self, self.isCurrent(gen) else { return }
                onEvent(.connected(
                    brain: created.brain ?? "pilot-brain",
                    provider: created.provider ?? "fake:demo"
                ))
            }
            client.events.disconnected = { [weak self] reason in
                guard let self, self.isCurrent(gen) else { return }
                onEvent(.disconnected(reason))
            }
            client.events.label = { [weak self] updated in
                guard let self, self.isCurrent(gen) else { return }
                onEvent(.label(updated.label, detail: updated.detail))
            }
            client.events.task = { [weak self] updated in
                guard let self, self.isCurrent(gen) else { return }
                onEvent(.taskUpdated(
                    id: updated.task_id,
                    state: updated.state,
                    title: updated.title,
                    notes: updated.notes ?? []
                ))
            }
            client.events.say = { [weak self] message in
                guard let self, self.isCurrent(gen) else { return }
                onEvent(.say(message))
            }
            client.events.commandDone = { [weak self] cmd, outcome in
                guard let self, self.isCurrent(gen) else { return }
                let verb = cmd.line.split(whereSeparator: \.isWhitespace).first.map(String.init) ?? cmd.line
                onEvent(.commandDone(verb: verb, ok: outcome.ok, via: outcome.via, error: outcome.error))
            }
            client.events.error = { [weak self] err in
                guard let self, self.isCurrent(gen) else { return }
                onEvent(.error(code: err.code, message: err.message))
            }

            self.session = client
            client.start()
        }
    }
}

/// Offline transport for `VITRUVIAN_PILOT_DRY_RUN=1` and SDK conformance checks.
public final class DryRunPilotSessionTransport: PilotSessionTransport, @unchecked Sendable {
    private var onEvent: (@Sendable (PilotSessionEvent) -> Void)?
    private var activeProvider = "fake:demo"
    private var taskCount = 0

    public init() {}

    public func connect(settings: PilotSettings, onEvent: @escaping @Sendable (PilotSessionEvent) -> Void) {
        self.onEvent = onEvent
        self.activeProvider = settings.provider.isEmpty ? "fake:demo" : settings.provider
        onEvent(.connected(brain: "vitruvian-pilot/dry-run", provider: activeProvider))
    }

    public func sendText(_ text: String) {
        taskCount += 1
        let id = "dry_\(taskCount)"
        onEvent?(.label("Thinking", detail: text))
        onEvent?(.taskUpdated(id: id, state: "done", title: text, notes: []))
        onEvent?(.say("Dry run: planned \"\(text)\" without touching the screen."))
        onEvent?(.label("Idle", detail: nil))
    }

    public func stopTask() {
        onEvent?(.label("Idle", detail: nil))
    }

    public func disconnect() {
        onEvent?(.disconnected("stopped"))
        onEvent = nil
    }
}
