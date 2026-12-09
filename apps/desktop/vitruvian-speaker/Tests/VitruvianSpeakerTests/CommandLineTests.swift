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
import Testing
@testable import VitruvianSpeakerCore

// Guards for Vitruvian Speaker's command line, which now lives in Core and runs
// on any engine. What it prints and how it exits is a contract: scripts,
// the Vitruvian tool and `macagent` (which parses `--volume`'s JSON) read
// it. So each golden below is today's text, word for word.
//
// The goldens were copied from the literals in Sources/VitruvianSpeaker/Entry.swift
// at 3409c1b50, before the command line moved: the app's program cannot be
// linked by a test, so its lines are written out here, not recorded by
// running it. `--help` and `--version` were also checked against the built
// program's own output. Only the version is interpolated, so a release
// never breaks them.
//
// Nothing here reaches this Mac's Vitruvian Speaker, Google, home, speakers or
// settings: every speaker, sign-in and home is a stand-in, every file is in
// a scratch folder, and every message name is under a prefix of its own
// (`test.<uuid>.vitruvian-speaker`), recorded, never posted.

private func scratchDir() throws -> URL {
    let dir = FileManager.default.temporaryDirectory
        .appendingPathComponent("vitruvian-speaker-cli-\(UUID().uuidString)")
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

/// A message prefix no real app or extension on this Mac listens on.
private func testPrefix() -> String { "test.\(UUID().uuidString).vitruvian-speaker" }

private func scratchProfile(in root: URL) -> VitruvianSpeakerProfile {
    .extension(dataFolder: root.appendingPathComponent("data"), toolFolder: nil, messagePrefix: testPrefix())
}

// MARK: - Stand-ins

/// Everything one stand-in was asked, in order.
private final class Calls<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [T] = []
    func add(_ item: T) { lock.withLock { items.append(item) } }
    var all: [T] { lock.withLock { items } }
}

/// The home speaker: records each broadcast and answers `sent`, or throws.
private final class StandInHome: HomeBroadcasting, @unchecked Sendable {
    let calls = Calls<String>()
    var failure: Error?
    func broadcast(
        text: String, target: SpeakerDevice, structureId: String,
        config: SpeakerConfig?, force: Bool, at date: Date
    ) async throws -> Bool {
        calls.add(text)
        if let failure { throw failure }
        return true
    }
}

/// This Mac's speech, silent, recorded.
private final class StandInLocal: LocalSpeaking, @unchecked Sendable {
    let calls = Calls<String>()
    func speak(_ text: String, voiceID: String) async throws { calls.add(text) }
}

/// Media that is never paused: no message leaves the test.
private struct NoMediaPause: MediaPausing {
    func pause(seconds: Double) async {}
    func extend(seconds: Double) async {}
    func resumeNow() async {}
}

/// A speaker's volume, or a failure reading it.
private final class StandInVolume: VolumeAndMuteControlling, @unchecked Sendable {
    var reading = SpeakerVolume(percent: 40, muted: false, online: true)
    var failure: Error?
    func volume(of target: SpeakerDevice, structureId: String) async throws -> SpeakerVolume {
        if let failure { throw failure }
        return reading
    }
    func setVolume(_ percent: Int, on target: SpeakerDevice, structureId: String) async throws {
        reading.percent = percent
    }
    func setMuted(_ muted: Bool, on target: SpeakerDevice, structureId: String) async throws {
        reading.muted = muted
    }
}

/// Two homes, one speaker each.
private struct TwoHomes: HomeDiscovering {
    func listHomes() async throws -> [HomeStructure] {
        [HomeStructure(id: "h1", name: "Lake House"), HomeStructure(id: "h2", name: "City Flat")]
    }
    func discoverBroadcastTargets(structureId: String) async throws -> [String: SpeakerDevice] {
        structureId == "h1"
            ? ["kitchen": SpeakerDevice(id: "d1", type: "SPEAKER", name: "Kitchen", room: "Kitchen")]
            : ["office": SpeakerDevice(id: "d2", type: "DISPLAY", name: "Nest Hub", room: "Office")]
    }
}

/// A failure with the words given.
private struct StandInFailure: LocalizedError {
    let words: String
    init(_ words: String) { self.words = words }
    var errorDescription: String? { words }
}

/// Settings: broadcasting on, the Office speaker picked, quiet hours
/// 22:00 to 07:00 when `quiet`, and media never paused.
private func settings(
    enabled: Bool = true, home: Bool = true, local: Bool = false, speaker: Bool = true, quiet: Bool = false
) -> SpeakerConfig {
    var config = SpeakerConfig(
        enabled: enabled,
        defaultTarget: speaker ? "office" : "",
        structureId: speaker ? "s1" : "",
        targets: speaker ? ["office": SpeakerDevice(id: "d1", type: "SPEAKER", name: "Office")] : [:],
        quietHoursEnabled: quiet, quietHoursStart: "22:00", quietHoursEnd: "07:00")
    config.effectiveSpeakHome = home
    config.effectiveSpeakLocal = local
    config.pauseMedia = false
    return config
}

/// 23:30 today: inside quiet hours.
private let lateEvening: Date = {
    Calendar.current.date(bySettingHour: 23, minute: 30, second: 0, of: Date())!
}()

/// One run's stand-ins and scratch files.
private struct Rig {
    let root: URL
    let profile: VitruvianSpeakerProfile
    let home = StandInHome()
    let local = StandInLocal()
    let history: BroadcastHistory
    var announcer: Announcer { Announcer(home: home, local: local, media: NoMediaPause()) }

    init() throws {
        root = try scratchDir()
        profile = scratchProfile(in: root)
        history = BroadcastHistory(fileURL: root.appendingPathComponent("history.json"))
    }
}

