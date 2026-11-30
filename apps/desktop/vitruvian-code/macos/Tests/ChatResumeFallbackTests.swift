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
@testable import VitruvianCodeCore
import XCTest

/// A chat whose saved session the agent cannot reopen starts a new one instead of failing, and a
/// retry of a first turn that failed does not try to reopen a session that may never have been
/// saved. Both follow T3 Code: `ProviderTurnStartService.ts` opens a fresh native thread on
/// `resume_failed`, and `ClaudeAdapterV2.ts` resumes only a session that opened or had a turn.
@MainActor
final class ChatResumeFallbackTests: XCTestCase {
    private static let spec = AgentProcessLaunchSpec(
        executable: "/fake/acp-agent",
        arguments: ["acp"],
        environment: [:],
        workingDirectory: "/workspace"
    )
    private static let freshNotice = "Starting a new session. The agent won’t remember earlier messages in this chat."
    private static let handoffNotice = "Starting a new session with this agent. It gets a summary of this chat so far."

    // MARK: - Scripted agent replies

    private static func ok(_ result: [String: ACPJSONValue]) -> ACPFixtureStep {
        .agentSend(.object(["jsonrpc": .string("2.0"), "id": .string("$id"), "result": .object(result)]))
    }

    private static func rpcError(_ code: Int, _ message: String) -> ACPFixtureStep {
        .agentSend(.object([
            "jsonrpc": .string("2.0"),
            "id": .string("$id"),
            "error": .object(["code": .int(code), "message": .string(message)]),
        ]))
    }

    private static func initialized(_ capabilities: [String: ACPJSONValue]) -> [ACPFixtureStep] {
        [
            .expectClientRequest(method: "initialize"),
            ok(["protocolVersion": .int(1), "agentCapabilities": .object(capabilities)]),
        ]
    }

    private static let resumeCapability: [String: ACPJSONValue] = [
        "sessionCapabilities": .object(["resume": .object([:])]),
    ]

    private static func say(_ text: String, in session: String) -> ACPFixtureStep {
        .agentSend(.object([
            "jsonrpc": .string("2.0"),
            "method": .string("session/update"),
            "params": .object([
                "sessionId": .string(session),
                "update": .object([
                    "sessionUpdate": .string("agent_message_chunk"),
                    "content": .object(["type": .string("text"), "text": .string(text)]),
                ]),
            ]),
        ]))
    }

    private func methods(_ agent: ScriptedACPAgent) async -> [String] {
        await agent.allClientMessages().compactMap { $0.objectValue?["method"]?.stringValue }
    }

    private func waitUntilIdle(_ session: VitruvianCodeQuickPromptSession, _ what: String) async throws {
        try await withACPTestTimeout(seconds: 5.0, description: what) {
            while await MainActor.run(body: { session.isRunning }) {
                try await Task.sleep(nanoseconds: 10_000_000)
            }
        }
    }

    // MARK: - ACPConnection

    func testAResumeTheAgentRejectsOpensANewSessionInstead() async throws {
        let agent = ScriptedACPAgent()
        let connection = ACPConnection(launchSpec: Self.spec, policy: .none, processFactory: agent.makeProcessFactory())
        let driver = Task {
            try await agent.playSteps(Self.initialized(Self.resumeCapability) + [
                .expectClientRequest(method: "session/resume"),
                Self.rpcError(-32603, "Session not found: old-1"),
                .expectClientRequest(method: "session/new"),
                Self.ok(["sessionId": .string("fresh-1")]),
            ])
        }
        let started = try await withACPTestTimeout(seconds: 3.0) {
            try await connection.start(AgentSessionRequest(workingDirectory: "/workspace", resumeSessionID: "old-1"))
        }
        try await withACPTestTimeout(seconds: 3.0) { try await driver.value }
        XCTAssertEqual(started, "fresh-1")
        let sent = await methods(agent)
        XCTAssertEqual(sent, ["initialize", "session/resume", "session/new"])
        await connection.stop()
    }

    func testALoadTheAgentRejectsOpensANewSessionInstead() async throws {
        let agent = ScriptedACPAgent()
        let connection = ACPConnection(launchSpec: Self.spec, policy: .none, processFactory: agent.makeProcessFactory())
        let driver = Task {
            try await agent.playSteps(Self.initialized(["loadSession": .bool(true)]) + [
                .expectClientRequest(method: "session/load"),
                Self.rpcError(-32602, "Failed to read session"),
                .expectClientRequest(method: "session/new"),
                Self.ok(["sessionId": .string("fresh-2")]),
            ])
        }
        let started = try await withACPTestTimeout(seconds: 3.0) {
            try await connection.start(AgentSessionRequest(workingDirectory: "/workspace", resumeSessionID: "old-2"))
        }
        try await withACPTestTimeout(seconds: 3.0) { try await driver.value }
        XCTAssertEqual(started, "fresh-2")
        await connection.stop()
    }

