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
//
// Shared by the standalone Vitruvian Code app and the Code feature of the
// Vitruvian desktop app. Written for Vitruvian and released under MIT by its
// copyright holder on 2026-10-09 (apps/desktop/vitruvian-atrium/UPSTREAM.md).

import AppKit
import Combine
import Darwin
import os

/// Runs the Vitruvian Code Telegram bot from its folder, edits the part of its
/// `.env` a settings page shows, and holds the chat with the agent's CLI.
/// Nothing runs at rest unless the user starts the bot or the app asks for
/// it at launch. The bot shares its PID file and log with the standalone
/// app, so either one sees a bot the other started.
///
/// It knows no app. Settings, text and how the user hears about a turn come
/// from a `VitruvianCodeHost`; the window the chat is shown in belongs to a
/// subclass, which says whether it is on screen through `isChatVisible`.
@MainActor
open class VitruvianCodeEngine: NSObject, ObservableObject {
    /// Why the last start or save did not happen, as the page reports it.
    public enum Problem: Equatable {
        case missingToken, missingBot, startFailed, saveFailed
    }

    /// Everything the service touches outside itself. `live` is the real
    /// file system, processes and preferences; tests pass doubles.
    @MainActor
    public struct Environment {
        public var defaults: UserDefaults
        public var home: String
        public var processEnvironment: [String: String]
        /// Shared with the standalone app: its PID file and log live here.
        public var stateDirectory: String
        /// Optional `--state-dir <path>` override that moves the bot folder,
        /// the app's state folder and the logs under `<path>`.
        public var stateDirectoryOverride: String?
        public var isExecutable: (String) -> Bool
        public var fileExists: (String) -> Bool
        public var readFile: (String) -> String?
        /// The last `limit` bytes of a file, for the log.
        public var readTail: (_ path: String, _ limit: Int) -> String?
        /// Writes atomically, readable by the user alone: the file holds a token.
        public var writePrivateFile: (_ path: String, _ content: String) -> Bool
        public var removeFile: (String) -> Void
        /// True only for a live process whose executable is the bundled bot-engine,
        /// so a stale PID file reused by another program is never signalled.
        public var isBotProcess: (Int32) -> Bool
        public var signal: (_ pid: Int32, _ signal: Int32) -> Void
        /// Starts the bundled bot-engine in `directory` with its output appended
        /// to the log, and reports the exit on the main actor. Returns the process id.
        public var launchBot: (_ executable: String, _ directory: String, _ logPath: String,
                                _ environment: [String: String],
                                _ onExit: @escaping @MainActor @Sendable (Int32) -> Void) throws -> Int32
        public var schedule: (_ delay: TimeInterval, _ work: @escaping @MainActor () -> Void) -> Void
        public var openFile: (String) -> Void
        /// Runs one agy turn in `directory`, delivering its output in order and
        /// then its exit status, both on the main actor.
        public var launchAgent: (_ path: String, _ arguments: [String], _ directory: String,
                                  _ environment: [String: String],
                                  _ onOutput: @escaping @MainActor @Sendable (Data) -> Void,
                                  _ onExit: @escaping @MainActor @Sendable (Int32) -> Void) throws -> VitruvianCodeRunningAgent
        private var customMakeConnection: ((AgentConnectionSpec) -> any AgentConnection)?
        internal var hasCustomMakeConnection: Bool { customMakeConnection != nil }
        /// Builds the `AgentConnection` for a turn. Defaults to `AntigravityACPConnection` when
        /// `spec.provider` is Antigravity with `.acp` selected, `ClaudeSDKConnection` when it is
        /// Claude or Ollama (claude) with `.claudeSDK` selected, and `CommandLineConnection` otherwise.
        public var makeConnection: (AgentConnectionSpec) -> any AgentConnection {
            get {
                if let customMakeConnection { return customMakeConnection }
                let current = self
                return { spec in
                    if spec.provider.route == .antigravity && spec.provider.connection == .acp {
                        return AntigravityACPConnection(spec: spec, environment: current)
                    }
                    if spec.provider.route == .registry {
                        return ACPRegistryConnection.make(spec: spec, environment: current)
                    }
                    if spec.provider.route == .claude && spec.provider.connection == .claudeACP {
                        return ACPRegistryConnection.makeClaude(spec: spec, environment: current)
                    }
                    if spec.provider.runsOnClaudeSDK {
                        return ClaudeSDKConnection(spec: spec, environment: current)
                    }
                    return CommandLineConnection(spec: spec, environment: current)
                }
            }
            set {
                customMakeConnection = newValue
            }
        }
        /// agy's or claude's recent conversations for a folder, newest first.
        /// The last argument is the app's list of archived Claude sessions.
        public var listSessions: (_ directory: String, _ provider: VitruvianCodeCLIProvider,
                                   _ hiddenClaudeSessionIDs: [String]) -> [VitruvianCodeSessionSummary]
        /// Reads past conversation turns, if present.
        public var readTranscript: (_ id: String, _ provider: VitruvianCodeCLIProvider) -> [VitruvianCodeChatMessage]?
        /// Resolves the absolute path to a transcript file if it exists.
        public var transcriptPath: (_ id: String, _ provider: VitruvianCodeCLIProvider) -> String?
        /// Reads the full raw content of a transcript file.
        public var readTranscriptRaw: (_ id: String, _ provider: VitruvianCodeCLIProvider) -> String?
        /// Runs a program to its end and gives back what it printed to
        /// standard output, whatever its exit status; nil if it could not
        /// be started. `name` is a bare name (`ollama`) or a full path.
        /// It does not run on the main thread: the program may be slow.
        public var runProgram: @Sendable (_ name: String, _ arguments: [String]) async -> String?
        /// The same, in exactly this environment (and so with its PATH, which a program that
        /// starts with `#!/usr/bin/env node` looks its interpreter up in).
        public var runProgramWithEnvironment: @Sendable (_ name: String, _ arguments: [String],
                                                        _ environment: [String: String]) async -> String?
        /// Runs a program to its end and gives back what it printed to standard output only
        /// when it exits with status 0; nil if it could not start, timed out, or exited non-zero.
        public var runProgramChecked: @Sendable (_ name: String, _ arguments: [String]) async -> String?
        /// Runs a provider's own command in `directory`, as the program at
        /// `path` with exactly these arguments: no shell reads them. What
        /// it prints and what it writes to standard error are delivered
        /// apart, each in order, and then its exit status, all on the main
        /// actor. An exit by signal is reported as the signal's number.
        public var launchCommand: (_ path: String, _ arguments: [String], _ directory: String,
                                    _ environment: [String: String],
                                    _ onOutput: @escaping @MainActor @Sendable (Data) -> Void,
                                    _ onErrorOutput: @escaping @MainActor @Sendable (Data) -> Void,
                                    _ onExit: @escaping @MainActor @Sendable (Int32) -> Void) throws -> VitruvianCodeRunningAgent
        /// Runs one piece of SQL against a SQLite file and gives back what
        /// it printed, or nil if it failed. With `readsRows` the file is
        /// opened read-only and the rows come back as JSON.
        public var runSqlite: (_ database: String, _ sql: String, _ readsRows: Bool) -> Data?
        /// The same, but not on the main thread, for work that is many
        /// statements long (Clear All: up to 200, each of which can wait two
        /// seconds on a locked index). `live` has it.
        ///
        /// Nil when an environment has none, and that is not a harmless
        /// default: Clear All then runs every statement through `runSqlite`
        /// ON THE MAIN THREAD, one after another with nothing in between,
        /// and the app is frozen until the last one is done. Only a test
        /// double should leave it out.
        public var runSqliteOffMain: (@Sendable (_ database: String, _ sql: String, _ readsRows: Bool) async -> Data?)?
        /// Candidate locations for the bundled `bot-engine` executable.
        public var botCandidates: [String]

        public init(defaults: UserDefaults,
                     home: String,
                     processEnvironment: [String: String],
                     stateDirectory: String,
                     stateDirectoryOverride: String? = nil,
                     isExecutable: @escaping (String) -> Bool,
                     fileExists: @escaping (String) -> Bool,
                     readFile: @escaping (String) -> String?,
                     readTail: @escaping (String, Int) -> String?,
                     writePrivateFile: @escaping (String, String) -> Bool,
                     removeFile: @escaping (String) -> Void,
                     isBotProcess: @escaping (Int32) -> Bool,
                     signal: @escaping (Int32, Int32) -> Void,
                     launchBot: @escaping (String, String, String, [String: String],
                                           @escaping @MainActor @Sendable (Int32) -> Void) throws -> Int32,
                     schedule: @escaping (TimeInterval, @escaping @MainActor () -> Void) -> Void,
                     openFile: @escaping (String) -> Void,
                     launchAgent: @escaping (String, [String], String, [String: String],
                                             @escaping @MainActor @Sendable (Data) -> Void,
                                             @escaping @MainActor @Sendable (Int32) -> Void) throws -> VitruvianCodeRunningAgent,
                     makeConnection: ((AgentConnectionSpec) -> any AgentConnection)? = nil,
                     listSessions: @escaping (String, VitruvianCodeCLIProvider, [String]) -> [VitruvianCodeSessionSummary] = { _, _, _ in [] },
                     readTranscript: @escaping (String, VitruvianCodeCLIProvider) -> [VitruvianCodeChatMessage]? = { _, _ in nil },
                     transcriptPath: @escaping (String, VitruvianCodeCLIProvider) -> String? = { _, _ in nil },
                     readTranscriptRaw: @escaping (String, VitruvianCodeCLIProvider) -> String? = { _, _ in nil },
                     runProgram: @escaping @Sendable (String, [String]) async -> String? = { _, _ in nil },
                     // Left out, the environment is ignored and `runProgram` answers.
                     runProgramWithEnvironment: (@Sendable (String, [String], [String: String]) async -> String?)? = nil,
                     // Left out, `runProgram` answers so existing test doubles stay compatible.
                     runProgramChecked: (@Sendable (String, [String]) async -> String?)? = nil,
                     // Left out, no command can be started, and a turn that
                     // needs one fails saying so.
                     launchCommand: @escaping (String, [String], String, [String: String],
                                               @escaping @MainActor @Sendable (Data) -> Void,
                                               @escaping @MainActor @Sendable (Data) -> Void,
                                               @escaping @MainActor @Sendable (Int32) -> Void) throws -> VitruvianCodeRunningAgent
                         = { _, _, _, _, _, _, _ in throw CocoaError(.featureUnsupported) },
                     // Left out, every statement fails, so nothing is deleted.
                     runSqlite: @escaping (String, String, Bool) -> Data? = { _, _, _ in nil },
                     // Left out, Clear All runs its statements through
                     // `runSqlite`, on the main thread: for test doubles only.
                     runSqliteOffMain: (@Sendable (String, String, Bool) async -> Data?)? = nil,
                     botCandidates: [String] = [VitruvianCodeSupport.defaultBundledBotCandidate]) {
            self.defaults = defaults
            self.home = home
            self.processEnvironment = processEnvironment
            let normalizedOverride = VitruvianCodeSupport.normalizedStateDirectoryOverride(stateDirectoryOverride)
            self.stateDirectoryOverride = normalizedOverride
            self.stateDirectory = normalizedOverride != nil
                ? VitruvianCodeSupport.defaultStateDirectory(home: home, stateDirectoryOverride: normalizedOverride)
                : stateDirectory
            self.isExecutable = isExecutable
            self.fileExists = fileExists
            self.readFile = readFile
            self.readTail = readTail
            self.writePrivateFile = writePrivateFile
            self.removeFile = removeFile
            self.isBotProcess = isBotProcess
            self.signal = signal
            self.launchBot = launchBot
            self.schedule = schedule
            self.openFile = openFile
            self.launchAgent = launchAgent
            self.customMakeConnection = makeConnection
            self.listSessions = listSessions
            self.readTranscript = readTranscript
            self.transcriptPath = transcriptPath
            self.readTranscriptRaw = readTranscriptRaw
            self.runProgram = runProgram
            self.runProgramWithEnvironment = runProgramWithEnvironment ?? { name, arguments, _ in
                await runProgram(name, arguments)
            }
            self.runProgramChecked = runProgramChecked ?? runProgram
            self.launchCommand = launchCommand
            self.runSqlite = runSqlite
            self.runSqliteOffMain = runSqliteOffMain
            self.botCandidates = botCandidates
        }

        public static var live: Environment {
            live(stateDirectoryOverride: nil)
        }

        public static func live(stateDirectoryOverride: String? = nil) -> Environment {
            let home = NSHomeDirectory()
            // A `--state-dir` copy keeps its settings in a suite of its own,
            // so it never reads or changes the real app's.
            let suiteName = VitruvianCodeSupport.normalizedStateDirectoryOverride(stateDirectoryOverride).map {
                VitruvianCodeSupport.preferencesSuiteName(
                    bundleIdentifier: Bundle.main.bundleIdentifier ?? "com.vitruviansoftware.vitruvian-code",
                    stateDirectory: $0
                )
            }
            return Environment(
                defaults: suiteName.flatMap { .init(suiteName: $0) } ?? .standard,
                home: home,
                processEnvironment: ProcessInfo.processInfo.environment,
                stateDirectory: VitruvianCodeSupport.defaultStateDirectory(
                    home: home,
                    stateDirectoryOverride: stateDirectoryOverride
                ),
                stateDirectoryOverride: stateDirectoryOverride,
                isExecutable: { FileManager.default.isExecutableFile(atPath: $0) },
                fileExists: { FileManager.default.fileExists(atPath: $0) },
                readFile: { try? String(contentsOfFile: $0, encoding: .utf8) },
                readTail: VitruvianCodeEngine.readTail,
                writePrivateFile: VitruvianCodeEngine.writePrivateFile,
                removeFile: { try? FileManager.default.removeItem(atPath: $0) },
                isBotProcess: { VitruvianCodeEngine.isBotEngineProcess($0) },
                signal: { pid, signal in _ = kill(pid, signal) },
                launchBot: VitruvianCodeEngine.launchBotEngine,
                schedule: { delay, work in DispatchQueue.main.asyncAfter(deadline: .now() + delay) { work() } },
                openFile: { NSWorkspace.shared.open(URL(fileURLWithPath: $0)) },
                launchAgent: VitruvianCodeEngine.launchAgentProcess,
                listSessions: { VitruvianCodeEngine.readSessions(home: home, directory: $0, provider: $1, hiddenClaudeSessionIDs: $2) },
                readTranscript: { VitruvianCodeEngine.readTranscript(home: home, conversationID: $0, provider: $1) },
                transcriptPath: { VitruvianCodeEngine.transcriptPath(home: home, conversationID: $0, provider: $1) },
                readTranscriptRaw: { id, provider in
                    guard let path = VitruvianCodeEngine.transcriptPath(home: home, conversationID: id, provider: provider) else { return nil }
                    return try? String(contentsOfFile: path, encoding: .utf8)
                },
                runProgram: { await VitruvianCodeEngine.runProgram(named: $0, arguments: $1) },
                runProgramWithEnvironment: { await VitruvianCodeEngine.runProgram(named: $0, arguments: $1, environment: $2) },
                runProgramChecked: { await VitruvianCodeEngine.runProgram(named: $0, arguments: $1, requireZeroExit: true) },
                launchCommand: VitruvianCodeEngine.launchCommandProcess,
                runSqlite: { VitruvianCodeEngine.runSqliteProcess($0, $1, $2) },
                runSqliteOffMain: { database, sql, readsRows in
                    await VitruvianCodeEngine.offMainThread { VitruvianCodeEngine.runSqliteProcess(database, sql, readsRows) }
                },
                botCandidates: VitruvianCodeSupport.bundledBotCandidates(for: .main))
        }
    }

