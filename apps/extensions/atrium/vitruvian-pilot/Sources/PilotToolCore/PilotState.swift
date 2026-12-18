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
import FreefallCore

/// The two macOS permissions Pilot needs. A tool started by Vitruvian Atrium
/// has exactly Atrium's permissions, so these read Atrium's grants.
public struct Readiness: Equatable, Sendable {
    /// Screen Recording: Pilot sees the screen.
    public var screenRecording: Bool
    /// Accessibility: Pilot reads apps and moves the pointer.
    public var accessibility: Bool

    public init(screenRecording: Bool, accessibility: Bool) {
        self.screenRecording = screenRecording
        self.accessibility = accessibility
    }

    public var ready: Bool { screenRecording && accessibility }

    /// The permissions still missing, in the order System Settings lists them.
    public var missing: [String] {
        var names: [String] = []
        if !accessibility { names.append("Accessibility") }
        if !screenRecording { names.append("Screen Recording") }
        return names
    }
}

/// The outcome of one check Pilot runs on this Mac.
public enum CheckResult: Equatable, Sendable {
    case notRun
    case running
    case passed(String)
    case failed(String)

    /// What the island says about it.
    public var summary: String {
        switch self {
        case .notRun: return "Not run yet"
        case .running: return "Running…"
        case .passed(let detail): return "Passed: \(detail)"
        case .failed(let reason): return "Failed: \(reason)"
        }
    }

    public var icon: String {
        switch self {
        case .notRun: return "circle.dashed"
        case .running: return "hourglass"
        case .passed: return "checkmark.circle"
        case .failed: return "xmark.octagon"
        }
    }
}

/// The checks that prove an Atrium extension can do what Pilot needs:
/// capture the screen through Atrium's Screen Recording grant, and draw
/// upstream's companion overlay over every app.
public struct CheckState: Equatable, Sendable {
    public var screen: CheckResult = .notRun
    public var overlay: CheckResult = .notRun

    public init() {}
}

/// Connection state between `bin/tool` and the active Pilot brain.
public enum PilotConnectionState: Equatable, Sendable {
    case disconnected
    case startingBrain
    case connecting
    case connected(brain: String, provider: String)
    case failed(String)

    public var isConnected: Bool {
        if case .connected = self { return true }
        return false
    }

    public var isConnecting: Bool {
        switch self {
        case .startingBrain, .connecting: return true
        default: return false
        }
    }
}

/// Live snapshot of the most recent Pilot task.
public struct PilotTaskSnapshot: Equatable, Sendable {
    public static let maxSteps = 6
    private static let terminalStates: Set<String> = ["done", "stopped", "failed", "error", "cancelled"]

    public var id: String
    public var title: String
    public var state: String
    public var label: String
    public var detail: String?
    public var steps: [String]
    public var isActive: Bool

    public init(
        id: String,
        title: String,
        state: String,
        label: String = "Thinking",
        detail: String? = nil,
        steps: [String] = []
    ) {
        self.id = id
        self.title = title
        self.state = state
        self.label = label
        self.detail = detail
        self.steps = Array(steps.suffix(Self.maxSteps))
        self.isActive = !Self.terminalStates.contains(state.lowercased())
    }

    public mutating func appendStep(_ line: String) {
        steps.append(line)
        if steps.count > Self.maxSteps {
            steps.removeFirst(steps.count - Self.maxSteps)
        }
    }
}

/// What runs the checks. The live one uses upstream's Swift client; tests
/// and conformance runs use a stand-in that never touches the screen.
public protocol PilotChecks: AnyObject {
    func readiness() -> Readiness
    /// Captures one frame. `done` may be called on any thread.
    func checkScreen(_ done: @escaping @Sendable (CheckResult) -> Void)
    /// Draws the overlay for a moment. `done` may be called on any thread.
    func checkOverlay(_ done: @escaping @Sendable (CheckResult) -> Void)
}