/// Answers Google's revoke address with 200, so a sign-out never leaves
/// the process.
private final class RevokeStandIn: URLProtocol {
    static var session: URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [RevokeStandIn.self]
        return URLSession(configuration: configuration)
    }
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let response = HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data("{}".utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// `--sign-out` as the program runs it (`action`), on an engine over the
/// scratch profile, signed in for Home and Chat, with no other side. The
/// signed-out notice is recorded, never posted.
@MainActor
private func signOutThroughTheCommandLine(_ arguments: [String], posts: String) async throws -> CLIOutput {
    let rig = try Rig()
    let engine = VitruvianSpeakerEngine(profile: rig.profile, session: RevokeStandIn.session, local: StandInLocal())
    func login(_ refresh: String) -> GoogleCredentials {
        GoogleCredentials(clientId: "client.apps.googleusercontent.test", clientSecret: "made-up", // gitleaks:allow (made-up test token)
                          accessToken: "made-up", refreshToken: refresh) // gitleaks:allow (made-up test token)
    }
    try engine.secrets.save(Secrets(google: login("made-up-home"), googleChat: login("made-up-chat")))
    let posted = Calls<String>()
    let parts = VitruvianSpeakerCommandLine.Parts.app(postSignedOut: { chatOnly, name in
        posted.add("\(name.rawValue) chatOnly=\(chatOnly)")
    })
    guard case .headless(_, _, let body) = VitruvianSpeakerCommandLine.action(for: arguments, engine: engine, parts: parts) else {
        Issue.record("\(arguments) does not run headless")
        return CLIOutput()
    }
    let out = await body()
    #expect(posted.all == ["\(rig.profile.messagePrefix).signed-out \(posts)"])
    return out
}

// MARK: - The goldens

/// What a run printed and how it ended, as recorded from today's code.
private struct Golden {
    let name: String
    let expected: CLIOutput
    let run: @MainActor () async throws -> CLIOutput
}

private let noSpeaker = "no default speaker; open Vitruvian Speaker and pick one"
private let badLevel = #"{"available":false,"reason":"--set-volume needs a whole number from 0 to 100"}"#

/// `VitruvianSpeaker --help`, from Entry.swift's literal and `AppCommandParser.usageLines`.
private let helpText = """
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
  --sign-out [--chat]  sign out of every Google login (or only Google Chat)
  --discover [--save] [--home <id>]
                       list homes and broadcast targets; --save keeps them
                       as the speaker list (the home given, else the
                       current one, else the first)
  --login-item [status|enable|disable]
                       show or change Open at Login
  --test-media-pause   pause what this Mac plays for 3 s, then resume
  --chat-monitor start|stop
                       start or stop the chat monitor in the running app
  --ai-voice-design "<name>" "<description>"
                       make an AI voice from a written description
  --ai-voice-clone "<name>" <audio file> "<exact transcript>"
                       make an AI voice from 3-20 s of someone speaking
                       (only with their consent)
  --ai-voice-list      list the stock and saved AI voices
  --ai-voice-remove <id>
                       remove a saved AI voice
  --ai-voice-prepare   install and load the AI voice now, and wait
  --sounded-wrong      keep the last AI-voice announcement's audio and
                       details for a look (in spoken-clips/flagged)
  --colab-tts start [--gpu L4|A100|H100|T4] [--model qwen3-tts-bf16|omnivoice|f5-tts] [--idle-minutes 60]
                       start an opt-in Colab GPU TTS work session over loopback SSH
  --colab-tts status [--json]
                       check the active Colab TTS session and /health endpoint
  --colab-tts stop     stop the Colab TTS SSH tunnel and terminate the Colab VM
  --voice-lab eval [--flagged | --text "<phrase>" ...] [--models qwen3-tts-bf16,omnivoice,f5-tts] [--voice <id>] [--gpu L4] [--output <dir>]
                       evaluate candidate TTS models on Colab GPU against flagged clips or phrases
  --voice-lab design "<name>" "<description>" [--gpu L4] [--model qwen3-tts-bf16]
                       offload AI voice design to a Colab GPU and save to your voice library
  --voice-lab clone "<name>" <audio file> "<exact transcript>" [--gpu L4] [--model qwen3-tts-bf16|omnivoice]
                       validate a voice clip, run Colab GPU clone verification, and save it
  --claude-stop-hook   Claude Code Stop hook; reads hook JSON on stdin
  --antigravity-hook   Antigravity Stop hook; reads hook JSON on stdin
  --opencode-hook      OpenCode session.idle plugin; reads messages JSON on stdin
  --codex-hook         Codex Stop hook; reads hook JSON on stdin
  --version            print the version
  --help               print this
"""

/// Runs `--say` or `--announce` `arguments` through the command line's
/// parser, then the outcome for what it parsed, on `rig`'s stand-ins.
@MainActor
private func announcement(_ arguments: [String], _ config: SpeakerConfig, _ rig: Rig, at date: Date = Date()) async throws -> CLIOutput {
    let command = try #require(VitruvianSpeakerCommandLine.parse(arguments))
    switch command {
    case .say(let text, let records):
        return await VitruvianSpeakerCommandLine.say(
            text, config: config, announcer: rig.announcer, history: rig.history,
            standsAside: false, door: rig.profile.door, records: records, at: date)
    case .announce(let text, let agent, _):
        return await VitruvianSpeakerCommandLine.announce(
            text, for: agent, config: config, announcer: rig.announcer, history: rig.history, standsAside: false, at: date)
    default:
        Issue.record("\(arguments) parsed as \(command)")
        return CLIOutput()
    }
}

@MainActor
private func volume(_ arguments: [String], _ config: SpeakerConfig, _ speaker: StandInVolume) async throws -> CLIOutput {
    guard case .volume(let request) = try #require(VitruvianSpeakerCommandLine.parse(arguments)) else {
        Issue.record("\(arguments) is not a volume command")
        return CLIOutput()
    }
    return await VitruvianSpeakerCommandLine.volume(request, config: config, speaker: speaker)
}