    @Published public private(set) var isRunning = false
    @Published public private(set) var pid: Int32?
    @Published public private(set) var logLines: [String] = []
    @Published public private(set) var configuration = VitruvianCodeConfiguration()
    @Published public private(set) var problem: Problem?
    /// Saved while the bot runs: it reads its `.env` only at start.
    @Published public private(set) var needsRestart = false
    @Published public private(set) var agentPath: String?
    @Published public private(set) var availableModels: [VitruvianCodeModelOption] = []
    @Published public private(set) var isLoadingModels = false

    public var activeProvider: VitruvianCodeCLIProvider {
        get { configuration.activeProvider }
        set { updateActiveProvider(newValue) }
    }

    /// Built-in providers with the host's saved edits applied, then the
    /// host's own providers. Asked of the host each time, never kept.
    public var providers: [VitruvianCodeCLIProvider] {
        VitruvianCodeCLIProvider.available(saved: host.savedProviders)
    }

    /// Preset IDs from the 27-agent catalog whose CLI executables are installed on the machine or enabled in `providers`.
    public var installedCatalogPresetIDs: Set<String> {
        let detected = VitruvianCodeCatalog.installedPresets(
            pathVariable: environment.processEnvironment["PATH"] ?? "",
            home: environment.home,
            isExecutable: environment.isExecutable,
            fileExists: environment.fileExists
        ).map(\.id)
        let savedIDs = VitruvianCodeCatalog.allPresets.filter { preset in
            let cliProvider = VitruvianCodeCatalog.toCLIProvider(preset)
            return providers.contains { $0.id == cliProvider.id || $0.name.caseInsensitiveCompare(preset.name) == .orderedSame }
        }.map(\.id)
        return Set(detected).union(savedIDs)
    }

    /// A configuration as it should be held: the file knows nothing of the
    /// provider the chat uses, so whatever was just read or built gets the
    /// one the host remembers. Every assignment to `configuration` from a
    /// file goes through here, or the choice would fall back to Antigravity.
    private func withChosenProvider(_ fresh: VitruvianCodeConfiguration) -> VitruvianCodeConfiguration {
        var next = fresh
        let chosen = VitruvianCodeCLIProvider.chosen(id: host.chosenProviderID, among: providers)
        next.activeProvider = chosen.withDefaultConnection
        next.model = resolvedModel(for: chosen, fallback: fresh.model)
        return next
    }

    private func resolvedModel(for provider: VitruvianCodeCLIProvider, fallback: String) -> String {
        if let remembered = host.chosenModels[provider.id] {
            return remembered
        }
        if provider.id == VitruvianCodeCLIProvider.antigravity.id || (!provider.isBuiltIn && host.chosenModels.isEmpty) {
            return fallback
        }
        return ""
    }

    /// The host's text as it is right now, for a view that shows some of it.
    public var hostStrings: VitruvianCodeHostStrings { host.strings }

    /// What a page says while the active provider's program cannot be
    /// found, naming that program; nil when it is there. The chat says the
    /// same in its error bubble when a prompt is sent.
    public var missingProgramText: String? {
        agentPath == nil
            ? host.strings.missingProgram(of: configuration.activeProvider, model: configuration.model) : nil
    }

    public let session: VitruvianCodeQuickPromptSession
    private let environment: Environment

    /// The installer Settings adds and removes ACP registry agents with: the
    /// real network and programs, installing under this app's state folder.
    /// Installing happens only when Settings calls `install`.
    public func makeRegistryInstaller() -> ACPRegistryInstaller {
        ACPRegistryInstaller(
            stateDirectory: environment.stateDirectory,
            host: .live(home: environment.home),
            environment: VitruvianCodeSupport.childEnvironment(base: environment.processEnvironment, home: environment.home))
    }
    private let host: any VitruvianCodeHost
    /// The bot this app launched, as opposed to one adopted from the PID file.
    private var managedPID: Int32?
    private var pollTimer: Timer?
    private var didAutoStart = false
    private var didSweepStorage = false
    /// The settings file the configuration held was really read from (or
    /// written to), nil while nothing has been: `load()` keeps settings
    /// only for the file they came from.
    private var settingsReadFrom: String?
    private var envFileModel = ""
    private var chatOverrides: VitruvianCodeConfiguration?
    private var discoveredModelsByRoute: [VitruvianCodeProviderRoute: [VitruvianCodeModelOption]] = [:]
    private var modelFetchGeneration = 0

    /// A bot gets this long to stop on SIGTERM before it is killed.
    public static let stopGrace: TimeInterval = 3

    public init(environment: Environment, host: any VitruvianCodeHost) {
        self.environment = environment
        self.host = host
        session = VitruvianCodeQuickPromptSession(environment: environment, host: host)
        super.init()
        // Before any file is read the chat already runs the remembered provider.
        configuration = withChosenProvider(configuration)
        availableModels = VitruvianCodeSupport.defaultModels(for: configuration.activeProvider.route)
        session.engine = self
        // The closure keeps the host itself, so a turn that outlives the
        // engine is still reported. With no engine there is no window to be
        // away from, so that report is the in-app one alone, as it is for a
        // session built without an engine.
        session.onTurnFinished = { [weak self, host] notice in
            host.turnFinished(notice, isChatVisible: self?.isChatVisible ?? true)
        }
    }

    /// Whether the user can see the chat right now. The engine has no
    /// window, so a subclass that shows one overrides this.
    open var isChatVisible: Bool { false }

    // MARK: - Paths

    public var statePaths: VitruvianCodeStatePaths {
        VitruvianCodeSupport.statePaths(
            configuredBotDirectory: host.configuredBotDirectory,
            home: environment.home,
            defaultStateDirectory: environment.stateDirectory,
            stateDirectoryOverride: environment.stateDirectoryOverride
        )
    }

    public var botDirectory: String { statePaths.botDirectory }
    public var envFilePath: String { statePaths.envFilePath }
    public var envExamplePath: String { statePaths.envExamplePath }
    public var stateDirectory: String { statePaths.stateDirectory }
    public var logsDirectory: String { statePaths.logsDirectory }
    public var logPath: String { statePaths.logPath }
    public var pidFilePath: String { statePaths.pidFilePath }
    private func locateBundledBot() -> String? {
        VitruvianCodeSupport.locateBundledBot(
            environment: environment.processEnvironment,
            candidates: environment.botCandidates,
            isExecutable: environment.isExecutable
        )
    }

    public var isBotInstalled: Bool { locateBundledBot() != nil }

    /// The current problem in words, from the host's text as it is right now;
    /// nil when there is none.
    public var problemDescription: String? {
        switch problem {
        case nil: return nil
        case .missingToken?: return host.strings.problemMissingToken
        case .missingBot?: return host.strings.problemMissingBot
        case .startFailed?: return host.strings.problemStartFailed
        case .saveFailed?: return host.strings.problemSaveFailed
        }
    }

    // MARK: - App lifecycle

    /// The app took the feature away: nothing stays resident, the bot included.
    public func stopAfterUninstall() {
        stopPolling()
        session.stopConnection()
        if isRunning || managedPID != nil { stop() }
        didAutoStart = false
    }

    /// Once per launch, and only when asked for: a bot already running
    /// (started by the standalone app, say) is adopted instead.
    public func startOncePerLaunch() {
        sweepStorageOncePerLaunch()
        if !didAutoStart {
            didAutoStart = true
            refreshStatus()
            if host.startsBotAtLaunch, !isRunning {
                start()
            }
        }
    }

    /// Once per launch: finishes any chat delete an earlier run was cut
    /// short in, off the main thread (`VitruvianCodeStorageSweep`).
    public func sweepStorageOncePerLaunch() {
        guard !didSweepStorage else { return }
        didSweepStorage = true
        session.sweepStorage(configuration: configuration)
    }

    /// The bot outlives the app, as it does the standalone one; only the
    /// reply in flight and any open chat connection belong to this process.
    public func stopForQuit() {
        session.stopConnection()
        stopPolling()
    }

    public nonisolated static let quitStopTimeout: TimeInterval = 5.0

    /// Stops polling and awaits termination of every live connection and process group
    /// held by the open chat before the app or extension exits.
    public func stopAll() async {
        stopPolling()
        await session.stopAll()
    }

    /// Bounded `stopAll()` for app termination paths (`applicationShouldTerminate`).
    public func stopAll(timeout: TimeInterval) async {
        var completed = false
        let stopTask = Task { @MainActor in
            await self.stopAll()
            completed = true
        }
        let deadline = ProcessInfo.processInfo.systemUptime + max(0.01, timeout)
        while !completed && ProcessInfo.processInfo.systemUptime < deadline {
            try? await Task.sleep(nanoseconds: 10_000_000)
        }
        stopTask.cancel()
    }

    // MARK: - Configuration

    /// Reads the bot's `.env` and finds the agent, for the page.
    ///
    /// A file that is there but cannot be read, or reads as nothing but
    /// blank lines (no permission, or caught in the middle of being
    /// rewritten), says nothing: the settings last read from that same file
    /// are kept. Taking the empty configuration for it would drop the token
    /// and the whitelist and put the approval mode at its `yolo` default,
    /// so the chat's next turn would skip every permission prompt.
    ///
    /// A file that is not there at all is different. That is a first
    /// launch, or the user removed it, and the bot with no file has no
    /// settings either: the configuration is the empty one. So it is on a
    /// first read that fails, which has nothing to keep.
    public func load() {
        let path = envFilePath
        let text = environment.readFile(path)
        let saysSomething = text.map { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty } ?? false
        if !saysSomething, environment.fileExists(path), settingsReadFrom == path {
            // Only the chosen provider is asked for again, as on any load.
            configuration = withChosenProvider(configuration)
        } else if !saysSomething, settingsReadFrom == nil, let overrides = chatOverrides {
            configuration = withChosenProvider(overrides)
        } else {
            let parsed = text.map(VitruvianCodeEnvFile.parse) ?? VitruvianCodeConfiguration()
            envFileModel = parsed.model
            configuration = withChosenProvider(parsed)
            settingsReadFrom = saysSomething ? path : nil
            if saysSomething { chatOverrides = nil }
        }
        agentPath = locateProgram(of: configuration.activeProvider)
        syncAvailableModels()
    }

    /// Sets the model used for the active provider and remembers it per provider.
    public func selectModel(_ model: String) {
        let trimmed = model.trimmingCharacters(in: .whitespaces)
        var models = host.chosenModels
        models[configuration.activeProvider.id] = trimmed
        host.chosenModels = models
        configuration.model = trimmed
        agentPath = locateProgram(of: configuration.activeProvider)
    }

    /// Switches the chat to `provider` and has the host remember it.
    public func updateActiveProvider(_ provider: VitruvianCodeCLIProvider) {
        let previous = configuration.activeProvider
        host.chosenProviderID = provider.id
        var next = configuration
        next.activeProvider = provider.withDefaultConnection
        next.model = resolvedModel(for: provider, fallback: envFileModel)
        configuration = next
        agentPath = locateProgram(of: provider)
        if provider.id != previous.id || provider.route != previous.route || provider.connection != previous.connection {
            session.resetLiveConnectionState(keepingWorktree: true, clearingSlashCommands: true)
        }
        syncAvailableModels()
        session.refreshSessions(configuration: configuration)
    }

    /// Enables a preset from the 27-agent catalog, saving it to `host.savedProviders` when it is not built-in, and activates it.
    public func enableCatalogPreset(_ preset: VitruvianCodeCatalogPreset) {
        let provider = VitruvianCodeCatalog.toCLIProvider(preset)
        if !provider.isBuiltIn, !host.savedProviders.contains(where: { $0.id == provider.id }) {
            var saved = host.savedProviders
            saved.append(provider)
            host.savedProviders = saved
        }
        updateActiveProvider(provider)
    }

    /// The host's saved providers, or its choice among them, changed without
    /// the engine being asked: an app whose settings page saves them itself
    /// calls this afterwards, so the chat follows without a new engine.
    ///
    /// The chat moves to the provider the host now names, as it is now
    /// listed (an edited command included). A choice that names a provider
    /// no longer listed is given up for Antigravity and the host is told,
    /// which is what the standalone's Settings did when the chosen provider
    /// was removed. Nothing is published when nothing changed.
    public func providersChanged() {
        let listed = providers
        if let id = host.chosenProviderID, !listed.contains(where: { $0.id == id }) {
            host.chosenProviderID = VitruvianCodeCLIProvider.antigravity.id
        }
        let next = VitruvianCodeCLIProvider.chosen(id: host.chosenProviderID, among: listed).withDefaultConnection
        let previous = configuration.activeProvider
        guard next != previous else { return }
        var updated = configuration
        updated.activeProvider = next
        updated.model = resolvedModel(for: next, fallback: envFileModel)
        configuration = updated
        agentPath = locateProgram(of: next)
        if next.id != previous.id || next.route != previous.route || next.connection != previous.connection {
            session.resetLiveConnectionState(keepingWorktree: true, clearingSlashCommands: true)
        }
        syncAvailableModels()
        // Another provider, or the same one now run another way, has other
        // conversations; a changed name or flag does not.
        if next.id != previous.id || next.route != previous.route {
            session.refreshSessions(configuration: configuration)
        }
    }