/// Pilot's state. One thread (the toolkit's) owns it: results that arrive
/// on other threads are handed back to that thread before they land here.
public final class PilotTool {
    public static let islandPanel = "pilot"

    public private(set) var readiness: Readiness
    public private(set) var checks = CheckState()
    public private(set) var settings = PilotSettings()
    public private(set) var connection: PilotConnectionState = .disconnected
    public private(set) var task: PilotTaskSnapshot?
    public private(set) var queuedPrompt: String?
    public private(set) var lastReply: String?
    public private(set) var lastError: String?

    private let runner: PilotChecks
    private let transport: PilotSessionTransport
    private var eventForwarder: (@Sendable (PilotSessionEvent) -> Void)?

    public init(runner: PilotChecks, transport: PilotSessionTransport = DryRunPilotSessionTransport()) {
        self.runner = runner
        self.transport = transport
        self.readiness = runner.readiness()
    }

    /// Reads the permissions again: the person may have changed them.
    public func refresh() {
        readiness = runner.readiness()
    }

    /// Updates preferences and restarts the session/brain when needed.
    public func updateSettings(
        _ newSettings: PilotSettings,
        onEvent: (@Sendable (PilotSessionEvent) -> Void)? = nil
    ) {
        let previous = settings
        settings = newSettings
        if (connection.isConnected || connection.isConnecting),
           newSettings.requiresSessionRestart(comparedTo: previous)
        {
            reconnect(onEvent: onEvent)
        }
    }

    /// Connects lazily if idle, or dispatches the prompt straight to the active brain.
    @discardableResult
    public func submitPrompt(
        _ rawText: String,
        onEvent: (@Sendable (PilotSessionEvent) -> Void)? = nil
    ) -> Bool {
        let prompt = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty else { return false }

        refresh()
        guard readiness.screenRecording else {
            lastError = "Vitruvian Atrium needs Screen Recording before Pilot can see your screen."
            return false
        }

        lastError = nil
        lastReply = nil

        if connection.isConnected {
            queuedPrompt = nil
            task = PilotTaskSnapshot(id: task?.id ?? "pending", title: prompt, state: "running", label: "Thinking")
            transport.sendText(prompt)
            return true
        }

        queuedPrompt = prompt
        task = PilotTaskSnapshot(id: "pending", title: prompt, state: "queued", label: "Starting")
        if !connection.isConnecting {
            connect(onEvent: onEvent)
        } else if let onEvent {
            eventForwarder = onEvent
        }
        return true
    }

    /// Starts the brain (or connects to `settings.brainURL`) if not already active.
    public func connect(onEvent: (@Sendable (PilotSessionEvent) -> Void)? = nil) {
        if let onEvent {
            eventForwarder = onEvent
        }
        lastError = nil
        let sink: @Sendable (PilotSessionEvent) -> Void = eventForwarder ?? { [weak self] event in
            self?.handle(event)
        }
        transport.connect(settings: settings, onEvent: sink)
    }

    /// Restarts the brain and session cleanly with current settings.
    public func reconnect(onEvent: (@Sendable (PilotSessionEvent) -> Void)? = nil) {
        queuedPrompt = nil
        if var active = task, active.isActive {
            active.state = "stopped"
            active.isActive = false
            task = active
        }
        connect(onEvent: onEvent)
    }

    /// Stops any active task without tearing down the brain connection.
    public func stopTask() {
        queuedPrompt = nil
        if var active = task, active.isActive {
            active.state = "stopped"
            active.label = "Stopped"
            active.isActive = false
            task = active
        }
        transport.stopTask()
    }

    /// Disconnects the client session and terminates any bundled `pilot-brain`.
    public func disconnect() {
        queuedPrompt = nil
        if var active = task, active.isActive {
            active.state = "stopped"
            active.isActive = false
            task = active
        }
        connection = .disconnected
        transport.disconnect()
    }