    func testASignInTheAgentAsksForOnResumeIsNotTakenForAMissingSession() async throws {
        let agent = ScriptedACPAgent()
        let connection = ACPConnection(launchSpec: Self.spec, policy: .none, processFactory: agent.makeProcessFactory())
        let driver = Task {
            try await agent.playSteps(Self.initialized(Self.resumeCapability) + [
                .expectClientRequest(method: "session/resume"),
                Self.rpcError(-32000, "Authentication required"),
            ])
        }
        do {
            _ = try await withACPTestTimeout(seconds: 3.0) {
                try await connection.start(AgentSessionRequest(workingDirectory: "/workspace", resumeSessionID: "old-3"))
            }
            XCTFail("a sign-in the agent wants must fail the start, not open a new session")
        } catch {
            // It fails as a sign-in failure: that is what the chat offers a sign-in for.
        }
        try await withACPTestTimeout(seconds: 3.0) { try await driver.value }
        let sent = await methods(agent)
        XCTAssertFalse(sent.contains("session/new"), "\(sent)")
        await connection.stop()
    }

    /// The app talks ACP to the Claude helper (Agent SDK), so the same fallback covers it.
    func testTheClaudeHelperConnectionOpensANewSessionWhenResumeIsRejected() async throws {
        let agent = ScriptedACPAgent()
        let connection = ClaudeSDKConnection(
            launchSpec: Self.spec,
            bundled: BundledNode(nodeURL: URL(fileURLWithPath: "/fake/node"),
                                 helperURL: URL(fileURLWithPath: "/fake/claude-helper.mjs")),
            claudePath: "/fake/claude",
            providerID: UUID(),
            secrets: nil,
            modeProvider: { (.standard, false) },
            versionProbe: { "2.1.400 (Claude Code)" },
            processFactory: agent.makeProcessFactory()
        )
        let driver = Task {
            try await agent.playSteps(Self.initialized(Self.resumeCapability) + [
                .expectClientRequest(method: "session/resume"),
                Self.rpcError(-32603, "No conversation found with session ID: old-4"),
                .expectClientRequest(method: "session/new"),
                Self.ok(["sessionId": .string("fresh-4")]),
            ])
        }
        let started = try await withACPTestTimeout(seconds: 3.0) {
            try await connection.start(AgentSessionRequest(workingDirectory: "/workspace", resumeSessionID: "old-4"))
        }
        try await withACPTestTimeout(seconds: 3.0) { try await driver.value }
        XCTAssertEqual(started, "fresh-4")
        await connection.stop()
    }

    // MARK: - The chat

    /// The reported bug: the first turn fails after its session opened, and the retry asked the
    /// agent to resume that session, which it never saved ("session not found").
    func testARetryOfAFailedFirstTurnOpensANewSessionInsteadOfResumingTheFailedOne() async throws {
        let first = ScriptedACPAgent()
        let second = ScriptedACPAgent()
        let connections = [
            ACPConnection(launchSpec: Self.spec, policy: .none, processFactory: first.makeProcessFactory()),
            ACPConnection(launchSpec: Self.spec, policy: .none, processFactory: second.makeProcessFactory()),
        ]
        var made = 0
        let rig = ComposerRig()
        var environment = rig.environment
        environment.makeConnection = { _ in
            defer { made += 1 }
            return connections[min(made, connections.count - 1)]
        }
        let session = VitruvianCodeQuickPromptSession(environment: environment, host: rig.host)
        session.takeCheckpoint = { _ in nil }
        let configuration = VitruvianCodeConfiguration(approvalMode: .yolo, activeProvider: .claude)

        session.send("check", configuration: configuration, agentPath: "/fake/acp")
        try await first.playSteps(Self.initialized(Self.resumeCapability) + [
            .expectClientRequest(method: "session/new"),
            Self.ok(["sessionId": .string("sess-1")]),
            .expectClientRequest(method: "session/prompt"),
            Self.rpcError(-32603, "Internal error"),
        ])
        try await waitUntilIdle(session, "the failed first turn")
        XCTAssertEqual(session.lastFailedPrompt, "check")

        session.send("check", configuration: configuration, agentPath: "/fake/acp")
        try await second.playSteps(Self.initialized(Self.resumeCapability) + [
            .expectClientRequest(method: "session/new"),
            Self.ok(["sessionId": .string("sess-2")]),
            .expectClientRequest(method: "session/prompt"),
            Self.say("done", in: "sess-2"),
            Self.ok(["stopReason": .string("end_turn")]),
        ])
        try await waitUntilIdle(session, "the retry")

        let sent = await methods(second)
        XCTAssertFalse(sent.contains("session/resume"), "the retry must not resume the failed session: \(sent)")
        XCTAssertEqual(session.conversationID, "sess-2")
        XCTAssertNil(session.lastFailedPrompt)
        XCTAssertFalse(session.messages.contains { $0.text == Self.freshNotice || $0.text == Self.handoffNotice },
                       "nothing was lost, so no new-session notice")
    }

