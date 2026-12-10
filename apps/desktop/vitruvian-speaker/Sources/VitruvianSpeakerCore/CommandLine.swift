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

import AppKit
import Foundation

/// Vitruvian Speaker's command line, on any engine: `--say`, the volume flags,
/// `--sign-in`, the app-identity commands, `--chat-monitor`, the Claude Code
/// Stop hook and its detached `--announce`, `--help` and `--version`.
///
/// The app's program runs it on `VitruvianSpeakerEngine.app`, so what it prints
/// and how it exits is exactly what it always was. Each flag's work is an
/// `async` function that returns a `CLIOutput`, so tests drive it with
/// stand-ins; `run` only reads the arguments, wires the engine's real parts
/// and prints.
public enum VitruvianSpeakerCommandLine {
    /// One run of the command line, parsed. Anything else is not the
    /// command line's: the app's program starts the menu bar app.
    public enum Command: Equatable, Sendable {
        /// `--announce <text> [--source <agent>] [--session <id>
        /// [--session-name <name>]]`: an end-of-turn hook's detached
        /// announcement, for the agent and session it ran for.
        case announce(String, CodingAgent, SessionOrigin? = nil)
        /// `--claude-stop-hook`, `--antigravity-hook`, `--opencode-hook` or `--codex-hook`,
        /// with the hook's JSON on standard input.
        case stopHook(CodingAgent)
        /// `--sign-out`, `--discover`, `--login-item`, `--test-media-pause`.
        case app(Result<AppCommand, UsageError>)
        /// `--chat-monitor start|stop`.
        case chatMonitor(Result<ChatMonitorAction, UsageError>)
        /// `--ai-voice-design`, `--ai-voice-clone`, `--ai-voice-list`,
        /// `--ai-voice-remove`, `--ai-voice-prepare`, and the hidden
        /// `--ai-voice-serve` (`AIVoiceCommand`).
        case aiVoice(Result<AIVoiceCommand, UsageError>)
        /// `--colab-tts start|status|stop`.
        case colabTTS(Result<ColabTTSCommand, UsageError>)
        /// `--voice-lab eval|design|clone`.
        case voiceLab(Result<VoiceLabCommand, UsageError>)
        /// `--say <text>`; with `--no-history`, `records` is false: it speaks
        /// exactly the same but is not added to the history (a replay).
        case say(String, records: Bool = true)
        /// A flag used where it does not belong (`--no-history` without
        /// `--say`): a usage error, never the menu bar app.
        case usage(UsageError)
        /// `--volume`, `--set-volume N`, `--mute`, `--unmute`.
        case volume(VolumeRequest)
        /// `--state --json`: the full settings, speakers, sign-in, chat and
        /// hook state as one JSON document (nil when valid, or the usage
        /// error when `--json` is missing or extra arguments are given).
        case state(UsageError?)
        /// `--apply --json <changes>`: applies settings changes through
        /// `SettingsActions` and prints the resulting state as JSON.
        case apply(Result<String, UsageError>)
        /// `--sign-in [--chat]`.
        case signIn(GoogleAuth.Purpose)
        /// `--help` or `-h`.
        case help
        /// `--version`.
        case version
        /// `--where`: the profile's data folder. Hidden from `--help`; the
        /// conformance test asks it which folder a program uses.
        case location
    }

    /// What a volume flag asks for.
    public enum VolumeRequest: Equatable, Sendable {
        case read
        case set(Int)
        /// `--set-volume` without a whole number from 0 to 100.
        case invalidLevel
        case mute
        case unmute
    }

    public static let whereFlag = "--where"
    /// `--say <text> --no-history`: speak without recording in the history.
    public static let noHistoryFlag = "--no-history"
    static let volumeFlags = ["--volume", "--set-volume", "--mute", "--unmute"]

    /// What follows `--announce <text>`: flag and value pairs, each at most
    /// once. Anything else, and it is not the hook's announcement.
    static func parseAnnounceOptions(_ rest: ArraySlice<String>) -> (agent: CodingAgent, session: SessionOrigin?)? {
        guard rest.count.isMultiple(of: 2) else { return nil }
        var values: [String: String] = [:]
        var i = rest.startIndex
        while i < rest.endIndex {
            let flag = rest[i], value = rest[rest.index(after: i)]
            guard [BroadcastSource.flag, SessionOrigin.idFlag, SessionOrigin.nameFlag].contains(flag),
                  values[flag] == nil else { return nil }
            values[flag] = value
            i = rest.index(i, offsetBy: 2)
        }
        var agent = CodingAgent.claudeCode
        if let name = values[BroadcastSource.flag] {
            guard let named = BroadcastSource(name: name)?.agent else { return nil }
            agent = named
        }
        guard let id = values[SessionOrigin.idFlag] else {
            return values[SessionOrigin.nameFlag] == nil ? (agent, nil) : nil
        }
        return (agent, SessionOrigin(id: id, name: values[SessionOrigin.nameFlag]))
    }

    /// The command in `arguments` (the program's, without its own path), in
    /// the order the app's program has always tried them; nil when there is
    /// none.
    public static func parse(_ arguments: [String]) -> Command? {
        // The Stop hook's detached announcement: exactly `--announce <text>`,
        // so a reply that happens to contain a flag name is never mistaken
        // for one.
        if arguments.first == ClaudeStopHook.announceArgument, arguments.count >= 2,
           let parsed = parseAnnounceOptions(arguments.dropFirst(2)) {
            return .announce(arguments[1], parsed.agent, parsed.session)
        }
        // The AI voice's flags come first on the line, so a description
        // or transcript that holds another flag's name is never read as it.
        if let parsed = AIVoiceCommand.parse(arguments) { return .aiVoice(parsed) }
        if let parsed = ColabTTSCommand.parse(arguments) { return .colabTTS(parsed) }
        if let parsed = VoiceLabCommand.parse(arguments) { return .voiceLab(parsed) }
        // `--no-history` belongs to `--say` alone; anywhere else it is a
        // usage error, not a command that falls through to the menu bar app.
        if arguments.contains(noHistoryFlag), !arguments.contains("--say") {
            return .usage(UsageError("\(noHistoryFlag) is only valid with --say"))
        }
        if let agent = CodingAgent.allCases.first(where: { arguments.contains($0.hookArgument) }) { return .stopHook(agent) }
        if let parsed = AppCommandParser.parse(arguments) { return .app(parsed) }
        if let parsed = ChatMonitorControlNotice.parse(arguments) { return .chatMonitor(parsed) }
        if let i = arguments.firstIndex(of: "--say") {
            var text = Array(arguments[arguments.index(after: i)...])
            // The flag is last (`--say <text> --no-history`) or ahead of
            // `--say`; in the middle of the text it is just text.
            let records = !(arguments[..<i].contains(noHistoryFlag) || text.last == noHistoryFlag)
            if text.last == noHistoryFlag { text.removeLast() }
            return .say(text.joined(separator: " "), records: records)
        }
        if let parsed = parseStateOrApply(arguments) { return parsed }
        if let flag = volumeFlags.first(where: { arguments.contains($0) }) {
            switch flag {
            case "--set-volume":
                guard let i = arguments.firstIndex(of: "--set-volume"), arguments.index(after: i) < arguments.endIndex,
                      let n = Int(arguments[arguments.index(after: i)]), (0...100).contains(n) else {
                    return .volume(.invalidLevel)
                }
                return .volume(.set(n))
            case "--mute": return .volume(.mute)
            case "--unmute": return .volume(.unmute)
            default: return .volume(.read)
            }
        }
        if arguments.contains("--sign-in") { return .signIn(arguments.contains("--chat") ? .chat : .home) }
        if arguments.contains("--help") || arguments.contains("-h") { return .help }
        if arguments.contains("--version") { return .version }
        if arguments.first == whereFlag { return .location }
        return nil
    }