    /// Applies an event emitted by `PilotSessionTransport`.
    public func handle(_ event: PilotSessionEvent) {
        switch event {
        case .startingBrain:
            connection = .startingBrain

        case .connecting:
            connection = .connecting

        case .connected(let brain, let provider):
            connection = .connected(brain: brain, provider: provider)
            lastError = nil
            if let prompt = queuedPrompt {
                queuedPrompt = nil
                task = PilotTaskSnapshot(id: "pending", title: prompt, state: "running", label: "Thinking")
                transport.sendText(prompt)
            }

        case .disconnected(let reason):
            queuedPrompt = nil
            if var current = task, current.isActive {
                current.state = "stopped"
                current.label = "Disconnected"
                current.isActive = false
                task = current
            }
            if !reason.isEmpty && reason != "stopped" {
                connection = .failed(reason)
                lastError = reason
            } else {
                connection = .disconnected
            }

        case .label(let label, let detail):
            if var current = task {
                current.label = label
                current.detail = detail
                task = current
            }

        case .taskUpdated(let id, let state, let title, let notes):
            var snapshot = task ?? PilotTaskSnapshot(id: id, title: title, state: state)
            let sameTask = snapshot.id == id || snapshot.id == "pending"
            if !sameTask {
                snapshot = PilotTaskSnapshot(id: id, title: title, state: state)
            } else {
                snapshot.id = id
                if !title.isEmpty { snapshot.title = title }
                snapshot.state = state
                snapshot.isActive = !["done", "stopped", "failed", "error", "cancelled"].contains(state.lowercased())
            }
            if let lastNote = notes.last, !lastNote.isEmpty {
                snapshot.detail = lastNote
            }
            task = snapshot

        case .say(let message):
            let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                lastReply = trimmed
            }

        case .commandDone(let verb, let ok, let via, let error):
            let step = ok
                ? "\(verb) (\(via))"
                : "\(verb) failed: \(error ?? "refused")"
            if var current = task {
                current.appendStep(step)
                task = current
            } else {
                task = PilotTaskSnapshot(id: "live", title: verb, state: ok ? "running" : "failed", steps: [step])
            }

        case .error(let code, let message):
            let readable = Self.readableError(code: code, message: message)
            lastError = readable
            if code == "brain_start" || code == "invalid_brain_url" {
                queuedPrompt = nil
                connection = .failed(readable)
            }
            if var current = task, current.isActive {
                current.state = "failed"
                current.label = "Error"
                current.detail = readable
                current.isActive = false
                task = current
            }
        }
    }

    public static func readableError(code: String, message: String) -> String {
        if code == "dry_run_only" {
            return "This brain currently runs in dry-run mode only. Switch Action mode to Dry-run in Settings."
        }
        let trimmed = message.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "Pilot hit an unexpected error (\(code))." : trimmed
    }

    /// Starts the screen check unless one is running. False when it was
    /// already running. `report` gets the result on any thread; pass it to
    /// `finishScreen(_:)` on the toolkit's thread.
    @discardableResult
    public func startScreen(report: @escaping @Sendable (CheckResult) -> Void) -> Bool {
        guard checks.screen != .running else { return false }
        refresh()
        guard readiness.screenRecording else {
            checks.screen = .failed("Vitruvian Atrium does not have Screen Recording")
            return true
        }
        checks.screen = .running
        runner.checkScreen(report)
        return true
    }

    public func finishScreen(_ result: CheckResult) {
        checks.screen = result
    }

    /// Starts the overlay check unless one is running. False when it was
    /// already running.
    @discardableResult
    public func startOverlay(report: @escaping @Sendable (CheckResult) -> Void) -> Bool {
        guard checks.overlay != .running else { return false }
        checks.overlay = .running
        runner.checkOverlay(report)
        return true
    }

    public func finishOverlay(_ result: CheckResult) {
        checks.overlay = result
    }
}