    // MARK: ACP registry agents

    // Every settings page adds, updates and removes registry agents through
    // these, so the standalone's picker and the tool's page save the same
    // provider the same way (T3 Code has one add-agent flow for all its
    // clients). `list` installs and uninstalls; these save the result.

    /// Installs `agent` through `list` and saves the provider that runs it
    /// with the host's own. Nil when the install failed: `list.errors` says why.
    public func addRegistryAgent(_ agent: ACPRegistry.Agent, with list: ACPRegistryAgentList) async -> VitruvianCodeCLIProvider? {
        guard let provider = await list.add(agent, existing: providers) else { return nil }
        host.savedProviders = host.savedProviders + [provider]
        providersChanged()
        return provider
    }

    /// Moves the provider that runs `agent` to the version `agent` lists,
    /// keeping its id. Nil when no provider runs it or the install failed.
    /// That includes the built-in Claude Code on Claude ACP, which keeps the
    /// adapter's version (`claude-acp`) on itself.
    public func updateRegistryAgent(_ agent: ACPRegistry.Agent, with list: ACPRegistryAgentList) async -> VitruvianCodeCLIProvider? {
        let saved = providers
        guard let current = saved.first(where: { $0.registryAgent?.agentID == agent.id }),
              let moved = await list.update(current, to: agent, others: saved) else { return nil }
        let stored = host.savedProviders
        host.savedProviders = stored.contains { $0.id == moved.id }
            ? stored.map { $0.id == moved.id ? moved : $0 }
            : stored + [moved]
        providersChanged()
        return moved
    }

    /// Takes every provider of the user's that runs the registry agent
    /// `agentID` out of the saved list, then removes the installed copies no
    /// provider runs any more. A chat on one of them falls back to Antigravity.
    public func removeRegistryAgent(_ agentID: String, with list: ACPRegistryAgentList) async {
        let removed = host.savedProviders.filter { !$0.isBuiltIn && $0.registryAgent?.agentID == agentID }
        guard !removed.isEmpty else { return }
        let ids = Set(removed.map(\.id))
        host.savedProviders = host.savedProviders.filter { !ids.contains($0.id) }
        providersChanged()
        let remaining = providers
        for provider in removed { await list.removed(provider, remaining: remaining) }
    }

    private func syncAvailableModels() {
        let route = configuration.activeProvider.route
        availableModels = discoveredModelsByRoute[route] ?? VitruvianCodeSupport.defaultModels(for: route)
        hideClaudeModelsTheInstalledVersionCannotRun()
    }

    /// With Claude on the Agent SDK, drops the listed models the installed `claude` is too old
    /// for (T3 Code's `resolveClaudeModelsForVersion`). It asks `claude --version` once for each
    /// time the list is rebuilt; a version that cannot be read hides nothing.
    private func hideClaudeModelsTheInstalledVersionCannotRun() {
        let provider = configuration.activeProvider
        guard provider.route == .claude, provider.connection == .claudeSDK,
              let path = agentPath else { return }
        modelFetchGeneration += 1
        let generation = modelFetchGeneration
        // Read in the environment the connection launches the helper in, as its own check is.
        let launchEnvironment = ClaudeSDKSupport.helperEnvironment(
            base: environment.processEnvironment,
            home: environment.home,
            configDirectory: provider.claudeConfigDirectory
        )
        let runProgram = environment.runProgramWithEnvironment
        Task { @MainActor [weak self] in
            let output = await runProgram(path, ["--version"], launchEnvironment)
            guard let self, self.modelFetchGeneration == generation,
                  let version = ClaudeSDKSupport.parseVersion(output),
                  self.configuration.activeProvider.route == .claude else { return }
            self.availableModels = ClaudeSDKSupport.visibleModels(self.availableModels, version: version)
        }
    }

    /// Queries the active provider's CLI (for example `agy models`, `opencode models`,
    /// or `ollama list`) to refresh `availableModels`, falling back to the built-in
    /// list when the command is unavailable or prints no models.
    public func refreshModels() {
        let provider = configuration.activeProvider
        let route = provider.route
        modelFetchGeneration += 1
        let generation = modelFetchGeneration
        if let cached = discoveredModelsByRoute[route] {
            availableModels = cached
        } else {
            availableModels = VitruvianCodeSupport.defaultModels(for: route)
        }
        let query: (program: String, args: [String])?
        switch route {
        case .antigravity:
            query = ("agy", ["models"])
        case .opencode:
            query = ("opencode", ["models"])
        case .ollama:
            query = ("ollama", ["list"])
        case .claude, .custom, .registry:
            query = nil
        }
        guard let query else {
            isLoadingModels = false
            hideClaudeModelsTheInstalledVersionCannotRun()
            return
        }
        isLoadingModels = true
        let runProgram = environment.runProgram
        Task { @MainActor [weak self] in
            let output = await runProgram(query.program, query.args)
            guard let self, self.modelFetchGeneration == generation else { return }
            self.isLoadingModels = false
            if let output {
                let parsed = VitruvianCodeSupport.parseModelOptions(for: route, raw: output)
                if !parsed.isEmpty {
                    self.discoveredModelsByRoute[route] = parsed
                    if self.configuration.activeProvider.route == route {
                        self.availableModels = parsed
                    }
                }
            }
        }
    }

    /// Where the program that runs `provider`'s turns is, for the page to
    /// say when it is missing. For a command of the user's own that is the
    /// first word of its template, looked for where the session will look
    /// when it runs it; the session finds it again for each turn, because
    /// the word may have the model in it.
    private func locateProgram(of provider: VitruvianCodeCLIProvider) -> String? {
        switch provider.route {
        case .antigravity:
            // agy keeps its own lookup, AGY_BIN included.
            return VitruvianCodeSupport.locateAgent(named: provider.executableName,
                                                 environment: environment.processEnvironment,
                                                 home: environment.home,
                                                 isExecutable: environment.isExecutable)
        case .claude where provider.connection == .claudeACP:
            // The Claude ACP adapter installed from Settings, or nothing: a turn never installs.
            return ACPRegistryConnection.claudeAdapterInstall(stateDirectory: environment.stateDirectory,
                                                              recorded: provider.registryAgent)?.executablePath
        case .claude, .ollama, .opencode:
            return VitruvianCodeSupport.locateChatProgram(named: provider.executableName,
                                                       environment: environment.processEnvironment,
                                                       home: environment.home,
                                                       isExecutable: environment.isExecutable,
                                                       fileExists: environment.fileExists)
        case .registry:
            // The copy the user installed from Settings, or nothing: a turn never installs.
            guard let agent = provider.registryAgent else { return nil }
            return ACPRegistryInstaller.installedReceipt(stateDirectory: environment.stateDirectory,
                                                         agentID: agent.agentID, version: agent.version)?.executablePath
        case .custom:
            break
        }
        guard let command = VitruvianCodeSupport.providerCommand(template: provider.commandTemplate, prompt: "",
                                                              model: configuration.model),
              !command.executable.isEmpty else { return nil }
        return VitruvianCodeSupport.executablePath(named: command.executable,
                                                pathVariable: environment.processEnvironment["PATH"] ?? "",
                                                isExecutable: environment.isExecutable,
                                                fileExists: environment.fileExists)
    }

    /// Writes the page's values into the `.env`, keeping the rest of it.
    @discardableResult
    public func save(_ next: VitruvianCodeConfiguration) -> Bool {
        let chosen = VitruvianCodeCLIProvider.chosen(id: host.chosenProviderID, among: providers)
        if next.model != configuration.model {
            var models = host.chosenModels
            models[chosen.id] = next.model
            host.chosenModels = models
        }
        var forEnv = next
        if chosen.id != VitruvianCodeCLIProvider.antigravity.id {
            forEnv.model = host.chosenModels[VitruvianCodeCLIProvider.antigravity.id] ?? envFileModel
        }
        let content = VitruvianCodeEnvFile.render(forEnv, over: environment.readFile(envFilePath))
        guard environment.writePrivateFile(envFilePath, content) else {
            problem = .saveFailed
            return false
        }
        let parsed = VitruvianCodeEnvFile.parse(content)
        envFileModel = parsed.model
        var updated = withChosenProvider(parsed)
        if chosen.id != VitruvianCodeCLIProvider.antigravity.id, host.chosenModels[chosen.id] == nil {
            updated.model = next.model
        }
        configuration = updated
        // What was just written is what the file says.
        settingsReadFrom = envFilePath
        chatOverrides = nil
        problem = nil
        if isRunning { needsRestart = true }
        return true
    }

    /// Applies a configuration change chosen in the chat header or via a
    /// slash command. Writes to `.env` when the bot folder exists; otherwise
    /// keeps the setting in memory without raising `.missingBot`.
    @discardableResult
    public func updateChatConfiguration(_ next: VitruvianCodeConfiguration) -> Bool {
        if environment.fileExists(botDirectory) {
            return save(next)
        }
        let chosen = VitruvianCodeCLIProvider.chosen(id: host.chosenProviderID, among: providers)
        if next.model != configuration.model {
            var models = host.chosenModels
            models[chosen.id] = next.model
            host.chosenModels = models
        }
        var updated = next
        updated.activeProvider = chosen.withDefaultConnection
        updated.model = resolvedModel(for: chosen, fallback: next.model)
        if chosen.id != VitruvianCodeCLIProvider.antigravity.id, host.chosenModels[chosen.id] == nil {
            updated.model = next.model
        }
        chatOverrides = updated
        configuration = updated
        agentPath = locateProgram(of: chosen)
        return true
    }

    // MARK: - Bot

    /// Brings `isRunning` in line with the processes: the one this app
    /// launched, or the one the PID file names if it is still `bot-engine`.
    public func refreshStatus() {
        if let managedPID {
            setRunning(managedPID)
            return
        }
        if let text = environment.readFile(pidFilePath),
           let recorded = VitruvianCodeSupport.processID(fromPIDFile: text),
           environment.isBotProcess(recorded) {
            setRunning(recorded)
            return
        }
        if environment.fileExists(pidFilePath) { environment.removeFile(pidFilePath) }
        setRunning(nil)
    }

    public func start() {
        refreshStatus()
        guard !isRunning else { return }
        load()
        guard let botExecutable = locateBundledBot() else { problem = .missingBot; return }
        guard configuration.isConfigured else { problem = .missingToken; return }
        let childEnvironment = VitruvianCodeSupport.childEnvironment(base: environment.processEnvironment,
                                                                  home: environment.home)
        do {
            let launched = try environment.launchBot(botExecutable, botDirectory, logPath, childEnvironment) { [weak self] exited in
                self?.botDidExit(exited)
            }
            managedPID = launched
            _ = environment.writePrivateFile(pidFilePath, "\(launched)")
            problem = nil
            needsRestart = false
            setRunning(launched)
            readLog()
        } catch {
            problem = .startFailed
        }
    }

    /// SIGTERM, then SIGKILL if the bot is still there after the grace
    /// period. Only the recorded bot is signalled, never a match by name.
    public func stop(then next: (@MainActor () -> Void)? = nil) {
        refreshStatus()
        guard let target = pid else {
            next?()
            return
        }
        environment.signal(target, SIGTERM)
        managedPID = nil
        environment.removeFile(pidFilePath)
        needsRestart = false
        setRunning(nil)
        awaitExit(of: target, remaining: Self.stopGrace, then: next)
    }

    public func restart() {
        stop { [weak self] in self?.start() }
    }

    public func openLog() {
        guard environment.fileExists(logPath) else { return }
        environment.openFile(logPath)
    }

    private func awaitExit(of target: Int32, remaining: TimeInterval, then next: (@MainActor () -> Void)?) {
        guard environment.isBotProcess(target) else {
            next?()
            return
        }
        guard remaining > 0 else {
            environment.signal(target, SIGKILL)
            next?()
            return
        }
        let step = 0.25
        environment.schedule(step) { [weak self] in
            self?.awaitExit(of: target, remaining: remaining - step, then: next)
        }
    }

    private func botDidExit(_ exited: Int32) {
        guard managedPID == exited else { return }
        managedPID = nil
        if let text = environment.readFile(pidFilePath),
           VitruvianCodeSupport.processID(fromPIDFile: text) == exited {
            environment.removeFile(pidFilePath)
        }
        setRunning(nil)
        readLog()
    }

    private func setRunning(_ next: Int32?) {
        if pid != next { pid = next }
        if isRunning != (next != nil) { isRunning = next != nil }
    }

    // MARK: - Polling