    static func parseStateOrApply(_ arguments: [String]) -> Command? {
        if arguments.contains("--state") {
            let flags = arguments.filter { $0 != "--state" }
            guard flags.contains("--json") else {
                return .state(UsageError("--state requires --json"))
            }
            let extra = flags.filter { $0 != "--json" }
            if let unexpected = extra.first {
                return .state(UsageError("unexpected argument \"\(unexpected)\" after --state"))
            }
            return .state(nil)
        }
        if arguments.contains("--apply") {
            let remaining = arguments.filter { $0 != "--apply" }
            guard remaining.contains("--json") else {
                return .apply(.failure(UsageError("--apply requires --json <changes>")))
            }
            let payloadArgs = remaining.filter { $0 != "--json" }
            guard let changes = payloadArgs.first else {
                return .apply(.failure(UsageError("--apply requires --json <changes>")))
            }
            if payloadArgs.count > 1 {
                return .apply(.failure(UsageError("unexpected argument \"\(payloadArgs[1])\" after --apply")))
            }
            return .apply(.success(changes))
        }
        return nil
    }

    /// True when `arguments` are the command line's to run; false when the
    /// program should start its long-lived self instead.
    public static func recognizes(_ arguments: [String]) -> Bool {
        parse(arguments) != nil
    }

    // MARK: - What the real run injects

    /// The parts of a run that differ between the app and the extension.
    public struct Parts {
        /// The app's own login item, or why there is none.
        public enum LoginItem {
            case control(LoginItemControlling)
            case none(reason: String)
        }

        /// Opens the Google sign-in page.
        public var openBrowser: @Sendable (URL) -> Void
        public var loginItem: LoginItem
        /// True when the other Vitruvian Speaker is the one chosen, and installed:
        /// the Stop hook and its `--announce` then do nothing, so a stale
        /// hook entry never says a reply twice. `--say` still speaks.
        public var standsAside: @Sendable () -> Bool
        /// What `--say` notes while this side stands aside; nil for the
        /// usual "the other one is in use".
        public var asideNote: @Sendable () -> String?
        /// The other Vitruvian Speaker's sign-ins, while it is installed:
        /// `--sign-out` never revokes a login it shares
        /// (`VitruvianSpeakerEngine.signOut`). Nil when there is no other.
        public var otherSecrets: @Sendable () -> Secrets?
        /// Tells a running Vitruvian Speaker its login was removed.
        public var postSignedOut: @Sendable (_ chatOnly: Bool, Notification.Name) -> Void
        /// The settings of the Vitruvian Speaker in use when that is the other
        /// one; nil when it is this one, or they do not read. `--say` and
        /// `--announce` read their time limit, switches and outputs from
        /// these: `speaker-broadcast` always runs the app's program, while
        /// the settings the person turns are the side in use's.
        public var inUseSettings: @Sendable () -> SpeakerConfig?
        /// The engine of the Vitruvian Speaker in use when that is the other one
        /// (its `Announcer`, `SecretStore` and `BroadcastHistory`); nil when
        /// it is this one. `--say` speaks through and records into this
        /// engine so the active door's Gemini API key, Google Home login and
        /// history file are used.
        public var inUseEngine: @MainActor @Sendable () -> VitruvianSpeakerEngine?
        /// Seam for `--state --json` and `--apply --json <changes>`. When nil,
        /// `VitruvianSpeakerStateContract.Seam.live(for: engine.profile)` is used.
        public var stateSeam: (@Sendable (VitruvianSpeakerProfile) -> VitruvianSpeakerStateContract.Seam)?

        public init(
            openBrowser: @escaping @Sendable (URL) -> Void,
            loginItem: LoginItem,
            standsAside: @escaping @Sendable () -> Bool,
            asideNote: @escaping @Sendable () -> String? = { nil },
            otherSecrets: @escaping @Sendable () -> Secrets? = { nil },
            postSignedOut: @escaping @Sendable (_ chatOnly: Bool, Notification.Name) -> Void = {
                SignOutNotice.post(chatOnly: $0, name: $1)
            },
            inUseSettings: @escaping @Sendable () -> SpeakerConfig? = { nil },
            inUseEngine: @escaping @MainActor @Sendable () -> VitruvianSpeakerEngine? = { nil },
            stateSeam: (@Sendable (VitruvianSpeakerProfile) -> VitruvianSpeakerStateContract.Seam)? = nil
        ) {
            self.openBrowser = openBrowser
            self.loginItem = loginItem
            self.standsAside = standsAside
            self.asideNote = asideNote
            self.otherSecrets = otherSecrets
            self.postSignedOut = postSignedOut
            self.inUseSettings = inUseSettings
            self.inUseEngine = inUseEngine
            self.stateSeam = stateSeam
        }

        /// Why `--login-item` does nothing for the extension.
        public static let extensionHasNoLoginItem =
            "the extension runs while Vitruvian runs; it has no login item of its own"

        static let browser: @Sendable (URL) -> Void = { _ = NSWorkspace.shared.open($0) }

        /// The app's: its login item through the system. Nothing is chosen
        /// yet, so by default it never stands aside.
        public static func app(
            standsAside: @escaping @Sendable () -> Bool = { false },
            asideNote: @escaping @Sendable () -> String? = { nil },
            otherSecrets: @escaping @Sendable () -> Secrets? = { nil },
            postSignedOut: @escaping @Sendable (_ chatOnly: Bool, Notification.Name) -> Void = {
                SignOutNotice.post(chatOnly: $0, name: $1)
            },
            inUseSettings: @escaping @Sendable () -> SpeakerConfig? = { nil },
            inUseEngine: @escaping @MainActor @Sendable () -> VitruvianSpeakerEngine? = { nil },
            stateSeam: (@Sendable (VitruvianSpeakerProfile) -> VitruvianSpeakerStateContract.Seam)? = nil
        ) -> Parts {
            Parts(openBrowser: browser, loginItem: .control(SystemLoginItem()), standsAside: standsAside,
                  asideNote: asideNote, otherSecrets: otherSecrets, postSignedOut: postSignedOut,
                  inUseSettings: inUseSettings, inUseEngine: inUseEngine, stateSeam: stateSeam)
        }