private let goldens: [Golden] = [
    // --say
    Golden(name: "--say with broadcasting off",
           expected: CLIOutput(stderr: ["broadcasting is switched off"], exitCode: 1)) {
        try await announcement(["--say", "dinner is ready"], settings(enabled: false), Rig())
    },
    Golden(name: "--say in quiet hours speaks: it is deliberate",
           expected: CLIOutput(stdout: ["sent to Office"])) {
        try await announcement(["--say", "dinner is ready"], settings(quiet: true), Rig(), at: lateEvening)
    },
    Golden(name: "--announce in quiet hours (the hook's own) says nothing",
           expected: CLIOutput(stderr: ["Quiet hours active until 07:00. Nothing spoken."])) {
        try await announcement(["--announce", "the build is green"], settings(quiet: true), Rig(), at: lateEvening)
    },
    Golden(name: "--say with no speaker",
           expected: CLIOutput(stderr: [noSpeaker], exitCode: 1)) {
        try await announcement(["--say", "dinner is ready"], settings(speaker: false), Rig())
    },
    Golden(name: "--say with nothing to say",
           expected: CLIOutput(stderr: ["nothing to say after cleaning up the text"])) {
        try await announcement(["--say"], settings(), Rig())
    },
    Golden(name: "--say with no outputs",
           expected: CLIOutput(stdout: ["No outputs selected (home speakers and this Mac are both off)"])) {
        try await announcement(["--say", "dinner is ready"], settings(home: false, local: false), Rig())
    },
    Golden(name: "--say spoken on the home speaker",
           expected: CLIOutput(stdout: ["sent to Office"])) {
        let rig = try Rig()
        let out = try await announcement(["--say", "dinner", "is", "ready"], settings(), rig)
        #expect(rig.home.calls.all == ["dinner is ready"])
        let saved = rig.history.load()
        #expect(saved.map(\.targetName) == ["Office"])
        #expect(saved.map(\.source) == ["Say"])
        return out
    },
    Golden(name: "--say spoken on this Mac",
           expected: CLIOutput(stdout: ["spoke on this Mac"])) {
        let rig = try Rig()
        let out = try await announcement(["--say", "dinner is ready"], settings(home: false, local: true), rig)
        #expect(rig.local.calls.all.count == 1)
        #expect(rig.history.load().map(\.targetName) == ["This Mac"])
        return out
    },
    Golden(name: "--say on both, the home speaker failing",
           expected: CLIOutput(stdout: ["Spoke on this Mac (Home speaker failed: No speaker selected.)"],
                               stderr: ["error: Home speakers: No speaker selected."])) {
        let rig = try Rig()
        rig.home.failure = BroadcastError.noSpeaker
        return try await announcement(["--say", "dinner is ready"], settings(home: true, local: true), rig)
    },

    // --volume and friends: one JSON object, keys sorted, for macagent.
    Golden(name: "--volume with no speaker",
           expected: CLIOutput(stdout: [#"{"available":false,"reason":"\#(noSpeaker)"}"#], exitCode: 1)) {
        try await volume(["--volume"], settings(speaker: false), StandInVolume())
    },
    Golden(name: "--volume available",
           expected: CLIOutput(stdout: [#"{"available":true,"muted":false,"online":true,"percent":40,"speaker":"Office"}"#])) {
        try await volume(["--volume"], settings(), StandInVolume())
    },
    Golden(name: "--volume with an error",
           expected: CLIOutput(stdout: [#"{"available":false,"reason":"Office does not offer volume control through Google Home.","speaker":"Office"}"#], exitCode: 1)) {
        let speaker = StandInVolume()
        speaker.failure = VolumeError.unsupported("Office")
        return try await volume(["--volume"], settings(), speaker)
    },
    Golden(name: "--set-volume 101", expected: CLIOutput(stdout: [badLevel], exitCode: 1)) {
        try await volume(["--set-volume", "101"], settings(), StandInVolume())
    },
    Golden(name: "--set-volume x", expected: CLIOutput(stdout: [badLevel], exitCode: 1)) {
        try await volume(["--set-volume", "x"], settings(), StandInVolume())
    },
    Golden(name: "--set-volume 55",
           expected: CLIOutput(stdout: [#"{"available":true,"muted":false,"online":true,"percent":55,"speaker":"Office"}"#])) {
        try await volume(["--set-volume", "55"], settings(), StandInVolume())
    },

    // The app-identity commands.
    Golden(name: "--sign-out --chat", expected: CLIOutput(stdout: ["signed out of Google Chat"])) {
        try await signOutThroughTheCommandLine(["--sign-out", "--chat"], posts: "chatOnly=true")
    },
    Golden(name: "--sign-out", expected: CLIOutput(stdout: ["signed out of Google (Home and Chat)"])) {
        try await signOutThroughTheCommandLine(["--sign-out"], posts: "chatOnly=false")
    },
    Golden(name: "--discover with two homes",
           expected: CLIOutput(stdout: [
               "home: Lake House (h1)",
               "  kitchen\tSPEAKER\tKitchen\td1",
               "home: City Flat (h2)",
               "  office\tDISPLAY\tNest Hub · Office\td2",
           ])) {
        guard case .app(.success(.discover(let save, let home))) = try #require(VitruvianSpeakerCommandLine.parse(["--discover"])) else {
            Issue.record("--discover did not parse")
            return CLIOutput()
        }
        return await AppCommandRunner.discover(
            save: save, home: home, client: TwoHomes(), currentStructureId: "", apply: { _, _ in })
    },
    Golden(name: "a misplaced command flag",
           expected: CLIOutput(stderr: ["error: --discover must be the first argument", "run VitruvianSpeaker --help for usage"],
                               exitCode: 2)) {
        guard case .app(.failure(let usage)) = try #require(VitruvianSpeakerCommandLine.parse(["--chat", "--discover"])) else {
            Issue.record("a misplaced --discover was not a usage error")
            return CLIOutput()
        }
        return VitruvianSpeakerCommandLine.usageError(usage)
    },

    // --chat-monitor: the line, and the message under the profile's name.
    Golden(name: "--chat-monitor start",
           expected: CLIOutput(stdout: ["asked a running Vitruvian Speaker to start the chat monitor"])) {
        try chatMonitor("start")
    },
    Golden(name: "--chat-monitor stop",
           expected: CLIOutput(stdout: ["asked a running Vitruvian Speaker to stop the chat monitor"])) {
        try chatMonitor("stop")
    },
    Golden(name: "--chat-monitor pause",
           expected: CLIOutput(stderr: [#"error: --chat-monitor takes one of start or stop, not "pause""#,
                                        "run VitruvianSpeaker --help for usage"], exitCode: 2)) {
        guard case .chatMonitor(.failure(let usage)) = try #require(VitruvianSpeakerCommandLine.parse(["--chat-monitor", "pause"])) else {
            Issue.record("--chat-monitor pause was not a usage error")
            return CLIOutput()
        }
        return VitruvianSpeakerCommandLine.usageError(usage)
    },

    // --sign-in: the line printed while it waits, then who signed in.
    Golden(name: "--sign-in --chat",
           expected: CLIOutput(stdout: ["signed in as someone@example.com; scopes: chat.one chat.two"])) {
        guard case .signIn(let purpose) = try #require(VitruvianSpeakerCommandLine.parse(["--sign-in", "--chat"])) else {
            Issue.record("--sign-in --chat did not parse")
            return CLIOutput()
        }
        let progress = Calls<String>()
        let opened = Calls<String>()
        let notified = Calls<String>()
        let out = await VitruvianSpeakerCommandLine.signIn(
            purpose: purpose,
            signIn: { purpose, open in
                #expect(purpose == .chat)
                open(URL(string: "https://accounts.google.com/o/oauth2/v2/auth?client_id=x")!)
                return GoogleCredentials(
                    clientId: "c", clientSecret: "s", accessToken: "a", refreshToken: "r",
                    scopes: ["chat.one", "chat.two"], email: "someone@example.com")
            },
            openBrowser: { opened.add($0.host ?? "") }, progress: { progress.add($0) },
            notify: { notified.add("credentials changed") })
        #expect(progress.all == ["opening browser: accounts.google.com"])
        #expect(opened.all == ["accounts.google.com"])
        #expect(notified.all == ["credentials changed"])
        return out
    },
    Golden(name: "--sign-in failing", expected: CLIOutput(stderr: ["error: the browser was closed"], exitCode: 1)) {
        await VitruvianSpeakerCommandLine.signIn(
            purpose: .home, signIn: { _, _ in throw StandInFailure("the browser was closed") },
            openBrowser: { _ in }, progress: { _ in }, notify: { Issue.record("told a running Vitruvian Speaker after a failure") })
    },

    Golden(name: "--help", expected: CLIOutput(stdout: [helpText])) {
        #expect(VitruvianSpeakerCommandLine.parse(["-h"]) == .help)
        return try outcome(of: ["--help"])
    },
    Golden(name: "--version", expected: CLIOutput(stdout: ["Vitruvian Speaker \(VitruvianSpeakerVersion.current)"])) {
        try outcome(of: ["--version"])
    },
]

/// `--chat-monitor <word>`, posted to a recorder: the line it printed,
/// after checking the message went under the profile's name.
@MainActor
private func chatMonitor(_ word: String) throws -> CLIOutput {
    let root = try scratchDir()
    let profile = scratchProfile(in: root)
    guard case .chatMonitor(.success(let action)) = try #require(VitruvianSpeakerCommandLine.parse(["--chat-monitor", word])) else {
        Issue.record("--chat-monitor \(word) did not parse")
        return CLIOutput()
    }
    let posted = Calls<String>()
    let out = VitruvianSpeakerCommandLine.chatMonitor(action, profile: profile) { action, name in
        posted.add("\(name.rawValue) \(action.rawValue)")
    }
    #expect(posted.all == ["\(profile.messagePrefix).chat-monitor-control \(word)"])
    return out
}

/// The words-only flags.
@MainActor
private func outcome(of arguments: [String]) throws -> CLIOutput {
    switch try #require(VitruvianSpeakerCommandLine.parse(arguments)) {
    case .help: return VitruvianSpeakerCommandLine.help()
    case .version: return VitruvianSpeakerCommandLine.version()
    case let other:
        Issue.record("\(arguments) parsed as \(other)")
        return CLIOutput()
    }
}

// MARK: - Tests

@Suite struct CommandLineTests {
    @Test @MainActor func everyGoldenStillMatches() async throws {
        for golden in goldens {
            let actual = try await golden.run()
            #expect(actual == golden.expected, "\(golden.name)")
        }
    }

    /// Exactly the arguments Entry used to act on, in Entry's order of
    /// precedence; anything else starts the menu bar app.
    @Test func itRecognizesWhatEntryDid() {
        typealias C = VitruvianSpeakerCommandLine.Command
        let cases: [([String], C?)] = [
            ([], nil),
            (["--chat"], nil),
            (["-psn_0_12345"], nil),
            (["--announce", "hi"], .announce("hi", .claudeCode)),
            (["--announce", "hi", "there"], nil),
            (["--announce", "--claude-stop-hook"], .announce("--claude-stop-hook", .claudeCode)),
            (["--announce", "hi", "--source", "antigravity"], .announce("hi", .antigravity)),
            (["--announce", "hi", "--source", "opencode"], .announce("hi", .opencode)),
            (["--announce", "hi", "--source", "user"], nil),
            (["--claude-stop-hook"], .stopHook(.claudeCode)),
            (["--antigravity-hook"], .stopHook(.antigravity)),
            (["--opencode-hook"], .stopHook(.opencode)),
            (["--codex-hook"], .stopHook(.codex)),
            (["--sign-out"], .app(.success(.signOut(chatOnly: false)))),
            (["--login-item", "enable"], .app(.success(.loginItem(.enable)))),
            (["--test-media-pause"], .app(.success(.testMediaPause))),
            (["--chat-monitor", "start"], .chatMonitor(.success(.start))),
            (["--say", "--volume", "now"], .say("--volume now")),
            (["--say"], .say("")),
            (["--say", "hi", "--no-history"], .say("hi", records: false)),
            (["--say", "hi", "there", "--no-history"], .say("hi there", records: false)),
            (["--no-history", "--say", "hi"], .say("hi", records: false)),
            (["--source", "claude-code", "--no-history", "--say", "hi"], .say("hi", records: false)),
            (["--say", "--no-history"], .say("", records: false)),
            (["--say", "a", "--no-history", "b"], .say("a --no-history b")),
            (["--no-history"], .usage(UsageError("--no-history is only valid with --say"))),
            (["--volume", "--no-history"], .usage(UsageError("--no-history is only valid with --say"))),
            (["--state", "--json", "--no-history"], .usage(UsageError("--no-history is only valid with --say"))),
            (["--sign-out", "--no-history"], .usage(UsageError("--no-history is only valid with --say"))),
            (["--volume", "--mute"], .volume(.read)),
            (["--set-volume", "7"], .volume(.set(7))),
            (["--set-volume"], .volume(.invalidLevel)),
            (["--set-volume", "-1"], .volume(.invalidLevel)),
            (["--mute"], .volume(.mute)),
            (["--unmute"], .volume(.unmute)),
            (["--state", "--json"], .state(nil)),
            (["--json", "--state"], .state(nil)),
            (["--state"], .state(UsageError("--state requires --json"))),
            (["--apply", "--json", #"{"contract_version":1,"operations":[]}"#],
             .apply(.success(#"{"contract_version":1,"operations":[]}"#))),
            (["--apply"], .apply(.failure(UsageError("--apply requires --json <changes>")))),
            (["--say", "--state", "--json"], .say("--state --json")),
            (["--sign-in"], .signIn(.home)),
            (["--sign-in", "--chat"], .signIn(.chat)),
            (["--version", "--help"], .help),
            (["--version"], .version),
            (["--where"], .location),
            (["--say", "--where"], .say("--where")),
            (["--chat", "--where"], nil),
        ]
        for (arguments, expected) in cases {
            #expect(VitruvianSpeakerCommandLine.parse(arguments) == expected, "\(arguments)")
            #expect(VitruvianSpeakerCommandLine.recognizes(arguments) == (expected != nil), "\(arguments)")
        }
    }

    /// `--where`, for the conformance test: the profile's data folder, one
    /// line. Hidden: `--help` does not list it.
    @Test func whereSaysTheDataFolder() throws {
        let root = try scratchDir()
        let profile = scratchProfile(in: root)
        #expect(VitruvianSpeakerCommandLine.dataFolder(of: profile)
                == CLIOutput(stdout: [root.appendingPathComponent("data").path]))
        #expect(!helpText.contains("--where"))
        #expect(VitruvianSpeakerCommandLine.help() == CLIOutput(stdout: [helpText]))
    }

    /// The Stop hook, when the other Vitruvian Speaker is the one chosen and
    /// installed: `{}` and exit 0, and nothing is spoken or launched.
    @Test @MainActor func aHookStandsAsideForTheChosenOther() async throws {
        let root = try scratchDir()
        // Unique, so a de-duplication lock never silences a run.
        let reply = "The build is green and the change is ready \(UUID().uuidString)."
        let transcript = [
            #"{"message":{"role":"user","content":"is it done?"}}"#,
            #"{"message":{"role":"assistant","content":[{"type":"text","text":"\#(reply)"}]}}"#,
        ].joined(separator: "\n")
        let transcriptURL = root.appendingPathComponent("t.jsonl")
        try transcript.write(to: transcriptURL, atomically: true, encoding: .utf8)
        let input = try JSONSerialization.data(withJSONObject: ["transcript_path": transcriptURL.path])
        let profile = scratchProfile(in: root)
        let manager = ConfigManager(
            configPath: profile.settingsURL, historyPath: profile.historyURL,
            secrets: SecretStore(fileURL: profile.secretsURL))
        manager.config = settings()
        let history = BroadcastHistory(fileURL: profile.historyURL)
        let locks = root.appendingPathComponent("locks")
        try FileManager.default.createDirectory(at: locks, withIntermediateDirectories: true)

        let broadcasts = Calls<String>()
        let launches = Calls<String>()
        func hook(standsAside: Bool) async -> CLIOutput {
            await VitruvianSpeakerCommandLine.claudeStopHook(
                input: input, config: { manager }, history: history, standsAside: standsAside,
                lockDirectory: locks, launchDetached: { launches.add($0) },
                broadcaster: { text, _, _, _ in broadcasts.add(text); return true })
        }

        #expect(await hook(standsAside: true) == CLIOutput(stdout: ["{}"]))
        #expect(broadcasts.all.isEmpty, "the hook spoke for the side that was not chosen")
        #expect(launches.all.isEmpty)
        #expect(history.load().isEmpty)

        // This Mac speaking goes through a detached --announce: also held.
        manager.config.effectiveSpeakLocal = true
        #expect(await hook(standsAside: true) == CLIOutput(stdout: ["{}"]))
        #expect(launches.all.isEmpty, "the hook launched an announcement for the side that was not chosen")

        // The detached --announce itself prints nothing and says nothing.
        let rig = try Rig()
        let announced = await VitruvianSpeakerCommandLine.announce(
            reply, config: settings(), announcer: rig.announcer, history: rig.history, standsAside: true)
        #expect(announced == CLIOutput())
        #expect(rig.home.calls.all.isEmpty)

        // Control: the same run, standing in for no one, does speak.
        manager.config.effectiveSpeakLocal = false
        #expect(await hook(standsAside: false) == CLIOutput(stdout: ["{}"]))
        #expect(broadcasts.all.count == 1)
    }

    /// `--say` is someone asking, so it speaks whichever side is chosen,
    /// and says which one is in use.
    @Test @MainActor func aDeliberateSayDoesNotStandAside() async throws {
        for door in [VitruvianSpeakerProfile.Door.app, .extension] {
            let rig = try Rig()
            let out = await VitruvianSpeakerCommandLine.say(
                "dinner is ready", config: settings(), announcer: rig.announcer, history: rig.history,
                standsAside: true, door: door)
            let other = door == .app ? "extension" : "app"
            #expect(out == CLIOutput(stdout: ["sent to Office"],
                                     stderr: ["note: the Vitruvian Speaker \(other) is the one in use"]), "\(door)")
            #expect(rig.home.calls.all == ["dinner is ready"], "a script's --say was silenced")
        }
    }

    @Test func theExtensionHasNoLoginItem() {
        let refusal = "the extension runs while Vitruvian runs; it has no login item of its own"
        for action in LoginItemAction.allCases {
            #expect(VitruvianSpeakerCommandLine.loginItem(action, item: VitruvianSpeakerCommandLine.Parts.extension().loginItem)
                    == CLIOutput(stderr: ["error: \(refusal)"], exitCode: 1), "\(action)")
        }
        guard case .control(let control) = VitruvianSpeakerCommandLine.Parts.app().loginItem else {
            Issue.record("the app's parts have no login item")
            return
        }
        #expect(control is SystemLoginItem)
    }

    /// Nothing is chosen yet, so today's users never see a hook stand aside.
    @Test func nothingStandsAsideUntilAChoiceIsMade() {
        #expect(VitruvianSpeakerCommandLine.Parts.app().standsAside() == false)
        #expect(VitruvianSpeakerCommandLine.Parts.extension().standsAside() == false)
    }

    /// The Stop hook's detached announcement runs this program again: the
    /// app's, or for the extension, `bin/tool`, its own program. Nothing is
    /// started: the spawn is a recorder.
    @Test func theDetachedAnnouncementRunsThisProgram() throws {
        let program = try #require(Bundle.main.executablePath)
        let started = Calls<[String]>()
        #expect(DetachedAnnouncement.launch(text: "never spoken") { executable, arguments in
            started.add([executable] + arguments)
            return true
        })
        #expect(started.all == [[program, program, "--announce", "never spoken"]])
        #expect(DetachedAnnouncement.launch(text: "never spoken", executable: nil) { _, _ in
            Issue.record("started a program with none to start")
            return true
        } == false)
    }
}