    /// Only while the page is up: nothing polls at rest.
    public func startPolling() {
        load()
        refreshStatus()
        readLog()
        guard pollTimer == nil else { return }
        let timer = Timer(timeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.refreshStatus()
                self?.readLog()
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        pollTimer = timer
    }

    public func stopPolling() {
        pollTimer?.invalidate()
        pollTimer = nil
    }

    private func readLog() {
        let next = environment.readTail(logPath, 16 * 1024).map { VitruvianCodeSupport.tail($0) } ?? []
        if next != logLines { logLines = next }
    }

    // MARK: - Live effects

    nonisolated private static func readTail(_ path: String, _ limit: Int) -> String? {
        guard let handle = FileHandle(forReadingAtPath: path) else { return nil }
        defer { try? handle.close() }
        guard let end = try? handle.seekToEnd() else { return nil }
        let start = end > UInt64(limit) ? end - UInt64(limit) : 0
        guard (try? handle.seek(toOffset: start)) != nil, let data = try? handle.readToEnd() else { return nil }
        var text = String(decoding: data, as: UTF8.self)
        // A cut first line is noise; drop it unless the read began at the top.
        if start > 0, let newline = text.firstIndex(of: "\n") {
            text = String(text[text.index(after: newline)...])
        }
        return text
    }

    /// Writes `content` to `path` so no one else can read it at any moment: the folder is made
    /// 0700 where it is made here, the content goes to a temporary file created with
    /// `open(O_CREAT | O_EXCL | O_NOFOLLOW, 0600)` (so it never exists with wider rights, and a
    /// planted symlink at its name is refused, not followed), is flushed with `fsync`, and is
    /// renamed over `path`. A symlink at `path` itself is replaced, not written through.
    nonisolated static func writePrivateFile(_ path: String, _ content: String) -> Bool {
        writePrivateFile(path, content, temporaryName: ".\(UUID().uuidString).tmp")
    }

    /// `temporaryName` is the name of the temporary file in `path`'s folder; a test gives one
    /// to plant a symlink at it.
    nonisolated static func writePrivateFile(_ path: String, _ content: String, temporaryName: String) -> Bool {
        let url = URL(fileURLWithPath: path)
        let folder = url.deletingLastPathComponent().path
        do {
            try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true,
                                                    attributes: [.posixPermissions: 0o700])
        } catch {
            return false
        }
        let temporary = (folder as NSString).appendingPathComponent(temporaryName)
        let descriptor = Darwin.open(temporary, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
        guard descriptor >= 0 else { return false }
        var written = false
        defer {
            _ = Darwin.close(descriptor)
            if !written { _ = Darwin.unlink(temporary) }
        }
        let bytes = Array(content.utf8)
        var offset = 0
        while offset < bytes.count {
            let count = bytes[offset...].withUnsafeBytes { Darwin.write(descriptor, $0.baseAddress, $0.count) }
            if count < 0 {
                if errno == EINTR { continue }
                return false
            }
            offset += count
        }
        guard Darwin.fsync(descriptor) == 0, Darwin.rename(temporary, path) == 0 else { return false }
        written = true
        return true
    }

    nonisolated private static func isBotEngineExecutablePath(_ path: String) -> Bool {
        VitruvianCodeSupport.isBotExecutableFileName((path as NSString).lastPathComponent)
    }

    nonisolated public static func isBotEngineProcess(_ pid: Int32) -> Bool {
        guard pid > 0, kill(pid, 0) == 0 || errno == EPERM else { return false }
        var buffer = [CChar](repeating: 0, count: Int(MAXPATHLEN) * 4)
        guard proc_pidpath(pid, &buffer, UInt32(buffer.count)) > 0 else { return false }
        return isBotEngineExecutablePath(String(cString: buffer))
    }

    nonisolated public static func isBotEngineProcess(_ commandLine: String) -> Bool {
        let trimmed = commandLine.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        if let quote = trimmed.first, quote == "\"" || quote == "'" {
            let rest = trimmed.dropFirst()
            guard let endQuote = rest.firstIndex(of: quote) else { return false }
            return isBotEngineExecutablePath(String(rest[..<endQuote]))
        }
        if let firstToken = trimmed.split(whereSeparator: \.isWhitespace).first,
           isBotEngineExecutablePath(String(firstToken)) {
            return true
        }
        // Unquoted `ps` command lines preserve spaces inside `.app` bundle paths.
        let bundleMarker = ".app/"
        guard trimmed.hasPrefix("/"),
              let appRange = trimmed.range(of: bundleMarker),
              !trimmed[..<appRange.lowerBound].contains(" /") else {
            return false
        }
        // The helper is `bot-engine`, or the thin copy a universal app holds.
        return VitruvianCodeSupport.botExecutableFileNames.contains { name in
            guard let exeRange = trimmed.range(of: "/\(name)", range: appRange.upperBound..<trimmed.endIndex),
                  exeRange.upperBound == trimmed.endIndex || trimmed[exeRange.upperBound].isWhitespace,
                  !trimmed[appRange.upperBound..<exeRange.lowerBound].contains(where: \.isWhitespace) else {
                return false
            }
            return true
        }
    }

    nonisolated public static func launchBotEngine(_ executable: String, _ directory: String, _ logPath: String,
                                                   _ environment: [String: String],
                                                   _ onExit: @escaping @MainActor @Sendable (Int32) -> Void) throws -> Int32 {
        let logURL = URL(fileURLWithPath: logPath)
        try FileManager.default.createDirectory(at: logURL.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        let directoryURL = URL(fileURLWithPath: directory)
        try FileManager.default.createDirectory(at: directoryURL, withIntermediateDirectories: true)
        // A fresh log per start, as the standalone app keeps it: bounded,
        // and the page's tail is this run's.
        guard FileManager.default.createFile(atPath: logPath, contents: nil),
              let log = FileHandle(forWritingAtPath: logPath) else {
            throw CocoaError(.fileWriteUnknown)
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executable)
        process.arguments = []
        process.currentDirectoryURL = directoryURL
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = log
        process.standardError = log
        process.terminationHandler = { finished in
            let exited = finished.processIdentifier
            try? log.close()
            DispatchQueue.main.async { onExit(exited) }
        }
        do {
            try process.run()
        } catch {
            try? log.close()
            throw error
        }
        return process.processIdentifier
    }

    /// Runs a program on a background queue and returns its standard
    /// output; what it prints to standard error is dropped and its exit
    /// status is not looked at, as the standalone app has it. A bare name
    /// is looked for where that app looks; one found nowhere is still tried
    /// in Homebrew's folder, where it then fails to start and gives nil.
    ///
    /// The limit is a hard one: `timeLimit` seconds after the start (20 for
    /// the real lookups, as the standalone app gives `agy`) the caller is
    /// given nil, whatever the program is doing, unless it has already
    /// finished. That holds for a program that ignores a polite stop and for
    /// one whose child keeps the output open: the answer does not wait for
    /// either. At the limit the program is sent SIGTERM, and SIGKILL one
    /// second later if it is still running, and the reading thread is told
    /// to stop and ends within a moment (it never waits on the output
    /// without a short time limit of its own). What is not guaranteed: a
    /// grandchild that outlives the program is not looked for, so it may
    /// keep running; it no longer holds anything up. The limit is a
    /// parameter only so a test can use a short one.
    nonisolated public static func runProgram(named name: String, arguments: [String],
                                              environment: [String: String]? = nil,
                                              timeLimit: TimeInterval = 20,
                                              requireZeroExit: Bool = false) async -> String? {
        let files = FileManager.default
        let path = VitruvianCodeSupport.executablePath(
            named: name,
            pathVariable: (environment ?? ProcessInfo.processInfo.environment)["PATH"] ?? "",
            isExecutable: { files.isExecutableFile(atPath: $0) },
            fileExists: { files.fileExists(atPath: $0) })
            ?? (name.hasPrefix("/") ? name : "/opt/homebrew/bin/" + name)
        return await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let process = Process()
                let output = Pipe()
                process.executableURL = URL(fileURLWithPath: path)
                process.arguments = arguments
                if let environment { process.environment = environment }
                process.standardOutput = output
                process.standardError = FileHandle.nullDevice
                do {
                    try process.run()
                } catch {
                    continuation.resume(returning: nil)
                    return
                }
                // Starting the process has already closed this side's copy of
                // the write end, so only the child holds it and its exit
                // reaches the reader as end of output. Standard error goes
                // to the null device, so no pipe but the one being read can fill.
                let reader = output.fileHandleForReading
                // True once the answer has been given, by whichever of the
                // reading below and the watchdog gets there first. The one
                // that flips it is the one that resumes the continuation,
                // so it is resumed once, whatever the order of events.
                let answered = OSAllocatedUnfairLock(initialState: false)
                let watchdog = DispatchWorkItem {
                    guard claimAnswer(answered) else { return }
                    // Give the answer first, so the caller is not kept
                    // waiting by anything below.
                    if process.isRunning { process.terminate() }
                    continuation.resume(returning: nil)
                    DispatchQueue.global().asyncAfter(deadline: .now() + 1) {
                        if process.isRunning { _ = kill(process.processIdentifier, SIGKILL) }
                    }
                }
                DispatchQueue.global().asyncAfter(deadline: .now() + timeLimit, execute: watchdog)

                // Read in short turns, so a read never waits on a pipe that
                // nothing will close: the watchdog's claim is seen within
                // a tenth of a second and the loop ends.
                var data = Data()
                var chunk = [UInt8](repeating: 0, count: 4096)
                var descriptor = pollfd(fd: reader.fileDescriptor, events: Int16(POLLIN), revents: 0)
                while !answered.withLock({ $0 }) {
                    descriptor.revents = 0
                    let ready = Darwin.poll(&descriptor, 1, 100)
                    if ready < 0 {
                        if errno == EINTR { continue }
                        break
                    }
                    if ready == 0 { continue }
                    let count = Darwin.read(reader.fileDescriptor, &chunk, chunk.count)
                    if count > 0 {
                        data.append(contentsOf: chunk[0..<count])
                    } else if count == 0 || (errno != EINTR && errno != EAGAIN) {
                        break
                    }
                }
                try? reader.close()
                // The output has ended, so the program is ending; if it is
                // not, the watchdog still ends it at the limit.
                process.waitUntilExit()
                watchdog.cancel()
                if claimAnswer(answered) {
                    if requireZeroExit && (process.terminationReason != .exit || process.terminationStatus != 0) {
                        continuation.resume(returning: nil)
                    } else {
                        continuation.resume(returning: String(data: data, encoding: .utf8))
                    }
                }
            }
        }
    }

    /// Takes the right to give the answer, once: true for the first caller only.
    nonisolated private static func claimAnswer(_ answered: OSAllocatedUnfairLock<Bool>) -> Bool {
        answered.withLock { done in
            if done { return false }
            done = true
            return true
        }
    }

    /// Output is read on a thread of its own until EOF, and each chunk is
    /// queued to the main thread before the exit is, so the session sees the
    /// whole reply before the turn ends.
    nonisolated private static func launchAgentProcess(_ path: String, _ arguments: [String], _ directory: String,
                                                       _ environment: [String: String],
                                                       _ onOutput: @escaping @MainActor @Sendable (Data) -> Void,
                                                       _ onExit: @escaping @MainActor @Sendable (Int32) -> Void) throws -> VitruvianCodeRunningAgent {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: path)
        process.arguments = arguments
        process.currentDirectoryURL = URL(fileURLWithPath: directory)
        process.environment = environment
        let input = Pipe()
        process.standardInput = input
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = pipe
        try process.run()
        let started = process.processIdentifier
        ChildProcesses.shared.add(started, leadsGroup: false)
        // Only the child keeps the write end, so its exit reaches the reader as EOF.
        try? pipe.fileHandleForWriting.close()
        try? input.fileHandleForReading.close()
        let writer = AgentInput(input.fileHandleForWriting)
        // Only a turn reading stream-json has anything written to it; any
        // other sees its input end at once, as it did from /dev/null, so
        // one that waits to be asked something ends instead of hanging.
        if !arguments.contains("--input-format") { writer.close() }
        let reader = pipe.fileHandleForReading
        Thread.detachNewThread {
            while true {
                let chunk = reader.availableData
                if chunk.isEmpty { break }
                DispatchQueue.main.async { onOutput(chunk) }
            }
            process.waitUntilExit()
            ChildProcesses.shared.remove(started)
            writer.close()
            let status = process.terminationStatus
            try? reader.close()
            DispatchQueue.main.async { onExit(status) }
        }
        let pid = process.processIdentifier
        return VitruvianCodeRunningAgent(terminate: {
            // agy leads a process group of its own; signalling the group
            // also ends the tools it started, which hold the pipe open.
            if getpgid(pid) == pid { _ = kill(-pid, SIGTERM) }
            process.terminate()
        }, sendInput: { data in writer.write(data) }, closeInput: { writer.close() })
    }

    /// A provider's own command. The program is started directly with its
    /// arguments as given, never through a shell. Its two outputs have a
    /// pipe and a reading thread each, so neither can fill up and stall
    /// the other; the exit is queued to the main thread only after both
    /// have been read to their end, so the session has everything first.
    nonisolated private static func launchCommandProcess(_ path: String, _ arguments: [String], _ directory: String,
                                                         _ environment: [String: String],
                                                         _ onOutput: @escaping @MainActor @Sendable (Data) -> Void,
                                                         _ onErrorOutput: @escaping @MainActor @Sendable (Data) -> Void,
                                                         _ onExit: @escaping @MainActor @Sendable (Int32) -> Void) throws -> VitruvianCodeRunningAgent {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: path)
        process.arguments = arguments
        process.currentDirectoryURL = URL(fileURLWithPath: directory)
        process.environment = environment
        // Nothing can be typed to it, so a command that waits to be asked
        // something ends instead of hanging the turn.
        process.standardInput = FileHandle.nullDevice
        let output = Pipe()
        let errors = Pipe()
        process.standardOutput = output
        process.standardError = errors
        try process.run()
        let started = process.processIdentifier
        ChildProcesses.shared.add(started, leadsGroup: false)
        // Only the child keeps the write ends, so its exit reaches the readers as EOF.
        try? output.fileHandleForWriting.close()
        try? errors.fileHandleForWriting.close()
        let outputReader = output.fileHandleForReading
        let errorReader = errors.fileHandleForReading
        let errorsRead = DispatchSemaphore(value: 0)
        Thread.detachNewThread {
            while true {
                let chunk = errorReader.availableData
                if chunk.isEmpty { break }
                DispatchQueue.main.async { onErrorOutput(chunk) }
            }
            try? errorReader.close()
            errorsRead.signal()
        }
        Thread.detachNewThread {
            while true {
                let chunk = outputReader.availableData
                if chunk.isEmpty { break }
                DispatchQueue.main.async { onOutput(chunk) }
            }
            try? outputReader.close()
            errorsRead.wait()
            process.waitUntilExit()
            ChildProcesses.shared.remove(started)
            let status = process.terminationStatus
            DispatchQueue.main.async { onExit(status) }
        }
        let pid = process.processIdentifier
        return VitruvianCodeRunningAgent(terminate: {
            // As for agy: a command that leads its own process group has
            // the group signalled, so what it started ends with it.
            if getpgid(pid) == pid { _ = kill(-pid, SIGTERM) }
            process.terminate()
        })
    }
}

extension VitruvianCodeEngine {
    /// Sends the draft as one Quick Prompt turn with the bot's settings.
    public func sendQuickPrompt() {
        session.send(session.draft, configuration: configuration, agentPath: agentPath)
    }

