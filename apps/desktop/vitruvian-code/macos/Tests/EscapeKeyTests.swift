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

import MacTestSupport
import XCTest

import VitruvianCodeCore

/// What Esc does in a window that shows the chat. Each app's window takes
/// the key before the chat's views see it and asks the session
/// (`pressEscape`), so the rule is tested here without a window: an editor
/// open in the chat closes first, then a reply in flight is stopped, and
/// only a press with neither is the window's.
@MainActor
final class EscapeKeyTests: XCTestCase {
    private typealias Key = VitruvianCodeEscapeKey

    // MARK: - The rule

    func testAnOpenEditorIsClosedWhateverElseIsGoingOn() {
        XCTAssertEqual(Key.action(inlineEditorOpen: true, replyToStop: false), .closeInlineEditor)
        XCTAssertEqual(Key.action(inlineEditorOpen: true, replyToStop: true), .closeInlineEditor,
                       "the editor comes before the reply: one press does not also stop it")
    }

    func testWithNoEditorAReplyInFlightIsStopped() {
        XCTAssertEqual(Key.action(inlineEditorOpen: false, replyToStop: true), .stopReply)
    }

    func testWithNothingInTheWayTheWindowGoes() {
        XCTAssertEqual(Key.action(inlineEditorOpen: false, replyToStop: false), .dismiss)
    }

    // MARK: - The session doing it

    private final class QuietHost: VitruvianCodeHost {
        var configuredBotDirectory = ""
        var startsBotAtLaunch = false
        var planMode = false
        var hiddenClaudeSessionIDs: [String] = []
        var chosenProviderID: UUID?
        var savedProviders: [VitruvianCodeCLIProvider] = []
        var promptHistory: [String] = []
        var worktreeMode = false
        var timelineOnLeft = false
        var strings = VitruvianCodeHostStrings()
        func turnNeedsApproval(_ notice: VitruvianCodeTurnNotice) {}
        func turnFinished(_ notice: VitruvianCodeTurnNotice, isChatVisible: Bool) {}
    }

    /// An agent that is started and never answers, so a turn stays in
    /// flight until the test ends it. It counts how often it is told to stop.
    @MainActor
    private final class World {
        var terminations = 0
        var agentExit: (@MainActor @Sendable (Int32) -> Void)?

        var environment: VitruvianCodeEngine.Environment {
            VitruvianCodeEngine.Environment(
                defaults: ScratchDefaults.suite(named: "com.vitruviansoftware.vitruvian-code.tests.unused")!,
                home: "/Users/rig",
                processEnvironment: ["PATH": "/usr/bin"],
                stateDirectory: "/Users/rig/state",
                isExecutable: { _ in false },
                fileExists: { _ in false },
                readFile: { _ in nil },
                readTail: { _, _ in nil },
                writePrivateFile: { _, _ in false },
                removeFile: { _ in },
                isBotProcess: { _ in false },
                signal: { _, _ in },
                launchBot: { _, _, _, _, _ in throw CocoaError(.fileWriteUnknown) },
                schedule: { _, _ in },
                openFile: { _ in },
                launchAgent: { [unowned self] _, _, _, _, _, onExit in
                    agentExit = onExit
                    return VitruvianCodeRunningAgent(terminate: { [unowned self] in terminations += 1 })
                },
                listSessions: { _, _, _ in [] })
        }
    }

    /// A session with a reply in flight in the conversation on show.
    private func sessionWithAReplyInFlight(_ world: World) -> VitruvianCodeQuickPromptSession {
        let session = VitruvianCodeQuickPromptSession(environment: world.environment, host: QuietHost())
        session.send("go on", configuration: VitruvianCodeConfiguration(model: "m1"), agentPath: "/fake/agy")
        XCTAssertTrue(session.isRunning)
        XCTAssertEqual(session.mode, .chat)
        return session
    }

    /// Ends the turn as a stopped agent does, and the timers with it.
    private func end(_ session: VitruvianCodeQuickPromptSession, _ world: World) {
        world.agentExit?(15)
        session.stopTranscriptFollower()
    }

