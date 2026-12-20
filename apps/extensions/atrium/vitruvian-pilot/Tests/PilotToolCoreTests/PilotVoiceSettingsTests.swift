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
import PilotToolCore
import VitruvianToolProtocol
import XCTest

private final class RecordingSpeechEngine: SpeechEngine {
    let name = "fake-system"
    private let lock = NSLock()
    var spoken: [String] = []
    var stopCount = 0
    var onSpeak: ((String) -> Void)?

    func speak(_ text: String) {
        lock.lock()
        spoken.append(text)
        let cb = onSpeak
        lock.unlock()
        cb?(text)
    }

    func stop() {
        lock.lock()
        stopCount += 1
        lock.unlock()
    }
}

final class PilotVoiceSettingsTests: XCTestCase {
    func testLiveDuplexPreferenceLoadsAndUsesGeminiKey() {
        let prefs = PilotPreferences.load(
            bool: { _ in nil },
            string: { key in
                key == PilotPreferences.liveKey ? "gemini-duplex:gemini-live-duplex-1" : nil
            }
        )
        XCTAssertEqual(prefs.live, "gemini-duplex:gemini-live-duplex-1")
        XCTAssertEqual(prefs.liveSpec, "gemini-duplex:gemini-live-duplex-1")
        XCTAssertEqual(prefs.liveKeyName, "GEMINI_API_KEY")
        XCTAssertEqual(prefs.liveCompany, "Google")
        XCTAssertEqual(prefs.brainEnv["FREEFALL_LIVE"], "gemini-duplex:gemini-live-duplex-1")
    }

    func testVoiceSettingsStoreRoundTripAndCorruptFallback() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("pilot-voice-store-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let store = PilotVoiceSettingsStore(toolDataDirectory: dir)
        XCTAssertEqual(store.load(), PilotVoiceSettings(output: .auto))

        try store.save(PilotVoiceSettings(output: .macSystem))
        XCTAssertEqual(store.load(), PilotVoiceSettings(output: .macSystem))

        try Data("not-valid-json".utf8).write(to: store.fileURL)
        XCTAssertEqual(store.load(), PilotVoiceSettings(output: .auto))
    }

    func testVoiceResolutionCoversAutoSpeakerAndMacModes() {
        let autoWithSpeaker = PilotVoiceSettings(output: .auto).resolve(speakerExecutablePath: "/opt/speaker")
        XCTAssertTrue(autoWithSpeaker.usesVitruvianSpeaker)
        XCTAssertTrue(autoWithSpeaker.speakerAvailable)
        XCTAssertEqual(autoWithSpeaker.speakerExecutablePath, "/opt/speaker")

        let autoWithoutSpeaker = PilotVoiceSettings(output: .auto).resolve(speakerExecutablePath: nil)
        XCTAssertFalse(autoWithoutSpeaker.usesVitruvianSpeaker)
        XCTAssertFalse(autoWithoutSpeaker.speakerAvailable)
        XCTAssertNil(autoWithoutSpeaker.speakerExecutablePath)

        let macForced = PilotVoiceSettings(output: .macSystem).resolve(speakerExecutablePath: "/opt/speaker")
        XCTAssertFalse(macForced.usesVitruvianSpeaker)
        XCTAssertTrue(macForced.speakerAvailable)
    }

    func testSpeakerExecutableDiscoveryOrderAndEmptyOverride() {
        let custom = VitruvianSpeakerBridge.discoverExecutable(
            ownExecutablePath: "/Tools/dev.vitruvian.pilot/bin/tool",
            home: "/Users/test",
            environment: [VitruvianSpeakerBridge.programEnvKey: "/custom/VitruvianSpeaker"],
            isExecutable: { $0 == "/custom/VitruvianSpeaker" }
        )
        XCTAssertEqual(custom, "/custom/VitruvianSpeaker")

        let disabled = VitruvianSpeakerBridge.discoverExecutable(
            ownExecutablePath: "/Tools/dev.vitruvian.pilot/bin/tool",
            home: "/Users/test",
            environment: [VitruvianSpeakerBridge.programEnvKey: ""],
            isExecutable: { _ in true }
        )
        XCTAssertNil(disabled)

        let sibling = VitruvianSpeakerBridge.discoverExecutable(
            ownExecutablePath: "/CustomAtrium/Tools/dev.vitruvian.pilot/bin/tool",
            home: "/Users/test",
            environment: [:],
            isExecutable: { $0 == "/CustomAtrium/Tools/dev.vitruvian.speaker/bin/tool" }
        )
        XCTAssertEqual(sibling, "/CustomAtrium/Tools/dev.vitruvian.speaker/bin/tool")

        let appFallback = VitruvianSpeakerBridge.discoverExecutable(
            ownExecutablePath: "/Other/bin/tool",
            home: "/Users/test",
            environment: [:],
            isExecutable: { $0 == "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker" }
        )
        XCTAssertEqual(appFallback, "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker")
    }