// MARK: - The whole dispatch, on a real engine in a scratch folder

/// An engine on an extension profile in a scratch folder, with this Mac's
/// speech silent. Its settings file holds `settings`, or is absent.
@MainActor
private func scratchEngine(settings: String?) throws -> VitruvianSpeakerEngine {
    let profile = scratchProfile(in: try scratchDir())
    let folder = profile.settingsURL.deletingLastPathComponent()
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    if let settings { try settings.write(to: profile.settingsURL, atomically: true, encoding: .utf8) }
    return VitruvianSpeakerEngine(profile: profile, local: StandInLocal())
}

/// The extension's parts, with no browser.
private let scratchParts = VitruvianSpeakerCommandLine.Parts(
    openBrowser: { _ in Issue.record("opened a browser") },
    loginItem: .none(reason: VitruvianSpeakerCommandLine.Parts.extensionHasNoLoginItem),
    standsAside: { false })

/// A settings file that does not read: reading it prints a problem.
private let unreadableSettings = "{ not json"

/// `--say`'s `spoke`: what writes the session record the agent's hook reads
/// (`SessionBroadcastRecord`). Exit 0 alone is not "spoken": an agent's
/// switch off, no outputs and a skipped speaker all exit 0 with nothing said.
@Suite struct SayReportsWhatWasSpokenTests {
    private func spoke(_ config: SpeakerConfig, source: BroadcastSource = .claudeCode, failing: Bool = false) async throws -> (CLIOutput, Bool) {
        let rig = try Rig()
        if failing { rig.home.failure = URLError(.notConnectedToInternet) }
        let flag = Calls<Bool>()
        let out = await VitruvianSpeakerCommandLine.say(
            "the build is green", config: config, announcer: rig.announcer, history: rig.history,
            standsAside: false, door: rig.profile.door, source: source) { flag.add(true) }
        return (out, !flag.all.isEmpty)
    }