        /// The extension's: no login item of its own. `otherSecrets` is the
        /// app's sign-ins while it is installed, as for the app's side.
        public static func `extension`(
            standsAside: @escaping @Sendable () -> Bool = { false },
            otherSecrets: @escaping @Sendable () -> Secrets? = { nil },
            postSignedOut: @escaping @Sendable (_ chatOnly: Bool, Notification.Name) -> Void = {
                SignOutNotice.post(chatOnly: $0, name: $1)
            },
            inUseSettings: @escaping @Sendable () -> SpeakerConfig? = { nil },
            inUseEngine: @escaping @MainActor @Sendable () -> VitruvianSpeakerEngine? = { nil },
            stateSeam: (@Sendable (VitruvianSpeakerProfile) -> VitruvianSpeakerStateContract.Seam)? = nil
        ) -> Parts {
            Parts(openBrowser: browser, loginItem: .none(reason: extensionHasNoLoginItem), standsAside: standsAside,
                  otherSecrets: otherSecrets, postSignedOut: postSignedOut, inUseSettings: inUseSettings,
                  inUseEngine: inUseEngine, stateSeam: stateSeam)
        }
    }

    // MARK: - Running it

    /// What one command does, decided but not yet done: print now, or run
    /// off the main actor with a time limit.
    public enum Action {
        /// Print this and exit with its code.
        case now(CLIOutput)
        /// Run `body`, print what it returns and exit with its code; after
        /// `timeout` seconds, print `timedOut` and exit instead.
        case headless(timeout: TimeInterval, timedOut: CLIOutput, body: @Sendable () async -> CLIOutput)
    }

    /// Runs `arguments` on `engine` and exits with the command's code. For
    /// arguments it does not recognize, prints a usage error and exits 2.
    @MainActor
    public static func run(_ arguments: [String], engine: VitruvianSpeakerEngine, parts: Parts) -> Never {
        let extendsQueue: Bool
        switch parse(arguments) {
        case .announce, .say: extendsQueue = true
        default: extendsQueue = false
        }
        perform(
            action(for: arguments, engine: engine, parts: parts, environment: ProcessInfo.processInfo.environment),
            extendsForSpeechQueue: extendsQueue)
    }

    /// What `arguments` do on `engine`, without printing or exiting: the
    /// whole of `run` but the printing, so tests drive the real wiring.
    ///
    /// The engine's settings are read only where they always were, and no
    /// sooner: `--say` and `--announce` at once (for their time limit), the
    /// Stop hook once its transcript reads, the volume flags and `--discover`
    /// inside their run, and a bad `--set-volume` never. Every other command
    /// reads no setting, so it never writes the default settings file and
    /// never prints a settings problem ahead of its own lines.
    ///
    /// `environment` is the process's, for whose shell `--say` runs in
    /// (`BroadcastSource`); a test's is empty, so it speaks as a person.
    @MainActor
    public static func action(
        for arguments: [String], engine: VitruvianSpeakerEngine, parts: Parts,
        standardInput: @escaping @Sendable () -> Data = { BoundedStandardInput.read() },
        environment: [String: String] = [:]
    ) -> Action {
        guard let command = parse(arguments) else {
            return .now(usageError(UsageError("no Vitruvian Speaker command in: \(arguments.joined(separator: " "))")))
        }
        let profile = engine.profile
        let history = engine.history
        let announcer = engine.announcer
        let home = engine.home
        let auth = engine.auth
        let standsAside = parts.standsAside
        let asideNote = parts.asideNote
        // Read at once for --say and --announce only: their limit grows
        // with this Mac's speech, using the settings of whichever
        // Vitruvian Speaker is in use.
        let limit = timeLimit(for: command, settings: { parts.inUseSettings() ?? engine.config.config },
                              aiVoices: AIVoiceStore(profile: engine.profile))
        /// Runs `body` under the command's own time limit.
        func headless(_ body: @escaping @Sendable () async -> CLIOutput) -> Action {
            guard let limit else { preconditionFailure("\(command) runs later but has no time limit") }
            return .headless(timeout: limit.seconds, timedOut: limit.timedOut, body: body)
        }

        switch command {
        case .announce(let text, let agent, let session):
            // Automated, so quiet hours hold.
            return headless {
                let settings = await MainActor.run { engine.config.config }
                return await announce(
                    text, for: agent, session: session, config: settings, announcer: announcer, history: history,
                    standsAside: standsAside())
            }
        case .stopHook(let agent):
            let log = HookDecisionLog(url: HookDecisionLog.url(beside: profile.settingsURL))
            // The input is read inside the time limit, not before it: an
            // agent that never closes the hook's input must not hold the hook
            // past the agent's own limit.
            return headless {
                let started = Date()
                guard let input = await boundedRead(standardInput, within: hookInputSeconds) else {
                    log.append(agent: agent, decision: .silent(
                        "the agent did not finish sending the hook's input in \(Int(hookInputSeconds)) s"))
                    return CLIOutput(stdout: ["{}"])
                }
                let left = max(0.5, hookWorkSeconds - Date().timeIntervalSince(started))
                return await boundedRun(within: left, late: {
                    log.append(agent: agent, decision: .silent(
                        "still running after \(Int(hookWorkSeconds)) s; the hook's 8 s limit ends it if it is not done by then"))
                }) {
                    await stopHook(
                        agent, input: input, config: { engine.config }, history: history, standsAside: standsAside(),
                        speechLockURL: profile.speechLockURL, log: log,
                        broadcaster: ClaudeStopHook.broadcaster(for: home))
                }
            }
        case .app(.failure(let usage)), .chatMonitor(.failure(let usage)):
            return .now(usageError(usage))
        case .app(.success(let command)):
            switch command {
            case .loginItem(let action):
                return .now(loginItem(action, item: parts.loginItem))
            case .signOut(let chatOnly):
                // The one sign-out rule (design 7.7): a login the other side
                // shares is removed here only, never revoked at Google.
                let otherSecrets = parts.otherSecrets
                let post = parts.postSignedOut
                let name = SignOutNotice.notificationName(for: profile)
                return headless {
                    await engine.signOut(
                        chatOnly: chatOnly, otherSecrets: otherSecrets(), notify: { post($0, name) })
                }
            case .discover(let save, let wanted):
                return headless {
                    let current = await MainActor.run { engine.config.config.structureId }
                    return await AppCommandRunner.discover(
                        save: save, home: wanted, client: home, currentStructureId: current,
                        rememberHomes: { homes in
                            if engine.config.config.rememberHomes(homes) {
                                try engine.config.trySaveConfig()
                            }
                        },
                        applyWithHomes: { home, targets, homes in
                            engine.config.config.applyDiscovery(
                                structureId: home.id, structureName: home.name, targets: targets, homes: homes)
                            try engine.config.trySaveConfig()
                        })
                }
            case .testMediaPause:
                return headless {
                    await AppCommandRunner.testMediaPause(coordinator: MediaPauseCoordinator())
                }
            }
        case .chatMonitor(.success(let action)):
            return .now(chatMonitor(action, profile: profile) { ChatMonitorControlNotice.post($0, name: $1) })
        case .aiVoice(.failure(let usage)):
            return .now(usageError(usage))
        case .aiVoice(.success(let aiCommand)):
            let runtime = AIVoiceRuntime(profile: profile)
            let store = AIVoiceStore(profile: profile)
            let progress: @Sendable (String) -> Void = { FileHandle.standardError.write(Data("\($0)\n".utf8)) }
            switch aiCommand {
            case .list:
                return .now(AIVoiceCommands.list(store: store))
            case .remove(let id):
                return .now(AIVoiceCommands.remove(id, store: store))
            case .soundedWrong:
                return .now(AIVoiceCommands.soundedWrong(clips: SpokenClipStore(profile: profile)))
            case .clone(let name, let file, let transcript):
                return headless { AIVoiceCommands.clone(name: name, file: file, transcript: transcript, store: store) }
            case .design(let name, let description):
                return headless {
                    await AIVoiceCommands.design(
                        name: name, description: description, runtime: runtime, store: store, progress: progress)
                }
            case .prepare:
                return headless {
                    let voice = await MainActor.run { engine.config.config.effectiveAIVoice }
                    return await AIVoiceCommands.prepare(voiceID: voice, runtime: runtime, store: store, progress: progress)
                }
            case .serve(let options):
                return headless {
                    CLIOutput(exitCode: await AIVoiceSupervisor(options: options).run())
                }
            }
        case .colabTTS(.failure(let usage)), .voiceLab(.failure(let usage)):
            return .now(usageError(usage))
        case .colabTTS(.success(let colabCommand)):
            let manager = ColabTTSSessionManager(profile: profile)
            return headless {
                await ColabTTSCommands.run(colabCommand, manager: manager)
            }
        case .voiceLab(.success(let labCommand)):
            return headless {
                await AIVoiceLab.run(labCommand, profile: profile)
            }
        case .usage(let usage):
            return .now(usageError(usage))
        case .say(let text, let records):
            // Deliberate, like Quick Announce: it overrides quiet hours but
            // still honours the master switch. An agent's also needs its
            // own switch on, in the settings of the Vitruvian Speaker in use.
            let source: BroadcastSource
            switch BroadcastSource.resolve(arguments: arguments, environment: environment) {
            case .success(let resolved): source = resolved
            case .failure(let usage): return .now(usageError(usage))
            }
            let inUseSettings = parts.inUseSettings
            let inUseEngine = parts.inUseEngine
            return headless {
                let (settings, activeAnnouncer, activeHistory, activeSettingsURL) = await MainActor.run {
                    let active = inUseEngine() ?? engine
                    return (engine.config.config, active.announcer, active.history, active.profile.settingsURL)
                }
                let out = await say(
                    text, config: settings, announcer: activeAnnouncer, history: activeHistory,
                    standsAside: standsAside(), door: profile.door, note: asideNote(),
                    source: source, session: SessionOrigin.fromEnvironment(environment, agent: source.agent),
                    inUse: inUseSettings(), records: records
                ) {
                    SessionBroadcastRecord(url: SessionBroadcastRecord.url(beside: activeSettingsURL)).append(environment: environment)
                }
                return out
            }
        case .volume(.invalidLevel):
            return .now(volumeFailure(badLevelReason))
        case .volume(let request):
            return headless {
                let settings = await MainActor.run { engine.config.config }
                return await volume(request, config: settings, speaker: home)
            }
        case .state(.some(let usage)), .apply(.failure(let usage)):
            return .now(usageError(usage))
        case .state(nil):
            let seam = parts.stateSeam?(profile) ?? .live(for: profile, doorSwitchSeam: { nil })
            return .now(state(seam: seam))
        case .apply(.success(let changes)):
            let seam = parts.stateSeam?(profile) ?? .live(for: profile, doorSwitchSeam: { nil })
            return headless {
                apply(changes, seam: seam)
            }
        case .signIn(let purpose):
            let openBrowser = parts.openBrowser
            return headless {
                await signIn(
                    purpose: purpose,
                    signIn: { try await auth.signIn(purpose: $0, openBrowser: $1) },
                    openBrowser: openBrowser,
                    progress: { print($0) },
                    notify: { CredentialsChangedNotice.post(name: CredentialsChangedNotice.notificationName(for: profile)) })
            }
        case .help:
            return .now(help())
        case .version:
            return .now(version())
        case .location:
            return .now(dataFolder(of: profile))
        }
    }

