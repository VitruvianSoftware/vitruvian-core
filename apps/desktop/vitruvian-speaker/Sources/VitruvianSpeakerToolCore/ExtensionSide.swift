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

import Combine
import Foundation
@preconcurrency import VitruvianSpeakerCore

// The extension's program on its own engine (plan Task 12): where its files
// are, its chat monitor in its own process, and the tool's parts, every one
// built from the extension's profile. The program (`main.swift`) puts these
// together; the tests build the same parts from a scratch folder.

// MARK: - Where the files are

/// Where the extension keeps its files, worked out when the program starts.
public struct ExtensionLocation: Equatable, Sendable {
    /// Names the data folder outright: a test's, or a build run by hand.
    public static let dataFolderVariable = "VITRUVIAN_SPEAKER_DATA_FOLDER"
    /// The message prefix a test runs under, so a real extension on this
    /// Mac never hears it.
    public static let messagePrefixVariable = "VITRUVIAN_SPEAKER_MESSAGE_PREFIX"
    /// What the command line says when it cannot tell where the files are.
    public static let noProfile = "run the installed extension, or set VITRUVIAN_SPEAKER_DATA_FOLDER"

    /// Where the data folder came from.
    public enum Source: Equatable, Sendable {
        /// `VITRUVIAN_SPEAKER_DATA_FOLDER`.
        case variable
        /// The program's own path, `…/Tools/<id>/bin/tool`.
        case programPath
        /// The folder Vitruvian started the program in, which is the data
        /// folder it gives the tool.
        case workingDirectory
    }

    public let profile: VitruvianSpeakerProfile
    public let source: Source

    /// The data folder, in this order: the variable; the program's own
    /// path; the working directory, which is the data folder Vitruvian
    /// gives the tool and starts it in (`workingDirectory` is nil for the
    /// command line, which has no Vitruvian behind it). Nil when none
    /// applies. `program` is the program's real path.
    public static func locate(environment: [String: String], program: URL, workingDirectory: URL?) -> ExtensionLocation? {
        let prefix = environment[messagePrefixVariable].flatMap { $0.isEmpty ? nil : $0 }
            ?? VitruvianSpeakerProfile.extensionMessagePrefix
        // `bin/tool`'s grandparent: the tool's own folder.
        let toolFolder = program.deletingLastPathComponent().deletingLastPathComponent()
        if let named = environment[dataFolderVariable], !named.isEmpty {
            let folders = VitruvianSpeakerProfile.extensionFolders(program: program)
            return ExtensionLocation(
                profile: .extension(dataFolder: URL(fileURLWithPath: named, isDirectory: true),
                                    toolFolder: folders?.tool ?? toolFolder, messagePrefix: prefix),
                source: .variable)
        }
        if let folders = VitruvianSpeakerProfile.extensionFolders(program: program) {
            return ExtensionLocation(
                profile: .extension(dataFolder: folders.data, toolFolder: folders.tool, messagePrefix: prefix),
                source: .programPath)
        }
        guard let workingDirectory else { return nil }
        return ExtensionLocation(
            profile: .extension(dataFolder: workingDirectory, toolFolder: toolFolder, messagePrefix: prefix),
            source: .workingDirectory)
    }

    /// The folder the files are in.
    public var dataFolder: URL { profile.settingsURL.deletingLastPathComponent() }

    /// Why the tool will not run on this folder, given the one Vitruvian's
    /// hello named; nil when they are the same, or when the variable named
    /// it on purpose. The engine was built before the hello came, from the
    /// program's path or the folder it was started in: a different hello
    /// means it guessed wrong, and its files would be in the wrong place.
    public func refusal(helloFolder: URL) -> String? {
        guard source != .variable else { return nil }
        func canonical(_ url: URL) -> String { url.standardizedFileURL.resolvingSymlinksInPath().path }
        guard canonical(helloFolder) != canonical(dataFolder) else { return nil }
        return "Vitruvian gave Vitruvian Speaker the data folder \(helloFolder.path), but it worked out \(dataFolder.path). "
            + "It will not keep its settings and sign-ins in a folder it was not given, so it stops."
    }

    /// The program's own path, links resolved.
    public static func ownProgram() -> URL {
        (Bundle.main.executableURL ?? URL(fileURLWithPath: CommandLine.arguments[0])).resolvingSymlinksInPath()
    }
}

// MARK: - The chat monitor, in this process (its gate, `GatedMonitor`, is VitruvianSpeakerCore's)