    @Test func spokenOnTheHomeSpeakersOrThisMacIsReported() async throws {
        #expect(try await spoke(settings()).1)
        #expect(try await spoke(settings(home: false, local: true)).1)
    }

    @Test func exitZeroWithNothingSpokenIsNot() async throws {
        var agentOff = settings()
        agentOff.setAnnounces(.claudeCode, false)
        let (off, offSpoke) = try await spoke(agentOff)
        #expect(off.exitCode == 0 && !offSpoke, "\(off)")
        let (none, noneSpoke) = try await spoke(settings(home: false, local: false))
        #expect(none.exitCode == 0 && !noneSpoke, "\(none)")
        let (failed, failedSpoke) = try await spoke(settings(), failing: true)
        #expect(failed.exitCode == 1 && !failedSpoke, "\(failed)")
    }
}

@Suite struct CommandLineDispatchTests {
    /// What the settings file is after a run: its text, or nil when absent.
    private func settingsText(_ engine: VitruvianSpeakerEngine) async -> String? {
        let url = await MainActor.run { engine.profile.settingsURL }
        return try? String(contentsOf: url, encoding: .utf8)
    }

    /// The commands that never read the settings still do not: with a
    /// settings file that does not read, nothing but their own lines is
    /// printed (reading it would print "Error loading speaker config" on
    /// stdout first); with none, none is written.
    @Test @MainActor func aCommandThatNeverReadTheSettingsStillDoesNot() async throws {
        let commands: [([String], (CLIOutput) -> Bool)] = [
            (["--version"], { $0 == CLIOutput(stdout: ["Vitruvian Speaker \(VitruvianSpeakerVersion.current)"]) }),
            (["--help"], { $0 == VitruvianSpeakerCommandLine.help() }),
            (["-h"], { $0 == VitruvianSpeakerCommandLine.help() }),
            (["--where"], { $0.stdout.count == 1 && $0.stderr.isEmpty }),
            (["--chat-monitor", "start"], { $0 == CLIOutput(stdout: ["asked a running Vitruvian Speaker to start the chat monitor"]) }),
            (["--chat-monitor", "pause"], { $0.exitCode == 2 }),
            (["--login-item", "status"], { $0.stderr == ["error: \(VitruvianSpeakerCommandLine.Parts.extensionHasNoLoginItem)"] }),
            (["--chat", "--discover"], { $0.exitCode == 2 }),
            (["--state"], { $0.exitCode == 2 }),
            (["--apply"], { $0.exitCode == 2 }),
            (["--set-volume", "x"], { $0 == CLIOutput(stdout: [badLevel], exitCode: 1) }),
        ]
        for settings in [unreadableSettings, nil] {
            for (arguments, expected) in commands {
                let engine = try scratchEngine(settings: settings)
                guard case .now(let out) = VitruvianSpeakerCommandLine.action(for: arguments, engine: engine, parts: scratchParts) else {
                    Issue.record("\(arguments) did not print at once")
                    continue
                }
                #expect(expected(out), "\(arguments): \(out)")
                #expect(!engine.configLoaded, "\(arguments) read the settings")
                #expect(await settingsText(engine) == settings, "\(arguments) changed the settings file")
            }
        }
    }

    /// The same for the commands that run off the main actor: building
    /// them reads nothing, and neither does running them.
    @Test @MainActor func aLongerCommandThatNeverReadTheSettingsStillDoesNot() async throws {
        for settings in [unreadableSettings, nil] {
            for arguments in [["--sign-in"], ["--sign-out"], ["--test-media-pause"], ["--claude-stop-hook"]] {
                let engine = try scratchEngine(settings: settings)
                let action = VitruvianSpeakerCommandLine.action(
                    for: arguments, engine: engine, parts: scratchParts, standardInput: { Data("not json".utf8) })
                guard case .headless(_, _, let body) = action else {
                    Issue.record("\(arguments) did not run off the main actor")
                    continue
                }
                #expect(!engine.configLoaded, "\(arguments) read the settings")
                // Running them: no sign-in client, no stored login and no
                // transcript, so none reaches Google. --test-media-pause
                // would pause this Mac's music, so it is not run.
                if arguments != ["--test-media-pause"] {
                    let out = await body()
                    #expect(out.exitCode == (arguments == ["--sign-in"] ? 1 : 0), "\(arguments): \(out)")
                    #expect(!engine.configLoaded, "\(arguments) read the settings while running")
                }
                #expect(await settingsText(engine) == settings, "\(arguments) changed the settings file")
            }
        }
    }