    // MARK: - Time limits

    /// How long a command that runs later may take, and what it prints when
    /// that runs out. The command line prints it and exits; the extension's
    /// tool, which runs the same commands in its own process, answers with
    /// the same words.
    public struct TimeLimit: Equatable, Sendable {
        public var seconds: TimeInterval
        public var timedOut: CLIOutput
        public var extendsForSpeechQueue: Bool

        public init(seconds: TimeInterval, timedOut: CLIOutput, extendsForSpeechQueue: Bool = false) {
            self.seconds = seconds
            self.timedOut = timedOut
            self.extendsForSpeechQueue = extendsForSpeechQueue
        }
    }

    /// `command`'s time limit; nil for the commands that print at once.
    /// `settings` is asked for only by `--say` and `--announce`, whose limit
    /// grows with this Mac's speech; every other command reads none.
    public static func timeLimit(for command: Command, settings: () -> SpeakerConfig,
                                 aiVoices: AIVoiceStore) -> TimeLimit? {
        let timedOut = CLIOutput.failure("timed out")
        switch command {
        case .announce(let text, _, _):
            return TimeLimit(
                seconds: announceTimeout(text, config: settings(), restyle: true, aiVoices: aiVoices),
                timedOut: timedOut, extendsForSpeechQueue: true)
        case .say(let text, _):
            return TimeLimit(
                seconds: announceTimeout(text, config: settings(), aiVoices: aiVoices),
                timedOut: timedOut, extendsForSpeechQueue: true)
        case .stopHook:
            // Each agent enforces its own hook timeout (10 s as installed);
            // this backstop means a hung network call can never wedge the
            // agent. Output is always "{}", a well-formed no-op hook result
            // for Claude Code and Antigravity alike.
            return TimeLimit(seconds: 8, timedOut: CLIOutput(stdout: ["{}"]))
        case .app(.success(.signOut)), .app(.success(.testMediaPause)):
            return TimeLimit(seconds: 30, timedOut: timedOut)
        case .app(.success(.discover)):
            return TimeLimit(seconds: 60, timedOut: timedOut)
        case .volume(.invalidLevel):
            return nil
        case .volume:
            // Two 6 s confirm windows plus retries: 40 s, not --say's 20.
            return TimeLimit(seconds: 40, timedOut: volumeFailure("timed out"))
        case .signIn:
            return TimeLimit(seconds: 300, timedOut: timedOut)
        case .apply(.success):
            return TimeLimit(seconds: 60, timedOut: VitruvianSpeakerStateContract.timedOutOutput())
        case .aiVoice(.success(let aiCommand)):
            return aiCommand.timeLimit.map { TimeLimit(seconds: $0, timedOut: timedOut) }
        case .colabTTS(.success(let colabCommand)):
            return TimeLimit(seconds: colabCommand.timeLimit, timedOut: timedOut)
        case .voiceLab(.success(let labCommand)):
            return TimeLimit(seconds: labCommand.timeLimit, timedOut: timedOut)
        case .app(.success(.loginItem)), .app(.failure), .chatMonitor, .state, .apply(.failure), .help, .version, .location, .usage,
             .aiVoice(.failure), .colabTTS(.failure), .voiceLab(.failure):
            return nil
        }
    }