/// The last thing the engine said when it put a speaker back
/// (`VolumeRestoreCoordinator.lastReport`), kept where the kit's thread can
/// read it: the coordinator is the main actor's.
public final class RestoreReport: @unchecked Sendable {
    private let lock = NSLock()
    private var latest: String?
    private var watching: AnyCancellable?

    @MainActor
    public init(_ coordinator: VolumeRestoreCoordinator) {
        latest = coordinator.lastReport
        watching = coordinator.$lastReport.sink { [weak self] report in
            guard let self else { return }
            self.lock.withLock { self.latest = report }
        }
    }

    public var value: String? { lock.withLock { latest } }
}

/// The extension's long-lived parts, put together.
public enum ExtensionSide {
    /// #3341's chat monitor, built from the extension's engine: its
    /// settings, secrets, speakers, announcer and sign-in, and its own
    /// status file, `<data>/speaker_monitor_status.json`. Beeper is read
    /// through `beeperSession` (nil: its own short-timeout session), at
    /// `ChatAppClient.defaultBaseURL` unless `VITRUVIAN_SPEAKER_BEEPER_URL` names
    /// another address on this Mac.
    @MainActor
    public static func chatMonitor(
        engine: VitruvianSpeakerEngine, chatSession: URLSession = .shared, beeperSession: URLSession? = nil
    ) -> ChatMonitorService {
        ChatMonitorService(
            configManager: engine.config, secrets: engine.secrets, home: engine.home, announcer: engine.announcer,
            statusFile: ChatMonitorStatusFile(url: engine.profile.monitorStatusURL), auth: engine.auth,
            chatSession: chatSession, beeperSession: beeperSession)
    }

    /// Wires every way the monitor is started or stopped to `monitor`: the
    /// settings watcher, the sign-out and credentials-changed notices, and
    /// the control message, each under the profile's own names. The
    /// settings manager and the listeners hold `monitor` weakly: keep it.
    /// Keep the tokens to stop listening.
    @MainActor
    public static func watch(
        engine: VitruvianSpeakerEngine, monitor: GatedMonitor,
        onConfigChange: (@MainActor () -> Void)? = nil,
        onFolderChange: (() -> Void)? = nil
    ) -> [NSObjectProtocol] {
        engine.config.chatMonitor = monitor
        engine.config.onConfigChange = onConfigChange
        engine.config.onFolderChange = onFolderChange
        engine.config.startWatchingConfigFile()
        return engine.listenForNotices(monitor: monitor) + [
            ChatMonitorControlNotice.listen(
                name: ChatMonitorControlNotice.notificationName(for: engine.profile), monitor: monitor),
        ]
    }

    /// Writes this extension's own block into the choice file, under its
    /// lock: where its program and data folder are, its version, and the
    /// mark that says it runs without the app. Nothing else is touched:
    /// the choice is the person's, made on a page.
    public static func recordInDoor(
        _ door: DoorFile, program: URL, profile: VitruvianSpeakerProfile, version: String = ToolVersion.current
    ) throws {
        try door.update {
            $0.installedExtension = DoorRecord.ExtensionEntry(
                program: program.path, dataFolder: profile.settingsURL.deletingLastPathComponent().path,
                version: version, door: DoorRecord.ExtensionEntry.runsAlone)
        }
    }

    /// The app's sign-ins, read only and only while the app is installed:
    /// what a sign-out here checks so it never revokes a login the app
    /// shares (`VitruvianSpeakerEngine.signOut`). Nil when there is no app.
    public static func appSecrets(check: DoorCheck, appSecretsURL: URL) -> @Sendable () -> Secrets? {
        { check.appInstalled() ? SecretStore(fileURL: appSecretsURL).load() : nil }
    }