    func testCleanForSpeechAndChildEnvironmentScrubbing() {
        XCTAssertNil(VitruvianSpeakerBridge.cleanForSpeech("   \n\t  "))
        XCTAssertNil(VitruvianSpeakerBridge.cleanForSpeech("----"))
        XCTAssertEqual(
            VitruvianSpeakerBridge.arguments(for: "  --claude-stop-hook\nDone!\tAll set. "),
            ["--no-history", "--say", "claude-stop-hook Done! All set."]
        )
        let long = String(repeating: "a", count: 800)
        XCTAssertEqual(VitruvianSpeakerBridge.cleanForSpeech(long)?.count, VitruvianSpeakerBridge.maxSpeechLength)

        let scrubbed = VitruvianSpeakerBridge.childEnvironment(from: [
            "PATH": "/usr/bin",
            "CLAUDECODE": "1",
            "ANTIGRAVITY_CONVERSATION_ID": "abc",
            "CODEX_THREAD_ID": "t1",
            "VITRUVIAN_SPEAKER_SOURCE": "claude",
        ])
        XCTAssertEqual(scrubbed["PATH"], "/usr/bin")
        XCTAssertNil(scrubbed["CLAUDECODE"])
        XCTAssertNil(scrubbed["ANTIGRAVITY_CONVERSATION_ID"])
        XCTAssertNil(scrubbed["CODEX_THREAD_ID"])
        XCTAssertNil(scrubbed["VITRUVIAN_SPEAKER_SOURCE"])
    }

    func testReplySpeakerUsesVitruvianSpeakerAndFallsBackOnFailure() {
        let fallback = RecordingSpeechEngine()
        let firstDone = expectation(description: "first line spoken via Vitruvian Speaker")
        let fallbackDone = expectation(description: "second line fell back to Mac speech")

        var calls: [[String]] = []
        let callsLock = NSLock()
        fallback.onSpeak = { text in
            if text == "Second reply" {
                fallbackDone.fulfill()
            }
        }

        let speaker = PilotReplySpeaker(
            executablePath: "/opt/vitruvian-speaker",
            runner: { path, args, env, _ in
                XCTAssertEqual(path, "/opt/vitruvian-speaker")
                XCTAssertNil(env["CLAUDECODE"])
                callsLock.lock()
                calls.append(args)
                let index = calls.count
                callsLock.unlock()
                if index == 1 {
                    firstDone.fulfill()
                    return .init(succeeded: true)
                }
                return .init(succeeded: false)
            },
            fallback: fallback,
            environmentProvider: { ["PATH": "/usr/bin", "CLAUDECODE": "1"] }
        )

        speaker.speak("First reply")
        speaker.speak("Second reply")

        wait(for: [firstDone, fallbackDone], timeout: 3.0)
        XCTAssertEqual(calls.count, 2)
        XCTAssertEqual(calls[0], ["--no-history", "--say", "First reply"])
        XCTAssertEqual(calls[1], ["--no-history", "--say", "Second reply"])
        XCTAssertEqual(fallback.spoken, ["Second reply"])
    }

    func testReplySpeakerStopCancelsInFlightAndDropsQueuedLines() {
        let fallback = RecordingSpeechEngine()
        let started = expectation(description: "first utterance started")
        let cancelled = expectation(description: "first utterance cancelled")
        let gate = DispatchSemaphore(value: 0)
        var invocationCount = 0

        let speaker = PilotReplySpeaker(
            executablePath: "/opt/vitruvian-speaker",
            runner: { _, _, _, registerCancel in
                invocationCount += 1
                var didCancel = false
                registerCancel {
                    didCancel = true
                    cancelled.fulfill()
                    gate.signal()
                }
                started.fulfill()
                _ = gate.wait(timeout: .now() + 2.0)
                return .init(succeeded: false, cancelled: didCancel)
            },
            fallback: fallback
        )

        speaker.speak("First long sentence")
        speaker.speak("Second queued sentence")
        wait(for: [started], timeout: 2.0)
        speaker.stop()
        wait(for: [cancelled], timeout: 2.0)

        // Allow queue to drain briefly and verify second line never ran and fallback stayed empty.
        Thread.sleep(forTimeInterval: 0.05)
        XCTAssertEqual(invocationCount, 1)
        XCTAssertTrue(fallback.spoken.isEmpty)
        XCTAssertGreaterThanOrEqual(fallback.stopCount, 1)
    }

    func testSessionConfigSuppressesUpstreamSpeechWhenExternalSpeakerActive() {
        var prefs = PilotPreferences()
        prefs.speakReplies = true
        let url = URL(string: "ws://127.0.0.1:9999/v1/session")!

        let external = AgentRunner.sessionConfig(
            url, token: "t", mode: .dryRun, selfTest: false, preferences: prefs, usesExternalSpeaker: true
        )
        XCTAssertEqual(external.speech?.enabled, false)

        let builtIn = AgentRunner.sessionConfig(
            url, token: "t", mode: .dryRun, selfTest: false, preferences: prefs, usesExternalSpeaker: false
        )
        XCTAssertEqual(builtIn.speech?.enabled, true)
    }

    func testSettingsPageRendersVoiceOutputSection() {
        let pilot = PilotTool(runner: DryRunChecks())
        let voice = PilotVoicePanelState(
            settings: PilotVoiceSettings(output: .auto),
            speakRepliesEnabled: false,
            speakerExecutablePath: "/Tools/dev.vitruvian.speaker/bin/tool"
        )
        let tree = pilot.settingsPage(voice: voice, composer: false)
        let ids = tree.blocks.compactMap(\.id)
        XCTAssertTrue(ids.contains(VoiceBlocks.output))
        XCTAssertTrue(ids.contains(VoiceBlocks.test))
        XCTAssertTrue(VoiceBlocks.owns(VoiceBlocks.output))
        XCTAssertFalse(VoiceBlocks.owns(DeciderBlocks.mode))
    }
}