    /// Does `action`: prints and exits.
    static func perform(_ action: Action, extendsForSpeechQueue: Bool = false) -> Never {
        switch action {
        case .now(let output):
            emit(output)
        case .headless(let timeout, let timedOut, let body):
            runHeadless(
                timeout: timeout,
                extendsForSpeechQueue: extendsForSpeechQueue,
                onTimeout: { emit(timedOut) }
            ) { emit(await body()) }
        }
    }

    /// What a run answers when it cannot start (no data folder, say). A hook
    /// (`--claude-stop-hook`, `--antigravity-hook`, `--opencode-hook`,
    /// `--codex-hook`) must never fail the agent that runs it, so it answers
    /// `{}` and exits 0 with the reason on stderr. Any other command is a
    /// plain error and exits 1.
    public static func setupFailure(_ reason: String, arguments: [String]) -> CLIOutput {
        if case .stopHook? = parse(arguments) {
            return CLIOutput(stdout: ["{}"], stderr: ["error: \(reason)"], exitCode: 0)
        }
        return CLIOutput(stderr: ["error: \(reason)"], exitCode: 1)
    }

    /// Prints `setupFailure` and exits with its code.
    public static func failSetup(_ reason: String, arguments: [String]) -> Never {
        emit(setupFailure(reason, arguments: arguments))
    }

    /// Prints `output` and exits with its code.
    static func emit(_ output: CLIOutput) -> Never {
        for line in output.stdout { print(line) }
        for line in output.stderr { FileHandle.standardError.write(Data("\(line)\n".utf8)) }
        exit(output.exitCode)
    }

    /// Total wall-clock allowance for a headless CLI invocation, extending by
    /// the process's speech-lock queue wait (up to `SpeechLock.maxQueueWaitSeconds`)
    /// when `extendsForSpeechQueue` is true.
    static func headlessAllowance(
        timeout: TimeInterval,
        extendsForSpeechQueue: Bool,
        now: Date = Date()
    ) -> TimeInterval {
        timeout + (extendsForSpeechQueue ? SpeechLock.queueWaitSeconds(now: now) : 0)
    }

    /// Runs `body` off the main actor while the main thread services the
    /// main queue, then exits. A program's `@main` `main()`, or its
    /// top-level code, is MainActor-isolated, so a plain `Task {}` there
    /// would inherit that and deadlock against a blocking wait; the settings
    /// are MainActor-bound too, so the main thread must keep running its
    /// run loop (`MainThreadLoop`) rather than block on a semaphore, or
    /// leave the main queue to a worker thread as `dispatchMain()` does.
    static func runHeadless(
        timeout: TimeInterval,
        extendsForSpeechQueue: Bool = false,
        onTimeout: @escaping @Sendable () -> Void,
        _ body: @escaping @Sendable () async -> Void
    ) -> Never {
        let started = Date()
        Task.detached {
            await body()
            exit(0)
        }
        @Sendable func scheduleTimeoutCheck(after delay: TimeInterval) {
            DispatchQueue.main.asyncAfter(deadline: .now() + max(0.05, delay)) {
                let elapsed = Date().timeIntervalSince(started)
                let allowed = headlessAllowance(timeout: timeout, extendsForSpeechQueue: extendsForSpeechQueue)
                if elapsed + 0.01 < allowed {
                    scheduleTimeoutCheck(after: allowed - elapsed)
                } else {
                    onTimeout()
                    exit(0)
                }
            }
        }
        scheduleTimeoutCheck(after: timeout)
        MainThreadLoop.run()
    }

    // MARK: - Each flag's outcome

    /// `--say <text>`: speaks, whichever Vitruvian Speaker is chosen, because
    /// someone asked. When the other one (`door`'s other) is in use, says
    /// so on standard error.
    ///
    /// For a coding agent's `source`, the master switch and that agent's
    /// own switch are read from `inUse` (the other Vitruvian Speaker's settings,
    /// while it is the one in use), else from `config`; either off says so
    /// and speaks nothing (`agentRefusal`). `records` false speaks without
    /// adding to the history: a replay of what is already in it. `spoke` is
    /// called only when speech started here or on the phone, or was handed
    /// to the home speakers: not on exit 0 alone, which quiet hours, snooze
    /// and the snooze queue also give.
    public static func say(
        _ text: String, config: SpeakerConfig, announcer: Announcer, history: BroadcastHistory,
        standsAside: Bool, door: VitruvianSpeakerProfile.Door, note: String? = nil,
        source: BroadcastSource = .user, session: SessionOrigin? = nil, inUse: SpeakerConfig? = nil,
        records: Bool = true, force: Bool = true, at date: Date = Date(), spoke: (@Sendable () -> Void)? = nil
    ) async -> CLIOutput {
        let active = inUse ?? config
        if let agent = source.agent, let refusal = agentRefusal(agent, config: active) {
            return refusal
        }
        // A person's own `--say` is never labelled; an agent's is, by its
        // switch, the same as its end-of-turn announcements.
        let lead = source.agent.flatMap {
            SourceLabel.lead(active.effectiveAnnounceSource, agent: $0, session: session, history: history.load(), now: date)
        }
        var out = await announcement(
            text, force: force, source: source.historyLabel, records: records, lead: lead, session: session,
            config: active, announcer: announcer, history: history, at: date, spoke: spoke)
        if standsAside {
            let other = door == .app ? "extension" : "app"
            out.stderr.insert(note ?? "note: the Vitruvian Speaker \(other) is the one in use", at: 0)
        }
        return out
    }

    /// `--announce <text>`, the Stop hook's detached announcement:
    /// automated, so quiet hours hold. Prints nothing and says nothing when
    /// this side stands aside.
    public static func announce(
        _ text: String, for agent: CodingAgent = .claudeCode, session: SessionOrigin? = nil, config: SpeakerConfig,
        announcer: Announcer, history: BroadcastHistory, standsAside: Bool, at date: Date = Date()
    ) async -> CLIOutput {
        guard !standsAside else { return CLIOutput() }
        // Switched off since the hook handed it over: nothing is said.
        if let refusal = agentRefusal(agent, config: config) { return refusal }
        let lead = SourceLabel.lead(
            config.effectiveAnnounceSource, agent: agent, session: session, history: history.load(), now: date)
        return await announcement(
            text, force: false, source: agent.displayName, restyle: true, lead: lead, session: session,
            config: config, announcer: announcer, history: history, at: date)
    }