    /// The command line's parts on the extension's side: it stands aside
    /// while the app is chosen and installed, and `--sign-out` keeps any
    /// login the app shares (`appSecrets`), as the tool's pages do. While
    /// the app is the one in use, `--say` (both human and agent) follows
    /// the app's settings, secrets, announcer and history (`appSettingsURL`,
    /// `appProfile`).
    public static func commandLineParts(
        check: DoorCheck, appSecretsURL: URL, appSettingsURL: URL? = nil,
        appProfile: VitruvianSpeakerProfile? = nil,
        program: URL = ExtensionLocation.ownProgram(),
        appProgram: @escaping @Sendable () -> URL? = { nil },
        other: (any OtherAppControlling)? = nil,
        home: URL = FileManager.default.homeDirectoryForCurrentUser,
        now: @escaping @Sendable () -> Date = { Date() },
        launchctlBootout: @escaping @Sendable (String) -> Void = { _ in },
        makeInUseEngine: @escaping @MainActor @Sendable (VitruvianSpeakerProfile) -> VitruvianSpeakerEngine = {
            VitruvianSpeakerEngine(profile: $0)
        },
        postSignedOut: @escaping @Sendable (_ chatOnly: Bool, Notification.Name) -> Void = {
            SignOutNotice.post(chatOnly: $0, name: $1)
        }
    ) -> VitruvianSpeakerCommandLine.Parts {
        let settingsURL = appSettingsURL ?? appProfile?.settingsURL
        let resolvedAppProfile = appProfile ?? VitruvianSpeakerProfile(
            door: .app,
            settingsURL: settingsURL ?? VitruvianSpeakerProfile.app(home: home).settingsURL,
            historyURL: VitruvianSpeakerProfile.app(home: home).historyURL,
            secretsURL: appSecretsURL,
            messagePrefix: VitruvianSpeakerProfile.appMessagePrefix,
            liveLockURL: nil,
            toolFolder: nil
        )
        let resolvedOther: any OtherAppControlling = other ?? SystemOtherApp.onThisMac(locate: appProgram)
        return .extension(
            standsAside: { check.standsAside(me: .extension) },
            otherSecrets: appSecrets(check: check, appSecretsURL: appSecretsURL),
            postSignedOut: postSignedOut,
            inUseSettings: {
                guard let settingsURL, check.standsAside(me: .extension),
                      case .loaded(let settings) = SpeakerConfigFile(url: settingsURL).read() else { return nil }
                return settings
            },
            inUseEngine: {
                guard let appProfile, check.standsAside(me: .extension) else { return nil }
                return makeInUseEngine(appProfile)
            },
            stateSeam: { profile in
                .live(
                    for: profile,
                    doorFile: check.file,
                    otherInstalled: { _ in check.appInstalled() },
                    agentHome: home,
                    hookExecutablePath: program.path,
                    now: now,
                    launchctlBootout: launchctlBootout,
                    doorSwitchSeam: {
                        CommandLineSwitchSeam(
                            check: check,
                            extensionProfile: profile,
                            appProfile: resolvedAppProfile,
                            program: program,
                            appProgram: appProgram,
                            other: resolvedOther,
                            home: home,
                            now: now,
                            launchctlBootout: launchctlBootout
                        )
                    }
                )
            })
    }

    /// Real `DoorSwitchSeam` for `--apply` on the extension's command line,
    /// built from the same pieces as `VitruvianSpeakerTool`'s `ExtensionSwitchSeam`
    /// (`DoorCheck`, profiles, programs, `SystemOtherApp`, `DoorCopy.copy`,
    /// `CredentialsChangedNotice`, and `SettingsActions.repointStaleHooks`).
    ///
    /// A headless CLI run cannot present step-3 offers: choosing `.extension`
    /// writes the choice and re-points hooks (a running 1.19+ app goes quiet
    /// by itself when it reads the choice); choosing `.app` writes the choice,
    /// re-points hooks, and opens the app and turns its login item on when it
    /// is not running.
    public struct CommandLineSwitchSeam: SettingsActions.DoorSwitchSeam, Sendable {
        public let check: DoorCheck
        public let extensionProfile: VitruvianSpeakerProfile
        public let appProfile: VitruvianSpeakerProfile
        public let program: URL
        public let appProgram: @Sendable () -> URL?
        public let other: any OtherAppControlling
        public let home: URL
        public let nowClosure: @Sendable () -> Date
        public let launchctlBootout: @Sendable (String) -> Void
        public let copyClosure: @Sendable (VitruvianSpeakerProfile, VitruvianSpeakerProfile) throws -> CopyReport
        public let credentialsChangedIn: @Sendable (VitruvianSpeakerProfile) -> Void

        public init(
            check: DoorCheck,
            extensionProfile: VitruvianSpeakerProfile,
            appProfile: VitruvianSpeakerProfile,
            program: URL,
            appProgram: @escaping @Sendable () -> URL?,
            other: any OtherAppControlling,
            home: URL,
            now: @escaping @Sendable () -> Date = { Date() },
            launchctlBootout: @escaping @Sendable (String) -> Void = { _ in },
            copy: @escaping @Sendable (VitruvianSpeakerProfile, VitruvianSpeakerProfile) throws -> CopyReport = {
                try DoorCopy.copy(from: $0, to: $1)
            },
            credentialsChangedIn: @escaping @Sendable (VitruvianSpeakerProfile) -> Void = {
                CredentialsChangedNotice.post(name: CredentialsChangedNotice.notificationName(for: $0))
            }
        ) {
            self.check = check
            self.extensionProfile = extensionProfile
            self.appProfile = appProfile
            self.program = program
            self.appProgram = appProgram
            self.other = other
            self.home = home
            self.nowClosure = now
            self.launchctlBootout = launchctlBootout
            self.copyClosure = copy
            self.credentialsChangedIn = credentialsChangedIn
        }