    /// The commands that always read the settings read them where they
    /// always did: --say and --announce at once, for their time limit; the
    /// volume flags only while running.
    @Test @MainActor func theSettingsAreReadWhereTheyAlwaysWere() async throws {
        for arguments in [["--say", "hi"], ["--announce", "hi"]] {
            let engine = try scratchEngine(settings: nil)
            _ = VitruvianSpeakerCommandLine.action(for: arguments, engine: engine, parts: scratchParts)
            #expect(engine.configLoaded, "\(arguments)")
        }
        for arguments in [["--volume"], ["--discover"]] {
            let engine = try scratchEngine(settings: nil)
            _ = VitruvianSpeakerCommandLine.action(for: arguments, engine: engine, parts: scratchParts)
            #expect(!engine.configLoaded, "\(arguments) read the settings before running")
        }
        // Running --volume with no speaker picked reaches no speaker.
        let engine = try scratchEngine(settings: nil)
        guard case .headless(_, _, let body) = VitruvianSpeakerCommandLine.action(
            for: ["--volume"], engine: engine, parts: scratchParts) else {
            Issue.record("--volume did not run off the main actor")
            return
        }
        #expect(await body() == CLIOutput(stdout: [#"{"available":false,"reason":"\#(noSpeaker)"}"#], exitCode: 1))
        #expect(engine.configLoaded)
    }

    /// A hook must never fail its agent: when the program cannot start (a
    /// build run by hand has no data folder), every hook still answers `{}`
    /// and exits 0, with the reason on stderr. Anything else is an error.
    @Test func everyHookAnswersEmptyAndExitsZeroWhenItCannotStart() {
        let reason = "run the installed extension, or set VITRUVIAN_SPEAKER_DATA_FOLDER"
        for agent in CodingAgent.allCases {
            let output = VitruvianSpeakerCommandLine.setupFailure(reason, arguments: [agent.hookArgument])
            #expect(output.stdout == ["{}"], "\(agent.hookArgument)")
            #expect(output.exitCode == 0, "\(agent.hookArgument)")
            #expect(output.stderr == ["error: \(reason)"], "\(agent.hookArgument)")
        }
        for arguments in [["--state", "--json"], ["--say", "hi"], ["--volume"]] {
            let output = VitruvianSpeakerCommandLine.setupFailure(reason, arguments: arguments)
            #expect(output.exitCode == 1, "\(arguments)")
            #expect(output.stdout.isEmpty, "\(arguments)")
        }
    }

    /// Each command's time limit and what it prints when it runs out.
    @Test @MainActor func everyCommandKeepsItsTimeLimit() throws {
        let timedOut = CLIOutput(stderr: ["error: timed out"], exitCode: 1)
        let volumeTimedOut = CLIOutput(stdout: [#"{"available":false,"reason":"timed out"}"#], exitCode: 1)
        let applyTimedOut = CLIOutput(
            stdout: [VitruvianSpeakerStateContract.encodeJSON(["ok": false, "error": ["code": "timed_out", "message": "timed out"]])],
            exitCode: 1
        )
        let limits: [([String], TimeInterval, CLIOutput)] = [
            (["--say", "hi"], 20, timedOut),
            (["--announce", "hi"], 20, timedOut),
            (["--claude-stop-hook"], 8, CLIOutput(stdout: ["{}"])),
            (["--antigravity-hook"], 8, CLIOutput(stdout: ["{}"])),
            (["--opencode-hook"], 8, CLIOutput(stdout: ["{}"])),
            (["--codex-hook"], 8, CLIOutput(stdout: ["{}"])),
            (["--volume"], 40, volumeTimedOut),
            (["--set-volume", "5"], 40, volumeTimedOut),
            (["--mute"], 40, volumeTimedOut),
            (["--apply", "--json", #"{"contract_version":1,"operations":[]}"#], 60, applyTimedOut),
            (["--sign-in"], 300, timedOut),
            (["--sign-out"], 30, timedOut),
            (["--discover"], 60, timedOut),
            (["--test-media-pause"], 30, timedOut),
        ]
        for (arguments, limit, output) in limits {
            let engine = try scratchEngine(settings: nil)
            guard case .headless(let timeout, let onTimeout, _) = VitruvianSpeakerCommandLine.action(
                for: arguments, engine: engine, parts: scratchParts, standardInput: { Data() }) else {
                Issue.record("\(arguments) did not run off the main actor")
                continue
            }
            #expect(timeout == limit, "\(arguments)")
            #expect(onTimeout == output, "\(arguments)")
        }
    }
}

// MARK: - Who asked: BroadcastSource and each agent's switch

@Suite struct BroadcastSourceTests {
    @Test func aGivenSourceWinsOverTheShell() {
        let claudeShell = ["CLAUDECODE": "1", "AI_AGENT": "claude-code"]
        #expect(BroadcastSource.resolve(arguments: ["--source", "antigravity", "--say", "hi"], environment: claudeShell)
                == .success(.antigravity))
        #expect(BroadcastSource.resolve(arguments: ["--source", "opencode", "--say", "hi"], environment: claudeShell)
                == .success(.opencode))
        #expect(BroadcastSource.resolve(arguments: ["--source", "user", "--say", "hi"], environment: claudeShell)
                == .success(.user), "a person can say it is them from an agent's shell")
        #expect(BroadcastSource.resolve(arguments: ["--source", "Claude", "--say", "hi"], environment: [:]) == .success(.claudeCode))
        #expect(BroadcastSource.resolve(arguments: ["--source", "agy", "--say", "hi"], environment: [:]) == .success(.antigravity))
        #expect(BroadcastSource.resolve(arguments: ["--source", "open-code", "--say", "hi"], environment: [:]) == .success(.opencode))
        #expect(BroadcastSource.resolve(arguments: ["--source", "open_code", "--say", "hi"], environment: [:]) == .success(.opencode))
    }

    @Test func aSourceInTheTextIsText() {
        // Everything after --say is what is spoken, flags and all.
        #expect(BroadcastSource.resolve(arguments: ["--say", "use", "--source", "antigravity"], environment: [:]) == .success(.user))
        #expect(VitruvianSpeakerCommandLine.parse(["--source", "antigravity", "--say", "use", "--source", "x"])
                == .say("use --source x"))
    }

    @Test func aBadSourceIsTheCallersMistake() {
        guard case .failure(let missing) = BroadcastSource.resolve(arguments: ["--source"], environment: [:]),
              case .failure(let unknown) = BroadcastSource.resolve(arguments: ["--source", "cursor", "--say", "x"], environment: [:])
        else {
            Issue.record("a bad --source resolved")
            return
        }
        #expect(missing.message.contains("needs a name"))
        #expect(unknown.message.contains("unknown --source cursor"))
        #expect(unknown.message.contains("user, claude-code, antigravity, opencode"))
    }