    func testEscClosesTheModelEditorAndNothingElse() {
        let world = World()
        let session = sessionWithAReplyInFlight(world)
        defer { end(session, world) }
        session.isEditingModel = true

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .closeInlineEditor,
                       "the key is taken: the window does not close")
        XCTAssertFalse(session.isEditingModel, "the editor is closed")
        XCTAssertEqual(world.terminations, 0, "the reply behind the editor goes on arriving")
        XCTAssertTrue(session.isRunning)
        XCTAssertEqual(session.mode, .chat)
    }

    func testTheNextEscStopsTheReplyAndTheOneAfterIsTheWindows() {
        let world = World()
        let session = sessionWithAReplyInFlight(world)
        defer { session.stopTranscriptFollower() }
        session.isEditingModel = true
        _ = session.pressEscape(stoppingReply: true)

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .stopReply)
        XCTAssertEqual(world.terminations, 1, "the agent was told to stop, once")
        world.agentExit?(15)
        XCTAssertFalse(session.isRunning)

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .dismiss, "nothing is left of the chat's: the window goes")
        XCTAssertEqual(world.terminations, 1)
        XCTAssertEqual(session.mode, .chat, "the conversation is kept")
    }

    func testEscWithNothingOpenAndNothingRunningIsTheWindows() {
        let session = VitruvianCodeQuickPromptSession(environment: World().environment, host: QuietHost())
        XCTAssertFalse(session.cancelInlineEditing(), "there is no editor to close")
        XCTAssertEqual(session.pressEscape(stoppingReply: true), .dismiss)
        XCTAssertEqual(session.mode, .compact)
        XCTAssertFalse(session.isEditingModel)
    }

    /// Esc stops a reply only while its conversation is what the window
    /// shows. With the session list over it, the press closes the list and
    /// the reply goes on arriving; only the next press stops it.
    func testAReplyBehindTheSessionListIsNotStopped() {
        let world = World()
        let session = sessionWithAReplyInFlight(world)
        defer { end(session, world) }
        session.toggleSessions(configuration: VitruvianCodeConfiguration())
        XCTAssertEqual(session.mode, .sessions)

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .closeSessions)
        XCTAssertEqual(session.mode, .chat, "back to the conversation, not out of the window")
        XCTAssertEqual(world.terminations, 0)
        XCTAssertTrue(session.isRunning)

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .stopReply)
        XCTAssertEqual(world.terminations, 1)
    }

    // MARK: - The innermost thing first

    func testTheInnermostThingOnShowClosesFirst() {
        XCTAssertEqual(Key.action(inlineEditorOpen: true, replyToStop: true, panelOpen: true,
                                  suggestionsOpen: true, sessionsOpen: true), .closeInlineEditor)
        XCTAssertEqual(Key.action(inlineEditorOpen: false, replyToStop: true, panelOpen: true,
                                  suggestionsOpen: true, sessionsOpen: true), .closePanel)
        XCTAssertEqual(Key.action(inlineEditorOpen: false, replyToStop: true, panelOpen: false,
                                  suggestionsOpen: true, sessionsOpen: true), .closeSuggestions)
        XCTAssertEqual(Key.action(inlineEditorOpen: false, replyToStop: true, panelOpen: false,
                                  suggestionsOpen: false, sessionsOpen: true), .closeSessions)
        XCTAssertEqual(Key.action(inlineEditorOpen: false, replyToStop: true, panelOpen: false,
                                  suggestionsOpen: false, sessionsOpen: false), .stopReply)
    }

    /// Esc in the session list used to close the whole panel (1.55.0
    /// click-through). It closes the list, and the next press is the window's.
    func testEscInTheSessionListClosesTheListAndKeepsTheWindow() {
        let session = VitruvianCodeQuickPromptSession(environment: World().environment, host: QuietHost())
        session.toggleSessions(configuration: VitruvianCodeConfiguration())
        XCTAssertEqual(session.mode, .sessions)

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .closeSessions)
        XCTAssertEqual(session.mode, .compact, "with no conversation, back to the bare input")
        XCTAssertEqual(session.pressEscape(stoppingReply: true), .dismiss)
    }

    /// Esc on the `/` menu used to close the whole panel. It hides the menu,
    /// keeps what was typed, and the menu comes back when the draft changes.
    func testEscHidesTheSlashMenuAndKeepsTheDraft() {
        let session = VitruvianCodeQuickPromptSession(environment: World().environment, host: QuietHost())
        session.draft = "/c"
        XCTAssertFalse(session.matchingSlashCommands.isEmpty, "the menu is showing")

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .closeSuggestions)
        XCTAssertTrue(session.matchingSlashCommands.isEmpty, "the menu is hidden")
        XCTAssertEqual(session.draft, "/c", "what was typed stays")
        XCTAssertEqual(session.pressEscape(stoppingReply: true), .dismiss, "the next press is the window's")

        session.draft = "/co"
        XCTAssertFalse(session.matchingSlashCommands.isEmpty, "typing brings the menu back")
    }

    /// Typing `/` in the bare input opens the drawer to give the list room.
    /// Esc on the list used to leave the session list showing in its place;
    /// it goes back to the bare input. A drawer the user opened stays open.
    func testEscOnAListTypedIntoTheBareInputGoesBackToIt() {
        let session = VitruvianCodeQuickPromptSession(environment: World().environment, host: QuietHost())
        session.draft = "/c"
        session.openSessionsForSuggestions(configuration: VitruvianCodeConfiguration())
        XCTAssertEqual(session.mode, .sessions)

        XCTAssertEqual(session.pressEscape(stoppingReply: true), .closeSuggestions)
        XCTAssertEqual(session.mode, .compact, "back to the bare input, not the session list")
        XCTAssertEqual(session.draft, "/c")

        let opened = VitruvianCodeQuickPromptSession(environment: World().environment, host: QuietHost())
        opened.toggleSessions(configuration: VitruvianCodeConfiguration())
        opened.draft = "/c"
        XCTAssertEqual(opened.pressEscape(stoppingReply: true), .closeSuggestions)
        XCTAssertEqual(opened.mode, .sessions, "the drawer the user opened stays")
    }

    /// Vitruvian's windows close on Esc and let the reply go on arriving.
    /// They still close an open editor first.
    func testAWindowWhoseEscNeverStopsAReply() {
        let world = World()
        let session = sessionWithAReplyInFlight(world)
        defer { end(session, world) }

        XCTAssertEqual(session.pressEscape(stoppingReply: false), .dismiss)
        XCTAssertEqual(world.terminations, 0, "the reply goes on arriving behind the closed window")
        XCTAssertTrue(session.isRunning)

        session.isEditingModel = true
        XCTAssertEqual(session.pressEscape(stoppingReply: false), .closeInlineEditor)
        XCTAssertFalse(session.isEditingModel)
        XCTAssertEqual(world.terminations, 0)
    }

    func testCancellingClosesAnOpenEditorOnce() {
        let session = VitruvianCodeQuickPromptSession(environment: World().environment, host: QuietHost())
        session.isEditingModel = true
        XCTAssertTrue(session.cancelInlineEditing())
        XCTAssertFalse(session.isEditingModel)
        XCTAssertFalse(session.cancelInlineEditing(), "a second call finds nothing open")
    }
}