        public var me: VitruvianSpeakerProfile.Door { .extension }
        public var chosenBy: String { "Vitruvian Speaker extension \(ToolVersion.current)" }

        public func now() -> Date { nowClosure() }

        public func inTrash() -> Bool {
            OtherDoorPresence.isInTrash(program.path)
        }

        public func readDoor() -> DoorRecord? {
            check.file.read()
        }

        public func otherInstalled(record: DoorRecord?) -> Bool {
            check.appInstalled()
        }

        public func profile(for side: VitruvianSpeakerProfile.Door, record: DoorRecord?) -> VitruvianSpeakerProfile? {
            side == .extension ? extensionProfile : appProfile
        }

        public func program(for side: VitruvianSpeakerProfile.Door, record: DoorRecord?) -> String? {
            switch side {
            case .extension:
                return program.path
            case .app:
                guard let found = appProgram(), !OtherDoorPresence.isInTrash(found.path) else { return nil }
                return found.path
            }
        }

        public func copy(from source: VitruvianSpeakerProfile, to destination: VitruvianSpeakerProfile) throws -> CopyReport {
            try copyClosure(source, destination)
        }

        public func credentialsChanged(in destination: VitruvianSpeakerProfile) {
            credentialsChangedIn(destination)
        }

        public func writeChoice(_ side: VitruvianSpeakerProfile.Door, at date: Date, chosenBy: String) throws {
            try check.file.update {
                $0.chosen = side
                $0.chosenAt = date
                $0.chosenBy = chosenBy
            }
        }

        public func repointHooks(to side: VitruvianSpeakerProfile.Door, program: String) -> [String] {
            SettingsActions.repointStaleHooks(home: home, to: program, bootout: launchctlBootout)
        }

        public func refreshRole() {}

        public func quitOther() -> Bool { true }

        public func isOtherRunning() -> Bool {
            other.isRunning
        }

        public func openOtherAndEnableLoginItem() -> [String] {
            final class Box: @unchecked Sendable {
                var opened = false
                var loginItem: Result<Void, OtherAppProblem> = .success(())
            }
            let box = Box()
            let other = self.other
            let sem = DispatchSemaphore(value: 0)
            Task.detached {
                box.opened = await other.open()
                box.loginItem = await other.turnOnLoginItem()
                sem.signal()
            }
            sem.wait()
            var lines: [String] = []
            if !box.opened {
                lines.append(Pages.DoorWords.couldNotOpen)
            }
            switch box.loginItem {
            case .success:
                lines.append(Pages.DoorWords.loginItemOn)
            case .failure(let problem):
                lines.append(problem.sentence)
            }
            return lines
        }

        public func turnOffLoginItem() throws {}
        public func moveToTrash() throws {}
        public func quitSelf() {}
        public func openVitruvian() -> Bool { false }
    }

    /// Runs `work` on the main actor, later: how the kit's thread reaches
    /// the monitor. `assumeIsolated` holds because the tool's main thread
    /// runs its run loop (`MainThreadLoop`), so main-queue blocks run on
    /// the main thread; under `dispatchMain()` they ran on a worker thread
    /// and this trapped (1.19.0).
    public static let onMain: @Sendable (@escaping @MainActor @Sendable () -> Void) -> Void = { work in
        DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
    }
}

// MARK: - The tool's parts