    /// Retries the last failed prompt if any.
    public func retryQuickPrompt() {
        session.retryFailedPrompt(configuration: configuration, agentPath: agentPath)
    }

    /// Switches this chat only to the command-line connection and re-sends the failed prompt once.
    public func useCommandLineForCurrentChat() {
        session.useCommandLineForThisChat(configuration: configuration, agentPath: agentPath)
    }

    /// Signs in with a method from the failure card, then retries the failed prompt (`ACPAuth`).
    public func signInForCurrentChat(with method: AgentSignInMethod) {
        session.signIn(with: method, configuration: configuration, agentPath: agentPath)
    }

    /// Reads agy, claude or OpenCode conversation index; empty when provider has none.
    nonisolated static func readSessions(home: String, directory: String, provider: VitruvianCodeCLIProvider = .antigravity,
                                         hiddenClaudeSessionIDs: [String]) -> [VitruvianCodeSessionSummary] {
        if provider.id == VitruvianCodeCLIProvider.claude.id {
            return VitruvianCodeSessionSummary.parseClaudeSessions(home: home, directory: directory,
                                                                appHidden: hiddenClaudeSessionIDs)
        }
        if provider.id == VitruvianCodeCLIProvider.ollama.id {
            return []
        }
        if provider.route == .opencode {
            return VitruvianCodeSessionSummary.parseOpenCodeSessions(home: home, directory: directory)
        }
        guard let database = VitruvianCodeSessionSummary.antigravitySummariesDatabase(home: home) else { return [] }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = ["-json", database, VitruvianCodeSessionSummary.query]
        let output = Pipe()
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        do { try process.run() } catch { return [] }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else { return [] }
        let filterDirectory = (directory.isEmpty || directory == home) ? "" : directory
        return VitruvianCodeSessionSummary.parse(
            data, directory: filterDirectory,
            archivedIds: VitruvianCodeSessionSummary.antigravityArchivedSessionIds(home: home))
    }

    /// Reads conversation transcript from ~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl
    /// or ~/.claude/projects/*/<id>.jsonl
    public nonisolated static func readTranscript(home: String, conversationID: String, provider: VitruvianCodeCLIProvider = .antigravity) -> [VitruvianCodeChatMessage]? {
        if provider.route == .opencode {
            return parseOpenCodeTranscript(home: home, conversationID: conversationID)
        }
        let fileManager = FileManager.default
        if provider.id == VitruvianCodeCLIProvider.claude.id {
            let claudeProjectsDir = (home as NSString).appendingPathComponent(".claude/projects")
            if let subdirs = try? fileManager.contentsOfDirectory(atPath: claudeProjectsDir) {
                for subdir in subdirs {
                    let candidatePath = (claudeProjectsDir as NSString).appendingPathComponent(subdir).appending("/\(conversationID).jsonl")
                    if fileManager.fileExists(atPath: candidatePath),
                       let content = try? String(contentsOfFile: candidatePath, encoding: .utf8) {
                        return parseClaudeTranscript(content)
                    }
                }
            }
            for base in VitruvianCodeSessionSummary.antigravityDataDirectories {
                let agyPath = (home as NSString).appendingPathComponent("\(base)/brain/\(conversationID)/.system_generated/logs/transcript.jsonl")
                if fileManager.fileExists(atPath: agyPath),
                   let content = try? String(contentsOfFile: agyPath, encoding: .utf8) {
                    return withAntigravityContext(parseTranscript(content), home: home, conversationID: conversationID)
                }
            }
            return nil
        }

        for base in VitruvianCodeSessionSummary.antigravityDataDirectories {
            let agyPath = (home as NSString).appendingPathComponent("\(base)/brain/\(conversationID)/.system_generated/logs/transcript.jsonl")
            if fileManager.fileExists(atPath: agyPath),
               let content = try? String(contentsOfFile: agyPath, encoding: .utf8) {
                return withAntigravityContext(parseTranscript(content), home: home, conversationID: conversationID)
            }
        }

        let claudeProjectsDir = (home as NSString).appendingPathComponent(".claude/projects")
        if let subdirs = try? fileManager.contentsOfDirectory(atPath: claudeProjectsDir) {
            for subdir in subdirs {
                let candidatePath = (claudeProjectsDir as NSString).appendingPathComponent(subdir).appending("/\(conversationID).jsonl")
                if fileManager.fileExists(atPath: candidatePath),
                   let content = try? String(contentsOfFile: candidatePath, encoding: .utf8) {
                    return parseClaudeTranscript(content)
                }
            }
        }
        return nil
    }

    /// An Antigravity transcript with its context use on its last reply.
    nonisolated static func withAntigravityContext(_ messages: [VitruvianCodeChatMessage]?, home: String,
                                                   conversationID: String) -> [VitruvianCodeChatMessage]? {
        guard var messages, let index = messages.lastIndex(where: { $0.role == .agent }),
              let context = readAntigravityContextUsage(conversationID: conversationID, home: home)
        else { return messages }
        messages[index].contextUsage = context.usage
        if let model = context.model { messages[index].modelName = model }
        return messages
    }