    /// Speaks `text` on the home speakers and/or this Mac, as `config`
    /// says. Returns once this Mac has finished speaking (docs/local-speech.md
    /// rule 9). Exit 0 when anything was heard, or nothing was meant to be
    /// (quiet hours, no outputs); 1 when it failed. What was heard goes into
    /// `history` under `source`, so the menu bar's Recent Broadcasts shows it.
    static func announcement(
        _ text: String, force: Bool, source: String, records: Bool = true, restyle: Bool = false,
        lead: String? = nil, session: SessionOrigin? = nil,
        config: SpeakerConfig, announcer: Announcer, history: BroadcastHistory, at date: Date,
        spoke: (@Sendable () -> Void)? = nil
    ) async -> CLIOutput {
        guard config.enabled else { return CLIOutput(stderr: ["broadcasting is switched off"], exitCode: 1) }
        // Home only with no speaker picked: the same message as before.
        if config.effectiveSpeakHome && !config.effectiveSpeakLocal && !config.effectiveSpeakPhone && config.defaultDevice == nil {
            return CLIOutput(stderr: ["no default speaker; open Vitruvian Speaker and pick one"], exitCode: 1)
        }
        let (outcome, spoken) = await announcer.announceReporting(
            text, config: config, force: force, restyle: restyle, lead: lead,
            source: source, session: session, at: date)
        // A reworded reply is listed as it was heard; the label is not
        // listed, Recent Broadcasts names the source already.
        let reworded = restyle && AnnouncementStylist.rewrites(config)
        let heard = spoken.map { said in lead.flatMap { said.hasPrefix($0) ? String(said.dropFirst($0.count)) : nil } ?? said }
        let heardText = reworded ? (heard ?? text) : text
        // With no long-lived Vitruvian Speaker alive, this process paused the
        // media itself: stay until it is resumed, never exit holding it.
        await announcer.media.waitUntilReleased()
        var out = CLIOutput()
        switch outcome {
        case .disabled:
            return CLIOutput(stderr: ["broadcasting is switched off"], exitCode: 1)
        case .quietHours(let until):
            out.stderr.append("Quiet hours active until \(until). Nothing spoken.")
        case .snoozed(let until):
            out.stderr.append("\(SpeakerConfig.snoozedUntilLine(until)). Nothing spoken.")
        case .queued(let until):
            out.stderr.append("\(SpeakerConfig.snoozedUntilLine(until)). Queued — it will be spoken when snooze ends.")
        case .noOutputs:
            out.stdout.append(AnnounceOutcome.noOutputsMessage)
        case .nothingToSay:
            out.stderr.append("nothing to say after cleaning up the text")
        case .queueTooLong:
            out.stderr.append(AnnounceOutcome.queueTooLongMessage)
        case .announced:
            // Heard here with the home speaker failed is one line that says
            // both, so the tool, which shows this output, says it.
            out.stdout += outcome.spokenLines(homeName: config.defaultDevice?.name ?? "the home speakers")
            if outcome.anySpoke { spoke?() }
            if outcome.anySpoke, records {
                let heardOn = outcome.spokenLabel(homeName: config.defaultDevice?.name ?? "Home speakers")
                do {
                    try history.append(BroadcastLogItem(text: heardText, targetName: heardOn, source: source, session: session,
                                                         clipID: outcome.clipID))
                } catch {
                    out.stderr.append("warning: could not record the broadcast: \(error.localizedDescription)")
                }
            }
            out.stderr += outcome.failureMessages.map { "error: \($0)" }
            if !outcome.anySpoke && !outcome.anySkipped { out.exitCode = 1 }
        }
        return out
    }

    /// Why an agent's announcement `agent` sent is not spoken, by `config`; nil when
    /// it may be. Broadcasting off is the failure it always was (exit 1);
    /// the agent's own switch off is the person's choice, so it exits 0, as
    /// quiet hours do, and the agent is not told it failed.
    public static func agentRefusal(_ agent: CodingAgent, config: SpeakerConfig) -> CLIOutput? {
        guard config.enabled else { return CLIOutput(stderr: ["broadcasting is switched off"], exitCode: 1) }
        guard config.announces(agent) else {
            return CLIOutput(stderr: [agentSwitchedOff(agent)])
        }
        return nil
    }

    /// What an agent's announcement says while its switch is off.
    public static func agentSwitchedOff(_ agent: CodingAgent) -> String {
        "\(agent.displayName) announcements are switched off in Vitruvian Speaker. Nothing spoken."
    }

    /// How long `--say` or `--announce` may take: 20 s covered a home
    /// broadcast; this Mac or this phone speaking adds its own time.
    /// `restyle` is `--announce`'s rewording, which can take both models'
    /// time limits; the reworded text is never longer than the speech
    /// length allows, and a rewrite for listening is timed as half as long
    /// again as the reply (`AnnouncementStylist.spokenForTiming`).
    static func announceTimeout(_ text: String, config: SpeakerConfig, restyle: Bool = false,
                                aiVoices: AIVoiceStore) -> TimeInterval {
        var timeout: TimeInterval = 20
        var spoken = GoogleHomeClient.cleanForSpeech(text, length: config.effectiveSpeechLength)
        if restyle && AnnouncementStylist.rewrites(config) {
            timeout += AnnouncementStylist.worstCaseSeconds(for: config)
            spoken = AnnouncementStylist.spokenForTiming(text, config: config)
        }
        if config.effectiveSpeakLocal || config.effectiveSpeakPhone {
            timeout += LocalSpeaker.timeLimit(for: spoken)
            // Gemini's answer, and its audio failing late, before the fallback
            // voice says it after all.
            if (config.effectiveSpeakLocal && config.effectiveLocalEngine == .gemini)
                || (config.effectiveSpeakPhone && config.effectivePhoneVoiceEngine == .gemini) {
                timeout += GeminiSpeaker.synthesisTimeout + LocalSpeaker.timeLimit(for: spoken)
            }
            // The AI voice: a short wait for a server starting from the disk,
            // its speech, and the Mac voice after it should it fail late.
            // The AI voice's own limit is sized from how fast that voice speaks
            // (a slow one gets longer), so this takes the larger of the two.
            if config.effectiveSpeakLocal && config.effectiveLocalEngine == .ai {
                let speed = AIVoiceSpeed.wordsPerSecond(voiceID: config.effectiveAIVoice, store: aiVoices)
                timeout += AIVoiceSpeaker.coldStartWait
                    + max(LocalSpeaker.timeLimit(for: spoken), AIVoiceSpeed.timeLimit(for: spoken, wordsPerSecond: speed))
            }
        } else if config.effectiveSpeakHome && config.effectiveHomeCastVoice && config.effectiveLocalEngine == .gemini {
            timeout += GeminiSpeaker.synthesisTimeout
        }
        // With nobody else alive to hold paused media, this process waits
        // out the hold itself (`MediaPausing.waitUntilReleased`): it must
        // never be cut off while the media is still paused.
        if config.effectivePauseMedia {
            timeout += AnnouncementTiming.seconds(for: spoken, extra: config.effectivePauseMediaExtraSeconds)
        }
        return timeout
    }