extension VitruvianSpeakerTool.Parts {
    /// The tool's parts on the extension's engine. Every file is the
    /// profile's: its settings, secrets, history and monitor status, never
    /// the app's in `~/.gemini`; every message goes under its names.
    ///
    /// - `driverParts` run the jobs in this process (`EngineDriver`).
    /// - `monitor` is this process's chat monitor: Start and Stop call it
    ///   on the main actor (`onMain`); nothing is posted to the app.
    /// - `check` says which Vitruvian Speaker runs.
    /// - `appProgram`, `runningApps`, `runProgram` and `openApp` are the app
    ///   as the extension sees it (`SystemOtherApp`): `appProgram` finds it
    ///   afresh each time it is asked; `runProgram` is the one way a program
    ///   of the app's is started, and no job uses it; `openApp` opens it
    ///   when the person picks it.
    /// - `appProfile` is the app's files, which the choice card compares
    ///   with the extension's and copies from or into.
    /// - `home` is where the coding agents keep their files.
    /// - `holdsLiveLock` is whether this process holds the extension's
    ///   `running.lock`, asked on each role tick (`Parts.holdsLiveLock`). A
    ///   second `bin/tool` that could not take it (the old one still
    ///   exiting) lets its chat monitor start only once it has taken it:
    ///   the process that holds the lock is the one that reads.
    @MainActor
    public static func `extension`(
        engine: VitruvianSpeakerEngine,
        program: URL,
        link: ToolLink,
        later: @escaping @Sendable (@escaping @Sendable () -> Void) -> Void,
        driverParts: EngineDriver.Parts,
        monitor: GatedMonitor,
        holdsLiveLock: @escaping () -> Bool,
        check: DoorCheck,
        appProgram: @escaping @Sendable () -> URL?,
        appProfile: VitruvianSpeakerProfile,
        runningApps: @escaping @Sendable () -> [any RunningAppHandle],
        runProgram: @escaping ProgramRunning,
        openApp: @escaping @Sendable (URL) async -> Bool,
        home: URL,
        onMain: @escaping @Sendable (@escaping @MainActor @Sendable () -> Void) -> Void = ExtensionSide.onMain,
        voices: @escaping () -> [LocalVoice] = { [] },
        previewVoice: @escaping @Sendable (String) async throws -> Void = { _ in },
        gwsLocation: @escaping () -> String? = { nil },
        sendStatus: @escaping (MarkChoice) -> Void = { _ in },
        snoozeCoordinator: SnoozeQueueCoordinator? = nil
    ) -> Self {
        let profile = engine.profile
        let permission = monitor.permission
        let other = SystemOtherApp(
            locate: appProgram, runningApps: runningApps, run: runProgram, fileManager: .default,
            wait: { try? await Task.sleep(for: .seconds($0)) }, openApp: openApp)
        let credentialsChanged = CredentialsChangedNotice.notificationName(for: profile)
        let restored = RestoreReport(engine.volumeRestore)
        return Self(
            link: link,
            store: FileConfigStore(url: profile.settingsURL),
            driver: EngineDriver(engine: engine, program: program, parts: driverParts),
            later: later,
            account: SecretStoreAccount(store: engine.secrets, profile: profile),
            voices: voices,
            previewVoice: previewVoice,
            chat: SecretStoreChatCredentials(store: engine.secrets),
            gwsLocation: gwsLocation,
            ownerRunning: { profile.ownerRunning() },
            credentialsChanged: { CredentialsChangedNotice.post(name: credentialsChanged) },
            home: home,
            settingsURL: profile.settingsURL,
            secretsURL: profile.secretsURL,
            vitruvianSpeakerVersion: { VitruvianSpeakerVersion.current },
            historyURL: profile.historyURL,
            snoozeQueueURL: profile.snoozeQueueURL,
            monitorStatusURL: profile.monitorStatusURL,
            phoneLinkURL: profile.phoneLinkStatusURL,
            spokenClipsURL: SpokenClipStore(profile: profile).root,
            controlChatMonitor: { action in onMain { ChatMonitorControlNotice.apply(action, monitor: monitor) } },
            role: { check.role(me: .extension) },
            other: other,
            door: check.file,
            copy: DoorCopy.copy,
            sendStatus: sendStatus,
            monitorMayRun: { active in
                // `refreshRole` asks for the live lock: true only with it.
                permission.set(active)
                if let snoozeCoordinator {
                    onMain {
                        if active {
                            snoozeCoordinator.start()
                        } else {
                            snoozeCoordinator.stop()
                        }
                    }
                }
            },
            profile: profile,
            appProfile: appProfile,
            appProgram: appProgram,
            repairsHooks: true,
            otherInstalled: { check.appInstalled() },
            // After a copy, the side that took it: the app's names when the
            // app took it, so the running app re-reads its sign-ins.
            credentialsChangedIn: { CredentialsChangedNotice.post(name: CredentialsChangedNotice.notificationName(for: $0)) },
            volumeRestoreReport: { restored.value },
            onSnoozeChanged: {
                if let snoozeCoordinator {
                    onMain { snoozeCoordinator.poke() }
                }
            },
            holdsLiveLock: holdsLiveLock,
            aiVoices: { AIVoiceStore(profile: profile).list() },
            aiVoiceStatus: { AIVoiceRuntime(profile: profile).status() },
            prepareAIVoice: { _ = try AIVoiceRuntime(profile: profile).prepareInBackground(model: $0) })
    }
}
