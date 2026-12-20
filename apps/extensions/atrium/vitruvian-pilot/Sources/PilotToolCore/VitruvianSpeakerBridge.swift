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

/// Discovers an installed Vitruvian Speaker executable without crossing the
/// inter-app Swift package boundary (#82) and builds safe `--no-history --say`
/// invocations.
public enum VitruvianSpeakerBridge {
    /// Override environment variable (matches Vitruvian Speaker's own convention).
    public static let programEnvKey = "VITRUVIAN_SPEAKER_PROGRAM"
    /// Maximum characters spoken per Pilot reply to keep voice announcements crisp.
    public static let maxSpeechLength = 600
    /// Coding-agent environment keys scrubbed before running Vitruvian Speaker `--say`
    /// so replies are spoken as direct user speech instead of filtered by an agent hook switch.
    public static let scrubbedEnvKeys: Set<String> = [
        "CLAUDECODE",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_SESSION_ID",
        "ANTIGRAVITY_CONVERSATION_ID",
        "CODEX_THREAD_ID",
        "OPENCODE_SESSION_ID",
        "VITRUVIAN_SPEAKER_SOURCE",
    ]

    /// Candidate paths checked in priority order when locating Vitruvian Speaker.
    public static func candidatePaths(
        ownExecutablePath: String? = CommandLine.arguments.first,
        home: String = NSHomeDirectory(),
        environment: [String: String] = ProcessInfo.processInfo.environment
    ) -> [String] {
        var out: [String] = []
        if let override = environment[programEnvKey]?.trimmingCharacters(in: .whitespacesAndNewlines) {
            // An explicit empty override disables discovery (used by tests).
            if override.isEmpty {
                return []
            }
            out.append(override)
        }
        // Sibling Atrium extension relative to Pilot's own `bin/tool` (handles custom Atrium data dirs).
        if let own = ownExecutablePath, !own.isEmpty {
            let resolved = URL(fileURLWithPath: own).resolvingSymlinksInPath()
            let pilotRoot = resolved.deletingLastPathComponent().deletingLastPathComponent()
            let toolsDir = pilotRoot.deletingLastPathComponent()
            let sibling = toolsDir
                .appendingPathComponent("dev.vitruvian.speaker", isDirectory: true)
                .appendingPathComponent("bin/tool")
                .path
            out.append(sibling)
        }
        let homeURL = URL(fileURLWithPath: home, isDirectory: true)
        out.append(
            homeURL
                .appendingPathComponent("Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.speaker/bin/tool")
                .path
        )
        out.append("/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker")
        out.append(
            homeURL
                .appendingPathComponent("Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker")
                .path
        )
        return out
    }

    /// Returns the first executable Vitruvian Speaker binary on this Mac, or `nil`.
    public static func discoverExecutable(
        ownExecutablePath: String? = CommandLine.arguments.first,
        home: String = NSHomeDirectory(),
        environment: [String: String] = ProcessInfo.processInfo.environment,
        isExecutable: (String) -> Bool = { FileManager.default.isExecutableFile(atPath: $0) }
    ) -> String? {
        for path in candidatePaths(ownExecutablePath: ownExecutablePath, home: home, environment: environment) {
            if isExecutable(path) {
                return path
            }
        }
        return nil
    }

    /// Sanitizes Pilot text for `--no-history --say`: collapses whitespace/newlines,
    /// caps length, and strips leading `--` so text can never collide with CLI flags.
    public static func cleanForSpeech(_ raw: String) -> String? {
        let collapsed = raw
            .components(separatedBy: .whitespacesAndNewlines)
            .filter { !$0.isEmpty }
            .joined(separator: " ")
        var trimmed = collapsed.trimmingCharacters(in: .whitespacesAndNewlines)
        while trimmed.hasPrefix("--") {
            trimmed = String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces)
        }
        guard !trimmed.isEmpty else { return nil }
        if trimmed.count > maxSpeechLength {
            trimmed = String(trimmed.prefix(maxSpeechLength))
        }
        return trimmed
    }

    /// CLI arguments passed to Vitruvian Speaker (`--no-history` placed before `--say`).
    public static func arguments(for text: String) -> [String]? {
        guard let cleaned = cleanForSpeech(text) else { return nil }
        return ["--no-history", "--say", cleaned]
    }

    /// Returns a clean child environment without coding-agent markers.
    public static func childEnvironment(from base: [String: String] = ProcessInfo.processInfo.environment) -> [String: String] {
        var env = base
        for key in scrubbedEnvKeys {
            env.removeValue(forKey: key)
        }
        return env
    }
}