    /// `--claude-stop-hook`: speaks the turn's last reply, as
    /// `ClaudeStopHook.run` decides, and always answers `{}`. `config` is
    /// asked for only once the transcript reads. When this side stands aside
    /// it reads nothing and speaks nothing.
    public static func claudeStopHook(
        input: Data, config: @escaping @MainActor @Sendable () -> ConfigManager, history: BroadcastHistory,
        standsAside: Bool,
        lockDirectory: URL = ClaudeStopHook.lockDirectory,
        launchDetached: (@Sendable (String) -> Void)? = nil,
        clock: @escaping @Sendable () -> Date = { Date() },
        broadcaster: @escaping ClaudeStopHook.Broadcaster
    ) async -> CLIOutput {
        await stopHook(
            .claudeCode, input: input, config: config, history: history, standsAside: standsAside,
            lockDirectory: lockDirectory, launchDetached: launchDetached, broadcaster: broadcaster)
    }

    /// How long a hook waits for the agent to finish sending its input, and
    /// how long the whole run may take: under the 8 s limit every hook has
    /// (`timeLimit(for:)`), so that a run that is stuck is logged before the
    /// limit ends it.
    static let hookInputSeconds: TimeInterval = 4
    static let hookWorkSeconds: TimeInterval = 7

    /// Once-only flag for a continuation resumed from two places.
    private final class Once: @unchecked Sendable {
        private let lock = NSLock()
        private var done = false
        func first() -> Bool { lock.withLock { defer { done = true }; return !done } }
    }

    /// What `read` returns, or nil when it has not returned in `seconds`.
    /// `read` blocks, so it runs on a thread of its own, and a read that
    /// never ends is left there: the process exits soon after.
    static func boundedRead(_ read: @escaping @Sendable () -> Data, within seconds: TimeInterval) async -> Data? {
        await withCheckedContinuation { continuation in
            let once = Once()
            DispatchQueue.global().async {
                let data = read()
                if once.first() { continuation.resume(returning: data) }
            }
            DispatchQueue.global().asyncAfter(deadline: .now() + seconds) {
                if once.first() { continuation.resume(returning: nil) }
            }
        }
    }

    /// What `work` returns. When it has not finished in `seconds`, `late`
    /// runs (to log it) and the wait goes on: the work may be a broadcast
    /// still being sent, and returning would exit the process under it,
    /// losing the announcement. The command's own limit (`timeLimit(for:)`,
    /// 8 s for a hook) ends work that never finishes, as before.
    ///
    /// Nothing already playing is cut either way: Mac, phone and reworded
    /// announcements run in a detached `--announce` (its own session,
    /// `DetachedAnnouncement.spawnDetached`), and a home speaker plays a
    /// broadcast itself once Google accepted it, with the menu bar app
    /// putting the volume and media back.
    ///
    /// `schedule` starts the limit's timer: after `seconds` on a global
    /// queue, unless a test holds the timer and fires it itself.
    static func boundedRun(
        within seconds: TimeInterval, late: (@Sendable () -> Void)? = nil,
        schedule: (TimeInterval, DispatchWorkItem) -> Void = { DispatchQueue.global().asyncAfter(deadline: .now() + $0, execute: $1) },
        _ work: @escaping @Sendable () async -> CLIOutput
    ) async -> CLIOutput {
        let timer = DispatchWorkItem { late?() }
        schedule(seconds, timer)
        let output = await work()
        timer.cancel()
        return output
    }

    /// Any agent's end-of-turn hook (`--claude-stop-hook`,
    /// `--antigravity-hook`, `--opencode-hook`, `--codex-hook`): speaks the turn's last
    /// reply as that agent's reader decides, and always answers `{}`.
    /// `launchDetached` defaults to `--announce` for `agent`. When `log` is
    /// given, every run adds one line to it saying what it decided and why.
    public static func stopHook(
        _ agent: CodingAgent,
        input: Data, config: @escaping @MainActor @Sendable () -> ConfigManager, history: BroadcastHistory,
        standsAside: Bool,
        lockDirectory: URL = ClaudeStopHook.lockDirectory,
        speechLockURL: URL? = nil,
        environment: [String: String] = ProcessInfo.processInfo.environment,
        log: HookDecisionLog? = nil,
        launchDetached: (@Sendable (String) -> Void)? = nil,
        clock: @escaping @Sendable () -> Date = { Date() },
        broadcaster: @escaping ClaudeStopHook.Broadcaster
    ) async -> CLIOutput {
        let decision: HookDecision
        if standsAside {
            decision = .silent("the other Vitruvian Speaker answers hooks")
        } else if QuietSession.isQuiet(environment: environment) {
            // A session an automation started quietly reads nothing aloud. The
            // hook runs as the agent's child, so it sees the session's environment.
            decision = .silent("quiet session")
        } else {
            // Each hook starts its own `--announce`, for its agent and session.
            let detached = launchDetached
            switch agent {
            case .claudeCode:
                decision = await ClaudeStopHook.run(
                    input: input, config: config, history: history, lockDirectory: lockDirectory,
                    speechLockURL: speechLockURL, launchDetached: detached, broadcaster: broadcaster, clock: clock)
            case .antigravity:
                decision = await AntigravityHook.run(
                    input: input, config: config, history: history, lockDirectory: lockDirectory,
                    speechLockURL: speechLockURL, launchDetached: detached, broadcaster: broadcaster, clock: clock)
            case .opencode:
                decision = await OpenCodeHook.run(
                    input: input, config: config, history: history, lockDirectory: lockDirectory,
                    speechLockURL: speechLockURL, launchDetached: detached, broadcaster: broadcaster, clock: clock)
            case .codex:
                decision = await CodexHook.run(
                    input: input, config: config, history: history, lockDirectory: lockDirectory,
                    speechLockURL: speechLockURL, launchDetached: detached, broadcaster: broadcaster, clock: clock)
            }
        }
        log?.append(agent: agent, decision: decision)
        return CLIOutput(stdout: ["{}"])
    }