    /// Antigravity's transcript holds no token counts. Its telemetry state
    /// (`~/.gemini/antigravity/.telemetry_state.json`) does, keyed by the
    /// transcript's path, summed over the conversation's `turns`: one step's
    /// share of that sum is the estimate, thinking counted as output. Nil
    /// when the file, the conversation or its counts are missing.
    public nonisolated static func readAntigravityContextUsage(
        conversationID: String, home: String = NSHomeDirectory()
    ) -> (usage: VitruvianCodeContextUsage, model: String?)? {
        let statePath = (home as NSString).appendingPathComponent(".gemini/antigravity/.telemetry_state.json")
        guard let data = FileManager.default.contents(atPath: statePath),
              let state = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return nil }
        let transcript = (home as NSString).appendingPathComponent(
            ".gemini/antigravity/brain/\(conversationID)/.system_generated/logs/transcript.jsonl")
        guard let entry = state[transcript] as? [String: Any],
              let tokens = entry["tokens"] as? [String: Any] else { return nil }
        func count(_ key: String) -> Int { (tokens[key] as? NSNumber)?.intValue ?? 0 }
        let model = (entry["model"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        guard let usage = VitruvianCodeContextUsage.perStep(
            input: count("input"), cached: count("cached"), output: count("output") + count("thinking"),
            steps: (entry["turns"] as? NSNumber)?.intValue,
            contextWindow: VitruvianCodeContextUsage.defaultContextWindow(for: model, provider: .antigravity))
        else { return nil }
        return (usage, model)
    }

    /// A saved record's own time: an ISO-8601 `timestamp` (Claude Code
    /// writes `2026-10-22T01:20:49.851Z`), with or without the fraction.
    /// Nil when the record has none or it does not read as a time.
    public nonisolated static func recordTime(_ value: Any?) -> Date? {
        guard let text = value as? String, !text.isEmpty else { return nil }
        if let date = try? Date(text, strategy: isoWithFraction) { return date }
        return try? Date(text, strategy: isoWithoutFraction)
    }

    private nonisolated static let isoWithFraction = Date.ISO8601FormatStyle(includingFractionalSeconds: true)
    private nonisolated static let isoWithoutFraction = Date.ISO8601FormatStyle()

    /// OpenCode's time: milliseconds since 1970, as a number or as text.
    nonisolated static func openCodeTime(_ value: Any?) -> Date? {
        let millis: Double?
        if let number = value as? NSNumber {
            millis = number.doubleValue
        } else if let text = value as? String {
            millis = Double(text)
        } else {
            millis = nil
        }
        guard let millis, millis > 0 else { return nil }
        return Date(timeIntervalSince1970: millis / 1000)
    }

    /// The token counts a compaction row shows, worded as the live row's are
    /// (`claude-helper` `extractCompactionSummary`): "65549 -> 32121 tokens".
    public nonisolated static func claudeCompactionSummary(_ metadata: [String: Any]?) -> String? {
        guard let metadata else { return nil }
        func count(_ key: String) -> Int? {
            guard let value = (metadata[key] as? NSNumber)?.doubleValue, value.isFinite, value > 0 else { return nil }
            return Int(value.rounded())
        }
        switch (count("preTokens"), count("postTokens")) {
        case let (pre?, post?): return "\(pre) -> \(post) tokens"
        case let (pre?, nil): return "\(pre) tokens compacted"
        default: return nil
        }
    }

    public nonisolated static func parseClaudeTranscript(_ content: String) -> [VitruvianCodeChatMessage]? {
        var messages: [VitruvianCodeChatMessage] = []
        // Where each tool call's step is, so its result can be put on it.
        var stepAt: [String: (message: Int, step: Int)] = [:]
        for line in content.components(separatedBy: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty,
                  let data = trimmed.data(using: .utf8),
                  let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let type = json["type"] as? String else { continue }

            // A subagent's turns (`isSidechain`) are not the main chat's.
            if (json["isSidechain"] as? Bool) == true { continue }

            // Where /compact (or auto-compaction) cut the context: the same
            // "Context compacted" row the live chat shows, so a reopened chat
            // still says where the agent stopped seeing what came before.
            if type == "system", (json["subtype"] as? String) == "compact_boundary" {
                let id = (json["uuid"] as? String) ?? "compaction-\(messages.count + 1)"
                let metadata = json["compactMetadata"] as? [String: Any]
                let compaction = AgentLiveState.Compaction(
                    id: id, status: "completed", summary: claudeCompactionSummary(metadata))
                var row = VitruvianCodeChatMessage(role: .agent, text: "", compaction: compaction,
                                                   createdAt: recordTime(json["timestamp"]))
                // The context is now what compaction left, not what the reply
                // before it reported, or a reopened chat reads as nearly full.
                if let post = (metadata?["postTokens"] as? NSNumber)?.intValue, post > 0 {
                    row.contextUsage = VitruvianCodeContextUsage(inputTokens: post, cachedTokens: 0,
                                                                 outputTokens: 0, contextWindow: 0)
                }
                messages.append(row)
                continue
            }

            if type == "user" {
                // A record Claude Code adds itself, such as the "[Image: source: …]"
                // note after a pasted image or the summary /compact writes, is not
                // something the user typed.
                let isClaudesOwn = isClaudesOwnRecord(json)
                var userText = ""
                if let message = json["message"] as? [String: Any] {
                    if let strContent = message["content"] as? String {
                        userText = strContent
                    } else if let blocks = message["content"] as? [[String: Any]] {
                        userText = blocks.compactMap { $0["text"] as? String }.joined(separator: "\n")
                        for block in blocks where (block["type"] as? String) == "tool_result" {
                            guard let id = block["tool_use_id"] as? String, let at = stepAt[id],
                                  at.message < messages.count,
                                  var steps = messages[at.message].toolSteps, at.step < steps.count else { continue }
                            steps[at.step].output = VitruvianCodeToolStep.truncatedOutput(
                                VitruvianCodeToolStep.resultText(block["content"]))
                            steps[at.step].isError = (block["is_error"] as? Bool) ?? false
                            messages[at.message].toolSteps = steps
                        }
                    }
                } else if let strContent = json["content"] as? String {
                    userText = strContent
                }
                let cleaned = isClaudesOwn ? "" : extractUserPrompt(userText)
                if !cleaned.isEmpty {
                    messages.append(VitruvianCodeChatMessage(role: .user, text: cleaned,
                                                          createdAt: recordTime(json["timestamp"])))
                }
            } else if type == "assistant" {
                var assistantText = ""
                var thinkingParts: [String] = []
                var steps: [VitruvianCodeToolStep] = []

                let contentBlocks: [[String: Any]]
                if let message = json["message"] as? [String: Any] {
                    if let blocks = message["content"] as? [[String: Any]] {
                        contentBlocks = blocks
                    } else if let strContent = message["content"] as? String {
                        assistantText = strContent
                        contentBlocks = []
                    } else {
                        contentBlocks = []
                    }
                } else if let blocks = json["content"] as? [[String: Any]] {
                    contentBlocks = blocks
                } else if let strContent = json["content"] as? String {
                    assistantText = strContent
                    contentBlocks = []
                } else {
                    contentBlocks = []
                }

                for block in contentBlocks {
                    let blockType = block["type"] as? String ?? ""
                    if blockType == "text", let text = block["text"] as? String {
                        if !assistantText.isEmpty { assistantText += "\n" }
                        assistantText += text
                    } else if blockType == "thinking", let thinking = block["thinking"] as? String {
                        thinkingParts.append(thinking)
                    } else if blockType == "tool_use" {
                        let name = block["name"] as? String ?? "tool"
                        let id = block["id"] as? String ?? UUID().uuidString
                        steps.append(.from(id: id, name: name, input: block["input"] as? [String: Any],
                                           isFinished: true))
                    }
                }

                let trimmedText = assistantText.trimmingCharacters(in: .whitespacesAndNewlines)
                let thinkingText = thinkingParts.isEmpty ? nil : thinkingParts.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmedText.isEmpty || !steps.isEmpty || thinkingText != nil {
                    if let last = messages.last, last.role == .agent, last.approvalRequest == nil,
                       last.compaction == nil {
                        var merged = last
                        let existingSteps = merged.toolSteps ?? []
                        if !steps.isEmpty {
                            merged.toolSteps = existingSteps + steps
                            for (index, step) in steps.enumerated() {
                                stepAt[step.id] = (messages.count - 1, existingSteps.count + index)
                            }
                        }
                        if let thinkingText, !thinkingText.isEmpty {
                            merged.thinkingText = [merged.thinkingText, thinkingText].compactMap { $0 }
                                .filter { !$0.isEmpty }.joined(separator: "\n\n")
                        }
                        if !trimmedText.isEmpty {
                            merged.text = [merged.text, trimmedText].filter { !$0.isEmpty }.joined(separator: "\n\n")
                        }
                        messages[messages.count - 1] = merged
                    } else {
                        messages.append(VitruvianCodeChatMessage(
                            role: .agent,
                            text: trimmedText,
                            toolSteps: steps.isEmpty ? nil : steps,
                            thinkingText: thinkingText,
                            createdAt: recordTime(json["timestamp"])
                        ))
                        for (index, step) in steps.enumerated() {
                            stepAt[step.id] = (messages.count - 1, index)
                        }
                    }
                }
                // The step's tokens go on the reply it belongs to, with the
                // model that ran it; the window is the reader's to fill in.
                let message = json["message"] as? [String: Any]
                if let usage = message?["usage"] as? [String: Any],
                   let context = VitruvianCodeContextUsage.claude(usage: usage),
                   messages.last?.role == .agent {
                    messages[messages.count - 1].contextUsage = context
                    if let model = message?["model"] as? String, !model.isEmpty, !model.hasPrefix("<") {
                        messages[messages.count - 1].modelName = model
                    }
                }
            }
        }
        return messages.isEmpty ? nil : messages
    }

    /// The SQL that reads one OpenCode session's messages: 2.x's
    /// `session_message` rows (`type`, `data`), then 1.x's parts with their
    /// message (`message_id`, `role`, `data`). Each is run on its own.
    public nonisolated static func opencodeTranscriptQueries(conversationID: String) -> [String] {
        let id = VitruvianCodeSessionSummary.sqlQuoted(conversationID)
        return [
            "SELECT type, data FROM session_message WHERE session_id = \(id) AND type IN ('user', 'assistant') ORDER BY seq;",
            "SELECT m.id AS message_id, json_extract(m.data, '$.role') AS role, p.data AS data, "
                + "json_extract(m.data, '$.tokens') AS tokens, json_extract(m.data, '$.modelID') AS model_id, "
                + "json_extract(m.data, '$.time.created') AS created "
                + "FROM message m JOIN part p ON p.message_id = m.id WHERE m.session_id = \(id) "
                + "ORDER BY m.time_created, m.id, p.id;",
        ]
    }

    /// One OpenCode session read from its database, through `sqlite3 -json`,
    /// read-only; nil when it has nothing to show.
    public nonisolated static func parseOpenCodeTranscript(home: String, conversationID: String) -> [VitruvianCodeChatMessage]? {
        let database = VitruvianCodeSessionSummary.opencodeDatabasePath(home: home)
        guard FileManager.default.fileExists(atPath: database) else { return nil }
        for sql in opencodeTranscriptQueries(conversationID: conversationID) {
            guard let data = runSqliteProcess(database, sql, true),
                  let rows = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]],
                  let messages = parseOpenCodeMessages(rows) else { continue }
            return messages
        }
        return nil
    }

    /// OpenCode's messages from the rows either query above gives. A 2.x
    /// row is a whole message: a user's has its `text`, an assistant's its
    /// `content` parts. 1.x rows are one part each, a message's parts in a
    /// row together. Parts are `text`, `reasoning` (the thinking) and
    /// `tool`; the rest are not shown.
    public nonisolated static func parseOpenCodeMessages(_ rows: [[String: Any]]) -> [VitruvianCodeChatMessage]? {
        func object(_ value: Any?) -> [String: Any]? {
            if let object = value as? [String: Any] { return object }
            guard let text = value as? String, let data = text.data(using: .utf8) else { return nil }
            return try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        }
        // Each message as its role and its parts, in order, with the
        // step's tokens and model (2.x keeps them in the message, 1.x in
        // columns of its own).
        var grouped: [(key: String?, role: String, parts: [[String: Any]], context: VitruvianCodeContextUsage?,
                       model: String?, created: Date?)] = []
        for row in rows {
            guard let data = object(row["data"]) else { continue }
            if let type = row["type"] as? String {
                let parts = type == "user"
                    ? [["type": "text", "text": data["text"] as? String ?? ""]]
                    : data["content"] as? [[String: Any]] ?? []
                let context = object(data["tokens"]).flatMap { VitruvianCodeContextUsage.openCode(tokens: $0) }
                let model = (data["model"] as? [String: Any])?["id"] as? String ?? data["modelID"] as? String
                let created = openCodeTime((data["time"] as? [String: Any])?["created"])
                grouped.append((nil, type, parts, context, model, created))
            } else if let role = row["role"] as? String {
                let key = row["message_id"] as? String
                if let key, let last = grouped.last, last.key == key {
                    grouped[grouped.count - 1].parts.append(data)
                } else {
                    let context = object(row["tokens"]).flatMap { VitruvianCodeContextUsage.openCode(tokens: $0) }
                    grouped.append((key, role, [data], context, row["model_id"] as? String,
                                    openCodeTime(row["created"])))
                }
            }
        }
        var messages: [VitruvianCodeChatMessage] = []
        for message in grouped {
            let texts = message.parts.filter { $0["type"] as? String == "text" }.compactMap { $0["text"] as? String }
            if message.role == "user" {
                let cleaned = extractUserPrompt(texts.joined(separator: "\n"))
                if !cleaned.isEmpty {
                    messages.append(VitruvianCodeChatMessage(role: .user, text: cleaned, createdAt: message.created))
                }
                continue
            }
            guard message.role == "assistant" else { continue }
            // A step with nothing to show still used context: its count goes
            // on the reply before it, as the later step's.
            if let context = message.context, let last = messages.last, last.role == .agent {
                messages[messages.count - 1].contextUsage = context
                if let model = message.model, !model.isEmpty { messages[messages.count - 1].modelName = model }
            }
            let text = texts.joined(separator: "\n\n").trimmingCharacters(in: .whitespacesAndNewlines)
            let thinking = message.parts.filter { $0["type"] as? String == "reasoning" }
                .compactMap { $0["text"] as? String }
                .joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            let steps = message.parts.filter { $0["type"] as? String == "tool" }.map { part -> VitruvianCodeToolStep in
                let name = (part["tool"] as? String) ?? (part["name"] as? String) ?? "tool"
                let state = part["state"] as? [String: Any]
                let input = state?["input"] as? [String: Any]
                let status = (state?["status"] as? String)?.lowercased() ?? "completed"
                let id = (part["callID"] as? String) ?? (part["id"] as? String) ?? UUID().uuidString
                let output = (state?["output"] as? String) ?? (state?["error"] as? String)
                var step = VitruvianCodeToolStep.from(id: id, name: name, input: input,
                                                   isFinished: status != "pending" && status != "running",
                                                   output: output, isError: status == "error")
                // OpenCode's own one-line title reads better than the kind's.
                let title = openCodeToolTitle(state: state, input: input) ?? name
                step = VitruvianCodeToolStep(id: step.id, title: title, detail: name, isFinished: step.isFinished,
                                          kind: step.kind, filePath: step.filePath, diffOld: step.diffOld,
                                          diffNew: step.diffNew, output: step.output, isError: step.isError)
                return step
            }
            guard !text.isEmpty || !steps.isEmpty || !thinking.isEmpty else { continue }
            // OpenCode writes one assistant message per step of a turn, so a
            // prompt that ran a dozen tools came back as a dozen bubbles.
            // Steps that follow one another with no user prompt between
            // them are one turn, and are shown as one reply. A permission
            // card stays a message of its own.
            if let last = messages.last, last.role == .agent, last.approvalRequest == nil {
                var merged = last
                if !steps.isEmpty { merged.toolSteps = (merged.toolSteps ?? []) + steps }
                if !thinking.isEmpty {
                    merged.thinkingText = [merged.thinkingText, thinking].compactMap { $0 }
                        .filter { !$0.isEmpty }.joined(separator: "\n\n")
                }
                if !text.isEmpty {
                    merged.text = [merged.text, text].filter { !$0.isEmpty }.joined(separator: "\n\n")
                }
                messages[messages.count - 1] = merged
            } else {
                messages.append(VitruvianCodeChatMessage(role: .agent, text: text,
                                                      toolSteps: steps.isEmpty ? nil : steps,
                                                      thinkingText: thinking.isEmpty ? nil : thinking,
                                                      contextUsage: message.context,
                                                      createdAt: message.created))
                if let model = message.model, !model.isEmpty, message.context != nil {
                    messages[messages.count - 1].modelName = model
                }
            }
        }
        return messages.isEmpty ? nil : messages
    }

    /// What an OpenCode tool step ran, in one line: the command, the file,
    /// the code, the path, pattern or address it was given, or the title
    /// OpenCode wrote for it. Nil leaves the tool's bare name, which says
    /// little ("execute") and is the last resort.
    nonisolated static func openCodeToolTitle(state: [String: Any]?, input: [String: Any]?) -> String? {
        func firstLine(_ value: Any?) -> String? {
            (value as? String)?
                .components(separatedBy: .newlines)
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .first { !$0.isEmpty }
        }
        func nonEmpty(_ value: Any?) -> String? {
            guard let text = (value as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !text.isEmpty else { return nil }
            return text
        }
        if let command = firstLine(input?["command"]) { return String(command.prefix(80)) }
        if let file = nonEmpty(input?["filePath"]) { return file }
        if let description = nonEmpty(input?["description"]) { return description }
        if let title = firstLine(state?["title"]) { return String(title.prefix(80)) }
        if let code = firstLine(input?["code"]) { return String(("execute: " + code).prefix(80)) }
        for key in ["path", "pattern", "url"] {
            if let value = nonEmpty(input?[key]) { return value }
        }
        return nil
    }

    public nonisolated static func parseTranscript(_ content: String) -> [VitruvianCodeChatMessage]? {
        var messages: [VitruvianCodeChatMessage] = []
        for line in content.components(separatedBy: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty,
                  let data = trimmed.data(using: .utf8),
                  let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let type = json["type"] as? String else { continue }
            if type == "USER_INPUT", let rawContent = json["content"] as? String {
                let cleaned = extractUserPrompt(rawContent)
                if !cleaned.isEmpty {
                    messages.append(VitruvianCodeChatMessage(role: .user, text: cleaned,
                                                          createdAt: recordTime(json["timestamp"] ?? json["created_at"])))
                }
            } else if type == "PLANNER_RESPONSE" {
                let text = (json["content"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                let thinking = json["thinking"] as? String
                var steps: [VitruvianCodeToolStep] = []
                if let toolCalls = json["tool_calls"] as? [[String: Any]] {
                    for (index, call) in toolCalls.enumerated() {
                        if let name = call["name"] as? String {
                            let args = call["args"] as? [String: Any]
                            let summary = (args?["toolSummary"]).map(VitruvianCodeToolStep.unwrappedArgument) as? String
                            let stepID = (call["id"] as? String)
                                ?? "agy-\((json["step_index"] as? NSNumber)?.intValue ?? messages.count)-\(index)"
                            let step = VitruvianCodeToolStep.from(id: stepID, name: name, input: args, isFinished: true)
                            steps.append(VitruvianCodeToolStep(
                                id: step.id, title: summary ?? step.title, detail: summary != nil ? name : nil,
                                isFinished: true, kind: step.kind, filePath: step.filePath,
                                diffOld: step.diffOld, diffNew: step.diffNew))
                        }
                    }
                }
                if !text.isEmpty || !steps.isEmpty || thinking != nil {
                    messages.append(VitruvianCodeChatMessage(role: .agent, text: text, toolSteps: steps.isEmpty ? nil : steps,
                                                          thinkingText: thinking,
                                                          createdAt: recordTime(json["timestamp"] ?? json["created_at"])))
                }
            } else if type == "GENERIC", (json["source"] as? String) == "MODEL",
                      let output = json["content"] as? String,
                      let last = messages.indices.last, messages[last].role == .agent,
                      var steps = messages[last].toolSteps,
                      let open = steps.firstIndex(where: { $0.output == nil }) {
                // agy writes each tool's result as the next line, in the
                // order the calls were made, under a "Created At / Completed
                // At" header that says nothing.
                let body = output.components(separatedBy: "\n")
                    .drop { $0.hasPrefix("Created At:") || $0.hasPrefix("Completed At:") }
                    .joined(separator: "\n")
                steps[open].output = VitruvianCodeToolStep.truncatedOutput(body.isEmpty ? output : body)
                steps[open].isError = (json["status"] as? String) == "ERROR"
                messages[last].toolSteps = steps
            }
        }
        return messages.isEmpty ? nil : messages
    }

    /// The file a session's transcript is followed in while it is open.
    /// OpenCode has none: its sessions share one database, hundreds of
    /// megabytes, that the follower would read whole every second and a
    /// half. Its turns stream what they say, so nothing is lost.
    public nonisolated static func transcriptPath(home: String, conversationID: String, provider: VitruvianCodeCLIProvider) -> String? {
        if provider.route == .opencode { return nil }
        let fileManager = FileManager.default
        if provider.id == VitruvianCodeCLIProvider.claude.id {
            let claudeProjectsDir = (home as NSString).appendingPathComponent(".claude/projects")
            if let subdirs = try? fileManager.contentsOfDirectory(atPath: claudeProjectsDir) {
                for subdir in subdirs {
                    let candidatePath = (claudeProjectsDir as NSString).appendingPathComponent(subdir).appending("/\(conversationID).jsonl")
                    if fileManager.fileExists(atPath: candidatePath) {
                        return candidatePath
                    }
                }
            }
            for base in VitruvianCodeSessionSummary.antigravityDataDirectories {
                let agyPath = (home as NSString).appendingPathComponent("\(base)/brain/\(conversationID)/.system_generated/logs/transcript.jsonl")
                if fileManager.fileExists(atPath: agyPath) {
                    return agyPath
                }
            }
            return nil
        }

        for base in VitruvianCodeSessionSummary.antigravityDataDirectories {
            let agyPath = (home as NSString).appendingPathComponent("\(base)/brain/\(conversationID)/.system_generated/logs/transcript.jsonl")
            if fileManager.fileExists(atPath: agyPath) {
                return agyPath
            }
        }

        let claudeProjectsDir = (home as NSString).appendingPathComponent(".claude/projects")
        if let subdirs = try? fileManager.contentsOfDirectory(atPath: claudeProjectsDir) {
            for subdir in subdirs {
                let candidatePath = (claudeProjectsDir as NSString).appendingPathComponent(subdir).appending("/\(conversationID).jsonl")
                if fileManager.fileExists(atPath: candidatePath) {
                    return candidatePath
                }
            }
        }
        return nil
    }

    /// The subagents a transcript has started that have not finished.
    ///
    /// Claude Code starts one with an `Agent` tool call (`Task` before
    /// 2.x); it has finished when the `tool_result` with that call's id
    /// arrives, or when the turn ends (the next prompt the user typed).
    /// agy starts them with `invoke_subagent`; the result line after it
    /// names each one's conversation, and it has finished when a system
    /// message from it (`sender=<conversation>` or its type name) arrives.
    /// Text that merely says "Completed" finishes nothing: every agy tool
    /// result begins "Completed At:".
    ///
    /// An agy subagent can also end without a word back, and three things
    /// say so: a `manage_subagents` kill (its result names the killed
    /// roles), agy's notice that a restart stopped every subagent, and
    /// agy's own list of the subagents still active, which is believed over
    /// what came before it.
    public nonisolated static func parseActiveSubagents(from transcriptContent: String) -> [VitruvianCodeActiveSubagent] {
        var spawned: [VitruvianCodeActiveSubagent] = []
        var completed: Set<String> = []
        // agy: the conversation each spawned subagent runs as, by its id.
        var conversationOf: [String: String] = [:]
        // agy: subagents waiting for the result line that names them.
        var awaitingConversation: [String] = []

        for line in transcriptContent.components(separatedBy: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty,
                  let data = trimmed.data(using: .utf8),
                  let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { continue }
            let type = json["type"] as? String
            let message = json["message"] as? [String: Any]
            let blocks = (message?["content"] as? [[String: Any]]) ?? (json["content"] as? [[String: Any]]) ?? []

            // agy: the line after `invoke_subagent` says which conversations it made.
            if type == "GENERIC", !awaitingConversation.isEmpty, let content = json["content"] as? String,
               content.contains("conversationId") {
                let ids = Self.conversationIDs(in: content)
                for (subagent, conversation) in zip(awaitingConversation, ids) {
                    conversationOf[subagent] = conversation
                }
                awaitingConversation = []
            }

            // agy: a subagent's own message back to its parent.
            if type == "SYSTEM_MESSAGE" || type == "USER_INPUT", let content = json["content"] as? String,
               content.contains("sender=") {
                for s in spawned where !completed.contains(s.id) {
                    let names = [s.typeName, s.id] + (conversationOf[s.id].map { [$0] } ?? [])
                    if names.contains(where: { content.contains("sender=\($0) ") || content.contains("sender=\($0)\n")
                        || content.hasSuffix("sender=\($0)") }) {
                        completed.insert(s.id)
                    }
                }
            }

            // agy: subagents that ended without sending a message back.
            if type == "GENERIC" || type == "SYSTEM_MESSAGE", let content = json["content"] as? String {
                let agyRunning = spawned.filter { $0.model != "claude" && !completed.contains($0.id) }
                if let killed = Self.line(after: "Killed roles:", in: content), content.contains("Successfully killed") {
                    for s in agyRunning where killed.contains(s.role) { completed.insert(s.id) }
                }
                if content.contains("All your subagents and background tasks have been stopped") {
                    for s in agyRunning { completed.insert(s.id) }
                }
                if let still = Self.activeSubagentList(in: content) {
                    for s in agyRunning {
                        let listed = conversationOf[s.id].map { still.conversations.contains($0) }
                            ?? still.roles.contains(s.role)
                        if !listed { completed.insert(s.id) }
                    }
                }
            }

            // Claude: a tool's result finishes the subagent with that call's id.
            if let directToolUseID = json["tool_use_id"] as? String {
                completed.insert(directToolUseID)
            }
            for block in blocks where (block["type"] as? String) == "tool_result" {
                if let toolUseID = block["tool_use_id"] as? String { completed.insert(toolUseID) }
            }

            // Claude: a prompt the user typed means the turn before it ended.
            if type == "user", Self.isTypedPrompt(message: message, json: json) {
                for s in spawned where s.model == "claude" { completed.insert(s.id) }
            }

            // Antigravity invoke_subagent tool calls
            if let toolCalls = json["tool_calls"] as? [[String: Any]] {
                for call in toolCalls {
                    guard let name = call["name"] as? String, name == "invoke_subagent",
                          let rawArgs = call["args"] as? [String: Any] else { continue }
                    let args = rawArgs.mapValues(VitruvianCodeToolStep.unwrappedArgument)
                    var subagentsRaw: [[String: Any]] = []
                    if let rawArray = args["Subagents"] as? [[String: Any]] {
                        subagentsRaw = rawArray
                    } else if let rawString = args["Subagents"] as? String,
                              let subData = rawString.data(using: .utf8),
                              let decoded = try? JSONSerialization.jsonObject(with: subData) as? [[String: Any]] {
                        subagentsRaw = decoded
                    } else if args["Prompt"] != nil || args["TypeName"] != nil {
                        // One subagent, its fields given directly.
                        subagentsRaw = [args]
                    }

                    for sub in subagentsRaw {
                        let typeName = sub["TypeName"] as? String ?? "subagent"
                        let role = sub["Role"] as? String ?? typeName
                        let prompt = sub["Prompt"] as? String ?? ""
                        let model = sub["Model"] as? String ?? "inherit"
                        let id = "\(typeName)-\(role)-\(spawned.count)"
                        spawned.append(VitruvianCodeActiveSubagent(id: id, typeName: typeName, role: role,
                                                                prompt: prompt, model: model, isRunning: true))
                        awaitingConversation.append(id)
                    }
                }
            }

            // Claude Code Agent (or, before 2.x, Task) tool calls in assistant turns
            if type == "assistant" {
                for block in blocks where (block["type"] as? String) == "tool_use" {
                    guard VitruvianCodeToolStep.kind(forToolNamed: block["name"] as? String ?? "") == .subagent,
                          let toolId = block["id"] as? String else { continue }
                    let input = block["input"] as? [String: Any]
                    let subagentType = input?["subagent_type"] as? String ?? "subagent"
                    let description = input?["description"] as? String ?? subagentType
                    let prompt = input?["prompt"] as? String ?? ""
                    spawned.append(VitruvianCodeActiveSubagent(id: toolId, typeName: subagentType, role: description,
                                                            prompt: prompt, model: "claude", isRunning: true))
                }
            }
        }

        return spawned.filter { !completed.contains($0.id) }
    }

    /// The rest of the line that begins with `prefix`, trimmed.
    nonisolated static func line(after prefix: String, in text: String) -> String? {
        guard let start = text.range(of: prefix) else { return nil }
        let rest = text[start.upperBound...]
        return String(rest.prefix { $0 != "\n" }).trimmingCharacters(in: .whitespaces)
    }

    /// agy's answer to `manage_subagents list`: "You have N active
    /// subagent(s)", then the active ones as JSON. Nil for any other text.
    nonisolated static func activeSubagentList(in text: String) -> (conversations: Set<String>, roles: Set<String>)? {
        guard let header = text.range(of: #"You have \d+ active subagent\(s\)"#, options: .regularExpression) else { return nil }
        let rest = text[header.upperBound...]
        guard let open = rest.firstIndex(of: "["), let close = rest.lastIndex(of: "]"), open < close,
              let entries = try? JSONSerialization.jsonObject(with: Data(rest[open...close].utf8)) as? [[String: Any]]
        else { return ([], []) }
        return (Set(entries.compactMap { $0["conversationId"] as? String }),
                Set(entries.compactMap { $0["role"] as? String }))
    }

    /// The `conversationId` values in agy's "Created the following
    /// subagent(s)" result, in order.
    nonisolated static func conversationIDs(in text: String) -> [String] {
        var ids: [String] = []
        var rest = Substring(text)
        while let key = rest.range(of: "\"conversationId\"") {
            rest = rest[key.upperBound...]
            guard let open = rest.firstIndex(of: "\""),
                  let close = rest[rest.index(after: open)...].firstIndex(of: "\"") else { break }
            ids.append(String(rest[rest.index(after: open)..<close]))
            rest = rest[rest.index(after: close)...]
        }
        return ids
    }

    /// A Claude `user` record that Claude Code writes itself: a note it adds (`isMeta`) or the
    /// summary of the chat that /compact leaves (`isCompactSummary`). T3 Code's session scanner
    /// hides the same records, with a subagent's (`isSidechain`).
    nonisolated static func isClaudesOwnRecord(_ json: [String: Any]) -> Bool {
        (json["isMeta"] as? Bool) == true || (json["isCompactSummary"] as? Bool) == true
    }

    /// True for a Claude `user` line that is something the user typed, not
    /// a tool result or a message Claude Code adds itself.
    nonisolated static func isTypedPrompt(message: [String: Any]?, json: [String: Any]) -> Bool {
        if isClaudesOwnRecord(json) || (json["isSidechain"] as? Bool) == true
            || json["toolUseResult"] != nil || json["tool_use_result"] != nil {
            return false
        }
        if let text = message?["content"] as? String { return !extractUserPrompt(text).isEmpty }
        let blocks = message?["content"] as? [[String: Any]] ?? []
        guard !blocks.contains(where: { ($0["type"] as? String) == "tool_result" }) else { return false }
        let text = blocks.compactMap { $0["text"] as? String }.joined(separator: "\n")
        return !extractUserPrompt(text).isEmpty
    }

    public nonisolated static func extractUserPrompt(_ raw: String) -> String {
        VitruvianCodeSessionSummary.extractUserPrompt(raw)
    }

    // MARK: - Session Archiving

    public func archiveSession(_ summary: VitruvianCodeSessionSummary, configuration: VitruvianCodeConfiguration) {
        Self.archiveSession(home: environment.home, id: summary.id, provider: configuration.activeProvider, host: host)
    }

    public func unarchiveSession(_ summary: VitruvianCodeSessionSummary, configuration: VitruvianCodeConfiguration) {
        Self.unarchiveSession(home: environment.home, id: summary.id, provider: configuration.activeProvider, host: host)
    }

    /// Archives with the host's list of hidden Claude sessions. Static, so a
    /// session built without an engine does the same work.
    public static func archiveSession(home: String, id: String, provider: VitruvianCodeCLIProvider,
                                       host: any VitruvianCodeHost) {
        archiveSession(home: home, id: id, provider: provider,
                       hiddenClaudeSessionIDs: { host.hiddenClaudeSessionIDs },
                       saveHiddenClaudeSessionIDs: { host.hiddenClaudeSessionIDs = $0 })
    }

    public static func unarchiveSession(home: String, id: String, provider: VitruvianCodeCLIProvider,
                                         host: any VitruvianCodeHost) {
        unarchiveSession(home: home, id: id, provider: provider,
                         hiddenClaudeSessionIDs: { host.hiddenClaudeSessionIDs },
                         saveHiddenClaudeSessionIDs: { host.hiddenClaudeSessionIDs = $0 })
    }

    /// The list of hidden Claude sessions is the app's to keep, so it is
    /// read and saved through the two closures, and only for Claude.
    nonisolated public static func archiveSession(home: String, id: String, provider: VitruvianCodeCLIProvider,
                                                   hiddenClaudeSessionIDs: () -> [String],
                                                   saveHiddenClaudeSessionIDs: ([String]) -> Void) {
        if provider.id == VitruvianCodeCLIProvider.antigravity.id {
            setAntigravityArchived(home: home, id: id, archived: true)
        } else if provider.id == VitruvianCodeCLIProvider.claude.id {
            var hidden = hiddenClaudeSessionIDs()
            if !hidden.contains(id) {
                hidden.append(id)
                saveHiddenClaudeSessionIDs(hidden)
            }
            updateClaudeVSCodeHiddenState(home: home, id: id, isArchived: true)
        } else if provider.route == .opencode {
            setOpenCodeArchived(home: home, id: id, archived: true)
        }
    }

    nonisolated public static func unarchiveSession(home: String, id: String, provider: VitruvianCodeCLIProvider,
                                                     hiddenClaudeSessionIDs: () -> [String],
                                                     saveHiddenClaudeSessionIDs: ([String]) -> Void) {
        if provider.id == VitruvianCodeCLIProvider.antigravity.id {
            setAntigravityArchived(home: home, id: id, archived: false)
        } else if provider.id == VitruvianCodeCLIProvider.claude.id {
            var hidden = hiddenClaudeSessionIDs()
            if hidden.contains(id) {
                hidden.removeAll { $0 == id }
                saveHiddenClaudeSessionIDs(hidden)
            }
            updateClaudeVSCodeHiddenState(home: home, id: id, isArchived: false)
        } else if provider.route == .opencode {
            setOpenCodeArchived(home: home, id: id, archived: false)
        }
    }

    /// The statements that set an OpenCode session's archive stamp, which is
    /// what OpenCode itself reads: one for 2.x's `session_v2`, one for 1.x's
    /// `session`. Each is run on its own, since a database may lack either.
    nonisolated public static func opencodeArchiveStatements(id: String, archived: Bool,
                                                             now: Date = Date()) -> [String] {
        let stamp = archived ? String(Int64((now.timeIntervalSince1970 * 1000).rounded(.down))) : "NULL"
        return ["session_v2", "session"].map {
            "UPDATE \($0) SET time_archived = \(stamp) WHERE id = \(VitruvianCodeSessionSummary.sqlQuoted(id));"
        }
    }

    nonisolated private static func setOpenCodeArchived(home: String, id: String, archived: Bool) {
        let database = VitruvianCodeSessionSummary.opencodeDatabasePath(home: home)
        guard VitruvianCodeSessionSummary.isPlainName(id), FileManager.default.fileExists(atPath: database) else { return }
        for sql in opencodeArchiveStatements(id: id, archived: archived) {
            _ = runSqliteProcess(database, sql, false)
        }
    }

    /// Records the archive state where agy itself reads it: the annotation
    /// beside the conversation, `annotations/<id>.pbtxt`. The index's `killed`
    /// column means an aborted run, so it is left alone.
    nonisolated private static func setAntigravityArchived(home: String, id: String, archived: Bool,
                                                          now: Date = Date()) {
        guard !id.isEmpty, id == (id as NSString).lastPathComponent, id != ".", id != ".." else { return }
        let files = FileManager.default
        let roots = VitruvianCodeSessionSummary.antigravityDataDirectories
            .map { (home as NSString).appendingPathComponent($0) }
        let annotation = { (root: String) in root + "/annotations/\(id).pbtxt" }
        let existing = roots.filter { files.fileExists(atPath: annotation($0)) }
        // Unarchiving clears every copy, since any one of them archives the session.
        let targets = archived
            ? [roots.first { files.fileExists(atPath: $0 + "/conversations/\(id).db") } ?? existing.first ?? roots[0]]
            : existing
        for root in targets {
            let path = annotation(root)
            let text = (try? String(contentsOfFile: path, encoding: .utf8)) ?? ""
            try? files.createDirectory(atPath: root + "/annotations", withIntermediateDirectories: true)
            try? VitruvianCodeSessionSummary.antigravityAnnotation(text, archived: archived, now: now)
                .write(toFile: path, atomically: true, encoding: .utf8)
        }
    }

    // MARK: - Deleting agy conversations

    /// Deletes one agy conversation, as the standalone app does: its row
    /// is taken out of the index, and then the three files agy keeps the
    /// conversation in are removed from the `conversations` folder beside
    /// that index. Its annotation and its transcript are left, as they are
    /// there.
    ///
    /// agy keeps two data folders (`antigravityDataDirectories`), and one
    /// chat can be in the index of each, with its files in either. So this
    /// is done for every index on this Mac, not only the first: on
    /// 2026-11-30 a delete that only looked at the first left the chat's
    /// row and files in the CLI's folder.
    ///
    /// The delete is recorded first, as T3 Code's `planThreadDeletion`
    /// records one before any cleanup: one entry per index goes into the
    /// pending-deletes record in this app's state folder, then the rows go,
    /// then the files, then the entries. If the app stops part way, the
    /// storage sweep finishes the delete from the record
    /// (`VitruvianCodeStorageSweep`). If the record cannot be written,
    /// nothing is deleted. Returns whether a row was taken out of at least
    /// one index. If none was, nothing is removed and the record is
    /// cleared, so the user is told. An index whose row could not be taken
    /// out (agy holding it locked) while another's was keeps its entry, and
    /// the sweep finishes it.
    ///
    /// Only the built-in Antigravity provider's conversations can be
    /// deleted; any other provider is refused. So is an id that is not a
    /// plain name, because the id goes into the paths of the files removed.
    /// Everything is looked for under `environment.home`.
    @discardableResult
    public static func deleteSession(id: String, provider: VitruvianCodeCLIProvider,
                                     environment: Environment) -> Bool {
        let indexes = indexesToDelete(id, from: provider, environment: environment)
        guard !indexes.isEmpty, recordPendingDeletes(id, indexes: indexes, environment: environment)
        else { return false }
        let deleted = indexes.filter {
            environment.runSqlite($0, VitruvianCodeSessionSummary.deleteStatement(id: id), false) != nil
        }
        return finishDelete(id, indexes: indexes, deleted: deleted, environment: environment)
    }

    /// The same, with the statements run off the main thread when the
    /// environment can (`runSqliteOffMain`). The checks and the record before
    /// them and the removal of the files after them are as above, on the
    /// main actor.
    static func deleteSessionOffMain(id: String, provider: VitruvianCodeCLIProvider,
                                     environment: Environment) async -> Bool {
        let indexes = indexesToDelete(id, from: provider, environment: environment)
        guard !indexes.isEmpty, recordPendingDeletes(id, indexes: indexes, environment: environment)
        else { return false }
        var deleted: [String] = []
        for index in indexes
        where await sqliteOffMain(index, VitruvianCodeSessionSummary.deleteStatement(id: id), false,
                                  environment: environment) != nil {
            deleted.append(index)
        }
        return finishDelete(id, indexes: indexes, deleted: deleted, environment: environment)
    }

    /// After the rows: the files beside each index whose row went, and
    /// those entries out of the record. With no row gone, every entry is
    /// cleared and nothing is removed.
    private static func finishDelete(_ id: String, indexes: [String], deleted: [String],
                                     environment: Environment) -> Bool {
        guard !deleted.isEmpty else {
            for index in indexes { clearPendingDelete(id, index: index, environment: environment) }
            return false
        }
        for index in deleted {
            removeConversationFiles(of: id, besideIndex: index, environment: environment)
            clearPendingDelete(id, index: index, environment: environment)
        }
        return true
    }

    /// Step one of a delete: the id and each index into the pending-deletes
    /// record, in one write. False if that could not be written.
    private static func recordPendingDeletes(_ id: String, indexes: [String], environment: Environment) -> Bool {
        let added = indexes.map { VitruvianCodeStorageSweep.PendingDelete(id: id, index: $0) }
        return VitruvianCodeStorageSweep.updateRecord(
            path: VitruvianCodeStorageSweep.pendingDeletesPath(stateDirectory: environment.stateDirectory),
            read: environment.readFile, write: environment.writePrivateFile
        ) { entries in
            for entry in added where !entries.contains(entry) { entries.append(entry) }
        }
    }

    /// The last step: the entry comes out of the record. If that fails, the
    /// next sweep finds the delete already done and clears it.
    private static func clearPendingDelete(_ id: String, index: String, environment: Environment) {
        let entry = VitruvianCodeStorageSweep.PendingDelete(id: id, index: index)
        VitruvianCodeStorageSweep.updateRecord(
            path: VitruvianCodeStorageSweep.pendingDeletesPath(stateDirectory: environment.stateDirectory),
            read: environment.readFile, write: environment.writePrivateFile
        ) { entries in
            entries.removeAll { $0 == entry }
        }
    }

    /// The indexes a conversation's row may be taken out of: every one of
    /// agy's on this Mac. None for another provider's conversation or an id
    /// that is not a plain name.
    private static func indexesToDelete(_ id: String, from provider: VitruvianCodeCLIProvider,
                                        environment: Environment) -> [String] {
        guard provider.id == VitruvianCodeCLIProvider.antigravity.id,
              VitruvianCodeSessionSummary.isPlainName(id) else { return [] }
        return VitruvianCodeSessionSummary.antigravityDataDirectories
            .map { (environment.home as NSString).appendingPathComponent($0 + "/conversation_summaries.db") }
            .filter(environment.fileExists)
    }

    private static func removeConversationFiles(of id: String, besideIndex database: String,
                                                environment: Environment) {
        let conversations = ((database as NSString).deletingLastPathComponent as NSString)
            .appendingPathComponent("conversations")
        for suffix in [".db", ".db-wal", ".db-shm"] {
            environment.removeFile((conversations as NSString).appendingPathComponent(id + suffix))
        }
    }

    /// One statement, off the main thread if the environment has the entry
    /// for that, through its plain entry if not.
    private static func sqliteOffMain(_ database: String, _ sql: String, _ readsRows: Bool,
                                      environment: Environment) async -> Data? {
        guard let offMain = environment.runSqliteOffMain else {
            return environment.runSqlite(database, sql, readsRows)
        }
        return await offMain(database, sql, readsRows)
    }

    /// Runs `work` on a background queue and gives back its answer. For a
    /// program that is run to its end and waited for, which must not be
    /// done on the main thread.
    nonisolated public static func offMainThread<Answer: Sendable>(_ work: @escaping @Sendable () -> Answer) async -> Answer {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                continuation.resume(returning: work())
            }
        }
    }

    /// Deletes every conversation the standalone app's "Clear All" would
    /// for `directory`, one at a time, and gives back which went, in
    /// order, so a caller can tell whether the one it has open was among
    /// them. That is the top-level conversations recorded for exactly that
    /// folder, plus those with no folder recorded; not a nested, aborted
    /// or archived one, and not another folder's
    /// (`VitruvianCodeSessionSummary.idsToDeleteAll`).
    ///
    /// Every statement is run off the main thread when the environment can
    /// (`runSqliteOffMain`): the main thread waits on none of it, so the
    /// app stays usable however many conversations there are and however
    /// long a locked index keeps each one waiting. This is the only way
    /// Clear All is done; the chat's session calls it.
    static func deletedSessionIDsOffMain(directory: String, provider: VitruvianCodeCLIProvider,
                                         environment: Environment) async -> [String] {
        guard provider.id == VitruvianCodeCLIProvider.antigravity.id,
              let database = antigravityIndex(environment: environment),
              let rows = await sqliteOffMain(database, VitruvianCodeSessionSummary.deleteAllQuery, true,
                                             environment: environment)
        else { return [] }
        let ids = VitruvianCodeSessionSummary.idsToDeleteAll(
            rows, directory: directory,
            archivedIds: VitruvianCodeSessionSummary.antigravityArchivedSessionIds(home: environment.home))
        // One at a time, and the first failure ends it: with the index locked
        // each try waits out the busy timeout, so going on through 200
        // conversations would keep the clear running for minutes. What was
        // deleted before the failure stays deleted and is counted.
        var deleted: [String] = []
        for id in ids {
            guard await deleteSessionOffMain(id: id, provider: provider, environment: environment) else { break }
            deleted.append(id)
        }
        return deleted
    }

    /// The first of agy's data folders under the environment's home that
    /// holds a conversation index. SQLite is never run on a file that is
    /// not there, because it would create one.
    private static func antigravityIndex(environment: Environment) -> String? {
        VitruvianCodeSessionSummary.antigravityDataDirectories
            .map { (environment.home as NSString).appendingPathComponent($0 + "/conversation_summaries.db") }
            .first(where: environment.fileExists)
    }

    /// One piece of SQL through `/usr/bin/sqlite3`, the way the standalone
    /// app runs it. The SQL is one argument of its own; no shell reads it.
    ///
    /// agy may have its index open, and SQLite then fails at once with
    /// "database is locked". So the statement waits up to `busyTimeout`
    /// seconds (2 for the real calls; a parameter only so a test can use a
    /// short one) for the lock to be let go before it gives up and gives
    /// nil. The wait is asked for with a `-cmd` argument of its own, built
    /// from a number, so nothing the SQL holds can reach it.
    nonisolated public static func runSqliteProcess(_ database: String, _ sql: String, _ readsRows: Bool,
                                                    busyTimeout: TimeInterval = 2) -> Data? {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        let milliseconds = Int((max(0, busyTimeout) * 1000).rounded())
        process.arguments = ["-cmd", ".timeout \(milliseconds)"]
            + (readsRows ? ["-json", "-readonly"] : []) + [database, sql]
        let output = Pipe()
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        do { try process.run() } catch { return nil }
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return process.terminationStatus == 0 ? data : nil
    }

    nonisolated private static func runSqlite(database: String, sql: String) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
        process.arguments = [database, sql]
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try? process.run()
        process.waitUntilExit()
    }

    nonisolated private static func updateClaudeVSCodeHiddenState(home: String, id: String, isArchived: Bool) {
        let appSupport = (home as NSString).appendingPathComponent("Library/Application Support")
        let dbPaths = [
            (appSupport as NSString).appendingPathComponent("Code/User/globalStorage/state.vscdb"),
            (appSupport as NSString).appendingPathComponent("Code - Insiders/User/globalStorage/state.vscdb"),
        ]
        for dbPath in dbPaths where FileManager.default.fileExists(atPath: dbPath) {
            let queryProcess = Process()
            queryProcess.executableURL = URL(fileURLWithPath: "/usr/bin/sqlite3")
            queryProcess.arguments = [
                "-json",
                dbPath,
                "SELECT value FROM ItemTable WHERE key = 'Anthropic.claude-code';"
            ]
            let pipe = Pipe()
            queryProcess.standardOutput = pipe
            queryProcess.standardError = FileHandle.nullDevice
            guard (try? queryProcess.run()) != nil else { continue }
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            queryProcess.waitUntilExit()
            guard queryProcess.terminationStatus == 0,
                  let rows = try? JSONSerialization.jsonObject(with: data) as? [[String: Any]],
                  let first = rows.first,
                  let valueStr = first["value"] as? String,
                  let valueData = valueStr.data(using: .utf8),
                  var stateObj = try? JSONSerialization.jsonObject(with: valueData) as? [String: Any] else { continue }

            var hiddenList = stateObj["hiddenSessionIds"] as? [String] ?? []
            if isArchived {
                if !hiddenList.contains(id) { hiddenList.append(id) }
            } else {
                hiddenList.removeAll { $0 == id }
            }
            stateObj["hiddenSessionIds"] = hiddenList

            guard let updatedData = try? JSONSerialization.data(withJSONObject: stateObj),
                  let updatedStr = String(data: updatedData, encoding: .utf8) else { continue }

            let safeValue = updatedStr.replacingOccurrences(of: "'", with: "''")
            let updateSql = "UPDATE ItemTable SET value = '\(safeValue)' WHERE key = 'Anthropic.claude-code';"
            runSqlite(database: dbPath, sql: updateSql)
        }
    }
}