    @Test func theShellSaysWhichAgentRunsIt() {
        #expect(BroadcastSource.inferred(from: [:]) == .user)
        #expect(BroadcastSource.inferred(from: ["CLAUDECODE": "1"]) == .claudeCode)
        #expect(BroadcastSource.inferred(from: ["ANTIGRAVITY_AGENT": "1"]) == .antigravity)
        #expect(BroadcastSource.inferred(from: ["OPENCODE": "1"]) == .opencode)
        #expect(BroadcastSource.inferred(from: ["CLAUDECODE": "0"]) == .user, "only 1 counts")
        #expect(BroadcastSource.inferred(from: ["OPENCODE": "0"]) == .user, "only 1 counts")
        // Multiple inherited: AI_AGENT picks among the flagged ones.
        let both = ["CLAUDECODE": "1", "ANTIGRAVITY_AGENT": "1"]
        #expect(BroadcastSource.inferred(from: both.merging(["AI_AGENT": "antigravity"]) { $1 }) == .antigravity)
        #expect(BroadcastSource.inferred(from: both.merging(["AI_AGENT": "claude-code_2"]) { $1 }) == .claudeCode)
        #expect(BroadcastSource.inferred(from: both.merging(["AI_AGENT": "opencode"]) { $1 }) == .claudeCode,
                "AI_AGENT only chooses among the agents whose flag is 1")
        #expect(BroadcastSource.inferred(from: both) == .claudeCode, "no AI_AGENT: Claude Code, which sets CLAUDECODE")
        let agyAndOpenCode = ["ANTIGRAVITY_AGENT": "1", "OPENCODE": "1", "AI_AGENT": "opencode"]
        #expect(BroadcastSource.inferred(from: agyAndOpenCode) == .opencode,
                "OpenCode inside Antigravity sets AI_AGENT=opencode because Antigravity does not set AI_AGENT")
        let claudeAndOpenCode = ["CLAUDECODE": "1", "OPENCODE": "1", "AI_AGENT": "claude-code_2"]
        #expect(BroadcastSource.inferred(from: claudeAndOpenCode) == .claudeCode,
                "OpenCode uses AI_AGENT ||= opencode, so an outer Claude Code's AI_AGENT stays")
    }

    @Test func theHistoryNamesWhoAsked() {
        #expect(BroadcastSource.user.historyLabel == "Say")
        #expect(BroadcastSource.claudeCode.historyLabel == "Claude Code")
        #expect(BroadcastSource.antigravity.historyLabel == "Antigravity")
        #expect(BroadcastSource.opencode.historyLabel == "OpenCode")
        #expect(BroadcastSource.user.agent == nil)
    }

    @Test func aConfigWithoutTheKeysSpeaksForAllAgents() throws {
        let old = try JSONDecoder().decode(SpeakerConfig.self, from: Data(#"{"enabled": true, "default_target": "", "structure_id": "", "targets": {}}"#.utf8))
        #expect(old.announces(.claudeCode) && old.announces(.antigravity) && old.announces(.opencode) && old.announces(.codex), "as before the switches existed")
        var config = old
        config.setAnnounces(.antigravity, false)
        config.setAnnounces(.opencode, false)
        let json = try #require(String(data: JSONEncoder().encode(config), encoding: .utf8))
        #expect(json.contains(#""announce_antigravity":false"#))
        #expect(json.contains(#""announce_opencode":false"#))
        #expect(!json.contains("announce_claude_code"), "a switch never turned is not written")
        let read = try JSONDecoder().decode(SpeakerConfig.self, from: Data(json.utf8))
        #expect(read.announces(.claudeCode))
        #expect(!read.announces(.antigravity))
        #expect(!read.announces(.opencode))
        let explicit = try JSONDecoder().decode(
            SpeakerConfig.self, from: Data(#"{"enabled": true, "default_target": "", "structure_id": "", "targets": {}, "announce_claude_code": false}"#.utf8))
        #expect(!explicit.announces(.claudeCode))
        #expect(explicit.announces(.antigravity))
        #expect(explicit.announces(.opencode))
    }

    private func speaking() -> SpeakerConfig {
        var config = SpeakerConfig(enabled: true, defaultTarget: "", structureId: "")
        config.effectiveSpeakHome = false
        config.effectiveSpeakLocal = true
        return config
    }

    @Test @MainActor func anAgentsSayNeedsItsSwitch() async throws {
        let rig = try Rig()
        var config = speaking()
        config.setAnnounces(.antigravity, false)
        let off = await VitruvianSpeakerCommandLine.say(
            "done", config: config, announcer: rig.announcer, history: rig.history,
            standsAside: false, door: rig.profile.door, source: .antigravity)
        #expect(off == CLIOutput(stderr: [VitruvianSpeakerCommandLine.agentSwitchedOff(.antigravity)]),
                "the person's choice: exit 0, so the agent is not told it failed")
        #expect(off.stderr == ["Antigravity announcements are switched off in Vitruvian Speaker. Nothing spoken."])
        #expect(rig.local.calls.all.isEmpty)
        #expect(rig.history.load().isEmpty)

        // The other agent, and a person, still speak.
        let claude = await VitruvianSpeakerCommandLine.say(
            "built", config: config, announcer: rig.announcer, history: rig.history,
            standsAside: false, door: rig.profile.door, source: .claudeCode)
        #expect(claude.exitCode == 0)
        let person = await VitruvianSpeakerCommandLine.say(
            "dinner", config: config, announcer: rig.announcer, history: rig.history,
            standsAside: false, door: rig.profile.door)
        #expect(person.exitCode == 0)
        #expect(rig.local.calls.all == ["built", "dinner"])
        #expect(rig.history.load().map(\.source) == ["Say", "Claude Code"], "newest first, each under who asked")
    }

    @Test @MainActor func theSideInUseHoldsTheSwitches() async throws {
        let rig = try Rig()
        let mine = settings()
        var inUse = speaking()
        let routed = await VitruvianSpeakerCommandLine.say(
            "on this Mac", config: mine, announcer: rig.announcer, history: rig.history,
            standsAside: true, door: rig.profile.door, source: .opencode, inUse: inUse)
        #expect(routed.exitCode == 0)
        #expect(rig.local.calls.all == ["on this Mac"], "speaks on the outputs chosen in the active Vitruvian Speaker")
        #expect(rig.home.calls.all.isEmpty, "does not fall back to the passive side's home speaker toggle")

        inUse.setAnnounces(.claudeCode, false)
        let refused = await VitruvianSpeakerCommandLine.say(
            "x", config: mine, announcer: rig.announcer, history: rig.history,
            standsAside: true, door: rig.profile.door, source: .claudeCode, inUse: inUse)
        #expect(refused.stderr == [VitruvianSpeakerCommandLine.agentSwitchedOff(.claudeCode)])
        #expect(rig.local.calls.all == ["on this Mac"])
        inUse.enabled = false
        let masterOff = await VitruvianSpeakerCommandLine.say(
            "x", config: mine, announcer: rig.announcer, history: rig.history,
            standsAside: true, door: rig.profile.door, source: .antigravity, inUse: inUse)
        #expect(masterOff == CLIOutput(stderr: ["broadcasting is switched off"], exitCode: 1))
    }

    @Test @MainActor func aReplaySpeaksWithoutListingItAgain() async throws {
        let rig = try Rig()
        let out = await VitruvianSpeakerCommandLine.say(
            "again", config: speaking(), announcer: rig.announcer, history: rig.history,
            standsAside: false, door: rig.profile.door, records: false)
        #expect(out.exitCode == 0)
        #expect(rig.local.calls.all == ["again"])
        #expect(rig.history.load().isEmpty)
    }

    /// `--say <text> --no-history` goes through the real parser to the same
    /// engine call as `--say`, with `records: false`; plain `--say` records.
    @Test @MainActor func sayNoHistorySpeaksButDoesNotRecordAndPlainSayDoes() async throws {
        let quiet = try Rig()
        let replay = try await announcement(["--say", "again", "--no-history"], speaking(), quiet)
        #expect(replay.exitCode == 0)
        #expect(quiet.local.calls.all == ["again"], "--no-history must still speak")
        #expect(quiet.history.load().isEmpty, "--no-history added to the history")

        let loud = try Rig()
        let plain = try await announcement(["--say", "again"], speaking(), loud)
        #expect(plain.exitCode == 0)
        #expect(loud.local.calls.all == ["again"])
        #expect(loud.history.load().count == 1, "plain --say stopped recording")
    }

    /// A usage error is exit 2 with the usual message, never the menu bar app.
    @Test @MainActor func noHistoryWithoutSayIsAUsageErrorNotTheMenuBarApp() throws {
        for arguments in [["--no-history"], ["--volume", "--no-history"]] {
            #expect(VitruvianSpeakerCommandLine.recognizes(arguments), "\(arguments) would start the menu bar app")
        }
        let out = VitruvianSpeakerCommandLine.usageError(UsageError("--no-history is only valid with --say"))
        #expect(out.exitCode == 2)
    }

    @Test @MainActor func theStopHooksAnnouncementFollowsClaudeCodesSwitch() async throws {
        let rig = try Rig()
        var config = speaking()
        config.setAnnounces(.claudeCode, false)
        let off = await VitruvianSpeakerCommandLine.announce(
            "reply", config: config, announcer: rig.announcer, history: rig.history, standsAside: false)
        #expect(off.stderr == [VitruvianSpeakerCommandLine.agentSwitchedOff(.claudeCode)])
        #expect(off.exitCode == 0)
        #expect(rig.local.calls.all.isEmpty)
        config.setAnnounces(.claudeCode, true)
        config.setAnnounces(.antigravity, false)
        let on = await VitruvianSpeakerCommandLine.announce(
            "reply", config: config, announcer: rig.announcer, history: rig.history, standsAside: false)
        #expect(on.exitCode == 0)
        #expect(rig.local.calls.all == ["reply"], "Antigravity's switch is not Claude Code's")
    }

    @Test func sourceIsNotAnAppCommand() {
        // `--source` first is a --say line, never "must be the first argument".
        #expect(AppCommandParser.parse(["--source", "claude-code", "--say", "hi"]) == nil)
        #expect(VitruvianSpeakerCommandLine.recognizes(["--source", "claude-code", "--say", "hi"]))
    }
}

/// `--announce` and an agent's `--say` say who they are from; a person's
/// own `--say` never does.
@Suite struct SourceLabelCommandLineTests {
    @Test func theDetachedAnnouncementSpeaksTheLabelFirst() async throws {
        let rig = try Rig()
        var config = settings()
        config.effectiveAnnouncementStyle = .verbatim
        config.effectiveAnnounceSource = .appAndSession
        _ = try rig.history.append(BroadcastLogItem(
            text: "x", targetName: "Office", source: "Claude Code", session: SessionOrigin(id: "other", name: "Dedupe")))
        let out = await VitruvianSpeakerCommandLine.announce(
            "The build is green.", session: SessionOrigin(id: "mine", name: "repo: Courier"), config: config,
            announcer: rig.announcer, history: rig.history, standsAside: false)
        #expect(out.exitCode == 0)
        #expect(rig.home.calls.all == ["Claude, Courier: The build is green."])
        #expect(rig.history.load().first?.text == "The build is green.")
        #expect(rig.history.load().first?.session == "mine")
    }

    @Test func aPersonsSayIsNeverLabelled() async throws {
        let rig = try Rig()
        var config = settings()
        config.effectiveAnnounceSource = .app
        _ = await VitruvianSpeakerCommandLine.say(
            "Dinner is ready.", config: config, announcer: rig.announcer, history: rig.history,
            standsAside: false, door: .app)
        _ = await VitruvianSpeakerCommandLine.say(
            "Tests pass.", config: config, announcer: rig.announcer, history: rig.history,
            standsAside: false, door: .app, source: .antigravity)
        #expect(rig.home.calls.all == ["Dinner is ready.", "Antigravity: Tests pass."])
    }
}

// MARK: - A hook whose stdin never closes

/// The time limit's timer for `boundedRun`, held: the test fires it itself
/// instead of waiting for a clock that a busy machine can delay.
final class HeldTimer: @unchecked Sendable {
    private let lock = NSLock()
    private var item: DispatchWorkItem?
    private var limit: TimeInterval?

    var seconds: TimeInterval? { lock.withLock { limit } }
    var isCancelled: Bool { lock.withLock { item?.isCancelled ?? false } }

    func schedule(_ seconds: TimeInterval, _ timer: DispatchWorkItem) {
        lock.withLock {
            limit = seconds
            item = timer
        }
    }

    /// The limit passes now.
    func fire() { lock.withLock { item }?.perform() }
}

/// A flag one task sets and another reads.
private final class Finished: @unchecked Sendable {
    private let lock = NSLock()
    private var value = false
    func set() { lock.withLock { value = true } }
    var isSet: Bool { lock.withLock { value } }
}

@Suite(.serialized) struct HookStandardInputTests {
    /// An agent that starts the hook and never closes its stdin used to
    /// hang the hook forever: the read ran before the 8 s limit started,
    /// and the limit's timeout fallback only exists once the read returns.
    @Test func aHookWhoseStandardInputNeverClosesStillGetsAnAnswer() async throws {
        var ends: [Int32] = [0, 0]
        #expect(pipe(&ends) == 0)
        let saved = dup(0)
        dup2(ends[0], 0)
        let finished = Finished()
        let engine = try await MainActor.run { try scratchEngine(settings: nil) }
        let settingsURL = await MainActor.run { engine.profile.settingsURL }
        Task { @MainActor in
            // The real reader: no stand-in for standard input.
            let action = VitruvianSpeakerCommandLine.action(for: ["--claude-stop-hook"], engine: engine, parts: scratchParts)
            if case .headless(let timeout, _, let body) = action {
                #expect(timeout == 8)
                let output = await body()
                #expect(output == CLIOutput(stdout: ["{}"]))
            } else {
                Issue.record("not a headless action")
            }
            finished.set()
        }
        // The hook gives up on its input after its own 4 s limit; however
        // long a busy machine takes to get there, the answer comes.
        let started = ContinuousClock.now
        await until { finished.isSet }
        let waited = ContinuousClock.now - started
        let answered = finished.isSet
        // Let a reader that waits for the end of input finish, so a build
        // that still has the bug fails here instead of hanging the run.
        // The hook's own reader thread may still be inside read(2) on the
        // pipe when standard input is put back below: a read in progress
        // keeps the pipe it started on, and this close ends it there.
        close(ends[1])
        var more = 0
        while !finished.isSet, more < 30 {
            try await Task.sleep(for: .milliseconds(100))
            more += 1
        }
        dup2(saved, 0)
        close(saved)
        close(ends[0])
        #expect(answered, "the hook was still waiting for its input after \(waited)")
        let log = (try? String(contentsOf: HookDecisionLog.url(beside: settingsURL), encoding: .utf8)) ?? ""
        #expect(log.contains("claude-code silent the agent did not finish sending the hook's input"), "\(log)")
    }

    /// The limit passes while the work is still running (the test fires
    /// the limit's timer from inside the work, so no clock decides it): the
    /// run is logged as late and still waited for. A quick run calls the
    /// timer off and logs nothing.
    @Test func aHookThatTakesLongerThanItsLimitSaysSoAndIsStillWaitedFor() async throws {
        let late = Finished()
        let timer = HeldTimer()
        let output = await VitruvianSpeakerCommandLine.boundedRun(within: 0.2, late: { late.set() }, schedule: timer.schedule) {
            timer.fire()
            return CLIOutput(stdout: ["late"])
        }
        #expect(timer.seconds == 0.2, "the timer is the limit given")
        #expect(late.isSet, "a run past its limit is logged")
        #expect(output == CLIOutput(stdout: ["late"]), "and not abandoned: a broadcast may still be sending")
        let notLate = Finished()
        let quickTimer = HeldTimer()
        let quick = await VitruvianSpeakerCommandLine.boundedRun(
            within: 1, late: { notLate.set() }, schedule: quickTimer.schedule) { CLIOutput(stdout: ["{}"]) }
        #expect(quick == CLIOutput(stdout: ["{}"]))
        #expect(quickTimer.isCancelled, "the limit's timer is called off once the work is done")
        quickTimer.fire()
        #expect(!notLate.isSet, "a quick run logs nothing, even when its timer goes off after")
    }

    /// The real timer, as the hook uses it: the work runs until the limit
    /// has passed and been logged, however long a busy machine takes.
    @Test func theRealTimerLogsALateRun() async {
        let late = Finished()
        let output = await VitruvianSpeakerCommandLine.boundedRun(within: 0.05, late: { late.set() }) {
            await until { late.isSet }
            return CLIOutput(stdout: ["late"])
        }
        #expect(late.isSet)
        #expect(output == CLIOutput(stdout: ["late"]))
    }
}