    /// A chat whose saved session the agent rejects carries on in a new session: the chat says so
    /// once, and the new session is handed the chat so far, as on a switch of agent.
    func testAChatWhoseSessionTheAgentRejectsCarriesOnInANewSessionWithTheChatHandedOver() async throws {
        let first = ScriptedACPAgent()
        let second = ScriptedACPAgent()
        let connections = [
            ACPConnection(launchSpec: Self.spec, policy: .none, processFactory: first.makeProcessFactory()),
            ACPConnection(launchSpec: Self.spec, policy: .none, processFactory: second.makeProcessFactory()),
        ]
        var made = 0
        let rig = ComposerRig()
        var environment = rig.environment
        environment.makeConnection = { _ in
            defer { made += 1 }
            return connections[min(made, connections.count - 1)]
        }
        let session = VitruvianCodeQuickPromptSession(environment: environment, host: rig.host)
        session.takeCheckpoint = { _ in nil }
        // The idle agent is put to sleep at once, so the next turn reopens its session.
        session.idleConnectionTimeout = 0.01
        let configuration = VitruvianCodeConfiguration(approvalMode: .yolo, activeProvider: .claude)

        session.send("remember the word pelican", configuration: configuration, agentPath: "/fake/acp")
        try await first.playSteps(Self.initialized(Self.resumeCapability) + [
            .expectClientRequest(method: "session/new"),
            Self.ok(["sessionId": .string("sess-1")]),
            .expectClientRequest(method: "session/prompt"),
            Self.say("noted: pelican", in: "sess-1"),
            Self.ok(["stopReason": .string("end_turn")]),
        ])
        try await waitUntilIdle(session, "the first turn")
        try await withACPTestTimeout(seconds: 3.0, description: "the idle agent to stop") {
            while await MainActor.run(body: { connections[0].isConnected }) {
                try await Task.sleep(nanoseconds: 10_000_000)
            }
        }

        session.send("what was the word?", configuration: configuration, agentPath: "/fake/acp")
        try await second.playSteps(Self.initialized(Self.resumeCapability) + [
            .expectClientRequest(method: "session/resume"),
            Self.rpcError(-32603, "Session not found: sess-1"),
            .expectClientRequest(method: "session/new"),
            Self.ok(["sessionId": .string("sess-2")]),
            .expectClientRequest(method: "session/prompt"),
            Self.say("pelican", in: "sess-2"),
            Self.ok(["stopReason": .string("end_turn")]),
        ])
        try await waitUntilIdle(session, "the second turn")

        XCTAssertEqual(session.conversationID, "sess-2")
        XCTAssertNil(session.lastFailedPrompt)
        let notices = session.messages.filter { $0.text == Self.handoffNotice || $0.text == Self.freshNotice }
        XCTAssertEqual(notices.map(\.text), [Self.handoffNotice], "one notice, saying the chat was handed over")

        let prompt = await second.allClientMessages()
            .first { $0.objectValue?["method"]?.stringValue == "session/prompt" }
        let promptText = (prompt?.objectValue?["params"]?.objectValue?["prompt"]?.arrayValue ?? [])
            .compactMap { $0.objectValue?["text"]?.stringValue }
            .joined(separator: "\n")
        XCTAssertTrue(promptText.contains("remember the word pelican"), promptText)
        XCTAssertTrue(promptText.contains("noted: pelican"), promptText)
        XCTAssertTrue(promptText.contains("what was the word?"), promptText)
    }
}