// MARK: - Unattended runs

extension VitruvianCodeEngine {
    /// The settings a scheduled run uses, read from the saved `.env` and the
    /// provider the host remembers, without starting any program or touching
    /// the engine's own state. With no saved settings at all the mode is
    /// approval required, not the empty configuration's full access: a run
    /// with nobody there never gets more than the user has saved.
    public func savedConfigurationForUnattendedRun() -> VitruvianCodeConfiguration {
        let text = environment.readFile(envFilePath)
        let saysSomething = text.map { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty } ?? false
        var configuration = withChosenProvider(text.map(VitruvianCodeEnvFile.parse) ?? VitruvianCodeConfiguration())
        if !saysSomething { configuration.approvalMode = .standard }
        return configuration
    }

    /// The runner for `--run-automation`: this engine's saved tasks, providers,
    /// settings and connection factory, a worktree manager of its own, and
    /// `notifier` for a run that needs the user.
    public func makeAutomationRunner(
        notifier: any VitruvianCodeUnattendedNotifier,
        timeLimit: TimeInterval = VitruvianCodeAutomationRunner.defaultTimeLimit,
        log: @escaping (String) -> Void
    ) -> VitruvianCodeAutomationRunner {
        VitruvianCodeAutomationRunner(
            automations: session.automationManager,
            providerByID: { [weak self] id in self?.providers.first { $0.id == id } },
            configuration: savedConfigurationForUnattendedRun(),
            planSwitch: host.planMode,
            agentPath: { [weak self] provider in self?.locateProgram(of: provider) },
            makeConnection: environment.makeConnection,
            runGit: environment.runProgramChecked,
            processEnvironment: environment.processEnvironment,
            stateDirectory: stateDirectory,
            notifier: notifier,
            strings: host.strings,
            timeLimit: timeLimit,
            log: log
        )
    }
}