    /// The default speaker's volume, as JSON on stdout: the contract the
    /// Mac agent (vitruvian-remote) relies on. `--set-volume N`, `--mute` and
    /// `--unmute` change it and answer with the level read back afterwards.
    /// Failures are still JSON (available:false + reason) and exit 1.
    public static func volume(
        _ request: VolumeRequest, config: SpeakerConfig, speaker: VolumeAndMuteControlling
    ) async -> CLIOutput {
        if request == .invalidLevel { return volumeFailure(badLevelReason) }
        guard let target = config.defaultDevice else {
            return volumeFailure("no default speaker; open Vitruvian Speaker and pick one")
        }
        do {
            var confirmed: SpeakerVolume?
            switch request {
            case .set(let level):
                confirmed = try await speaker.setVolumeConfirmed(level, on: target, structureId: config.structureId)
            case .mute: try await speaker.setMuted(true, on: target, structureId: config.structureId)
            case .unmute: try await speaker.setMuted(false, on: target, structureId: config.structureId)
            case .read, .invalidLevel: break
            }
            // After a set, the level Google finally reports (it lags ~3 s);
            // otherwise --set-volume 41 answers with the old 40.
            let v: SpeakerVolume
            if let confirmed { v = confirmed } else { v = try await speaker.volume(of: target, structureId: config.structureId) }
            return CLIOutput(stdout: volumeJSON([
                "available": true, "speaker": target.name,
                "percent": v.percent, "muted": v.muted, "online": v.online,
            ]))
        } catch {
            return CLIOutput(
                stdout: volumeJSON(["available": false, "speaker": target.name, "reason": error.localizedDescription]),
                exitCode: 1)
        }
    }

    static let badLevelReason = "--set-volume needs a whole number from 0 to 100"

    static func volumeFailure(_ reason: String) -> CLIOutput {
        CLIOutput(stdout: volumeJSON(["available": false, "reason": reason]), exitCode: 1)
    }

    /// One JSON object on one line, its keys sorted, for the Mac agent to
    /// parse. No line when it does not serialize.
    static func volumeJSON(_ object: [String: Any]) -> [String] {
        guard let data = try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys]),
              let line = String(data: data, encoding: .utf8) else { return [] }
        return [line]
    }

    /// `--sign-in [--chat]`: the browser sign-in the Settings buttons run.
    /// `--chat` signs in for Google Chat instead of Home (Google refuses
    /// both scopes in one grant, so they are separate logins). `progress`
    /// prints as it goes; `notify` tells a running Vitruvian Speaker to re-read
    /// the login and start or restart the chat monitor with it.
    public static func signIn(
        purpose: GoogleAuth.Purpose,
        signIn: @Sendable (GoogleAuth.Purpose, @escaping @Sendable (URL) -> Void) async throws -> GoogleCredentials,
        openBrowser: @escaping @Sendable (URL) -> Void,
        progress: @escaping @Sendable (String) -> Void,
        notify: @Sendable () -> Void
    ) async -> CLIOutput {
        do {
            let creds = try await signIn(purpose) { url in
                progress("opening browser: \(url.host ?? "")")
                openBrowser(url)
            }
            notify()
            return CLIOutput(stdout: ["signed in as \(creds.email ?? "unknown"); scopes: \(creds.scopes.joined(separator: " "))"])
        } catch {
            return CLIOutput(stderr: ["error: \(error.localizedDescription)"], exitCode: 1)
        }
    }

    /// `--login-item`: the app's, or for the extension, why it has none.
    public static func loginItem(_ action: LoginItemAction, item: Parts.LoginItem) -> CLIOutput {
        switch item {
        case .control(let control): return AppCommandRunner.loginItem(action, control: control)
        case .none(let reason): return .failure(reason)
        }
    }

    /// `--chat-monitor start|stop`: asks the running Vitruvian Speaker, which is
    /// where the monitor lives, under `profile`'s names. Only posts.
    public static func chatMonitor(
        _ action: ChatMonitorAction, profile: VitruvianSpeakerProfile,
        post: (ChatMonitorAction, Notification.Name) -> Void
    ) -> CLIOutput {
        post(action, ChatMonitorControlNotice.notificationName(for: profile))
        return CLIOutput(stdout: [ChatMonitorControlNotice.askedLine(action)])
    }

    /// `--state --json`: prints the full state document and exits 0.
    public static func state(seam: VitruvianSpeakerStateContract.Seam) -> CLIOutput {
        VitruvianSpeakerStateContract.stateOutput(seam: seam)
    }

    /// `--apply --json <changes>`: applies settings changes through
    /// `SettingsActions` and prints the resulting state document as JSON.
    public static func apply(_ changes: String, seam: VitruvianSpeakerStateContract.Seam) -> CLIOutput {
        VitruvianSpeakerStateContract.applyOutput(changes, seam: seam)
    }

    /// A flag used wrongly: the caller's mistake, exit 2.
    public static func usageError(_ usage: UsageError) -> CLIOutput {
        CLIOutput(stderr: ["error: \(usage.message)", "run VitruvianSpeaker --help for usage"],
                  exitCode: AppCommandParser.usageExitCode)
    }

    /// `--help`. Without it, `--help` fell through to the menu bar app and
    /// hung a terminal on a second copy of it.
    public static func help() -> CLIOutput {
        CLIOutput(stdout: ["""
        Vitruvian Speaker \(VitruvianSpeakerVersion.current) — speaks your coding agent's replies on a Google speaker.

        usage: VitruvianSpeaker [flag]
          (no flag)            run the menu bar app
          --say <text>         announce text on the default speaker and/or this Mac
          --say <text> --no-history
                               the same, without adding it to the history (a replay)
          --source <name> --say <text>
                               the same, for claude-code, antigravity, opencode or codex:
                               spoken only while that agent's switch is on (default:
                               the agent whose shell runs it, else a person)
          --volume             the default speaker's volume, as JSON
          --set-volume <0-100> set it; --mute / --unmute likewise
          --state --json       the settings, speakers, sign-in, chat and hooks, as JSON
          --apply --json <changes>
                               apply settings changes and print the state, as JSON
          --sign-in [--chat]   sign in for Home (or Google Chat)
        \(AppCommandParser.usageLines)
          --chat-monitor start|stop
                               start or stop the chat monitor in the running app
        \(AIVoiceCommand.usageLines)
        \(ColabTTSCommand.usageLines)
        \(VoiceLabCommand.usageLines)
          --claude-stop-hook   Claude Code Stop hook; reads hook JSON on stdin
          --antigravity-hook   Antigravity Stop hook; reads hook JSON on stdin
          --opencode-hook      OpenCode session.idle plugin; reads messages JSON on stdin
          --codex-hook         Codex Stop hook; reads hook JSON on stdin
          --version            print the version
          --help               print this
        """])
    }

    /// `--version`.
    public static func version() -> CLIOutput {
        CLIOutput(stdout: ["Vitruvian Speaker \(VitruvianSpeakerVersion.current)"])
    }

    /// `--where`: the folder `profile` keeps its settings in. The
    /// extension's data folder; for the app, `~/.gemini`.
    public static func dataFolder(of profile: VitruvianSpeakerProfile) -> CLIOutput {
        CLIOutput(stdout: [profile.settingsURL.deletingLastPathComponent().path])
    }
}

/// What the volume flags need from a speaker: its volume, and mute.
public protocol VolumeAndMuteControlling: VolumeControlling {
    func setMuted(_ muted: Bool, on target: SpeakerDevice, structureId: String) async throws
}

extension GoogleHomeClient: VolumeAndMuteControlling {}