/// Serialized non-Live reply speaker that dispatches utterances to Vitruvian Speaker
/// out-of-process with instant cancellation and automatic fallback to macOS speech.
public final class PilotReplySpeaker: @unchecked Sendable {
    public struct RunOutcome: Equatable, Sendable {
        public var succeeded: Bool
        public var cancelled: Bool

        public init(succeeded: Bool, cancelled: Bool = false) {
            self.succeeded = succeeded
            self.cancelled = cancelled
        }
    }

    /// Executes one Vitruvian Speaker invocation synchronously on the worker queue;
    /// receives a cancellation handle installer so `stop()` can terminate an in-flight process.
    public typealias Runner = (
        _ executablePath: String,
        _ arguments: [String],
        _ environment: [String: String],
        _ registerCancel: (@escaping () -> Void) -> Void
    ) -> RunOutcome

    private let lock = NSLock()
    private let workerQueue = DispatchQueue(label: "dev.vitruvian.pilot.reply-speaker", qos: .userInitiated)
    private var generation: UInt64 = 0
    private var activeCancel: (() -> Void)?
    private var executablePath: String?
    private let runner: Runner
    private let fallback: SpeechEngine
    private let environmentProvider: () -> [String: String]
    public var onNote: ((String) -> Void)?

    public init(
        executablePath: String?,
        runner: @escaping Runner = PilotReplySpeaker.defaultRunner,
        fallback: SpeechEngine = SystemSpeech(),
        environmentProvider: @escaping () -> [String: String] = { ProcessInfo.processInfo.environment }
    ) {
        self.executablePath = executablePath
        self.runner = runner
        self.fallback = fallback
        self.environmentProvider = environmentProvider
    }

    public func setExecutablePath(_ path: String?) {
        lock.lock()
        executablePath = path
        lock.unlock()
    }

    /// Queues one reply to be spoken in order.
    public func speak(_ text: String) {
        guard let args = VitruvianSpeakerBridge.arguments(for: text),
              let cleaned = args.last
        else { return }
        lock.lock()
        let gen = generation
        let path = executablePath
        lock.unlock()

        workerQueue.async { [weak self] in
            guard let self, self.isCurrent(gen) else { return }
            guard let path, !path.isEmpty else {
                self.fallback.speak(cleaned)
                return
            }
            let env = VitruvianSpeakerBridge.childEnvironment(from: self.environmentProvider())
            let outcome = self.runner(path, args, env) { cancel in
                self.setActiveCancel(cancel, for: gen)
            }
            self.clearActiveCancel(for: gen)
            guard self.isCurrent(gen), !outcome.cancelled else { return }
            if !outcome.succeeded {
                self.onNote?("Vitruvian Speaker failed to speak; falling back to Mac system voice")
                self.fallback.speak(cleaned)
            }
        }
    }

    /// Stops any in-flight utterance immediately and drops queued lines.
    public func stop() {
        lock.lock()
        generation &+= 1
        let cancel = activeCancel
        activeCancel = nil
        lock.unlock()
        cancel?()
        fallback.stop()
    }

    private func isCurrent(_ gen: UInt64) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return generation == gen
    }

    private func setActiveCancel(_ cancel: @escaping () -> Void, for gen: UInt64) {
        var shouldRunNow = false
        lock.lock()
        if generation == gen {
            activeCancel = cancel
        } else {
            shouldRunNow = true
        }
        lock.unlock()
        if shouldRunNow {
            cancel()
        }
    }

    private func clearActiveCancel(for gen: UInt64) {
        lock.lock()
        if generation == gen {
            activeCancel = nil
        }
        lock.unlock()
    }

    /// Default subprocess runner invoking Vitruvian Speaker with a 45 s safety timeout.
    public static func defaultRunner(
        executablePath: String,
        arguments: [String],
        environment: [String: String],
        registerCancel: (@escaping () -> Void) -> Void
    ) -> RunOutcome {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executablePath)
        process.arguments = arguments
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice

        let stateLock = NSLock()
        var cancelled = false
        let done = DispatchSemaphore(value: 0)
        process.terminationHandler = { _ in done.signal() }

        registerCancel {
            stateLock.lock()
            cancelled = true
            stateLock.unlock()
            if process.isRunning {
                process.terminate()
            }
        }

        do {
            try process.run()
        } catch {
            return RunOutcome(succeeded: false, cancelled: false)
        }

        let waited = done.wait(timeout: .now() + 45)
        if waited == .timedOut {
            if process.isRunning {
                process.terminate()
            }
            stateLock.lock()
            let wasCancelled = cancelled
            stateLock.unlock()
            return RunOutcome(succeeded: false, cancelled: wasCancelled)
        }

        stateLock.lock()
        let wasCancelled = cancelled
        stateLock.unlock()
        return RunOutcome(succeeded: !wasCancelled && process.terminationStatus == 0, cancelled: wasCancelled)
    }
}
