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

import ColabGPU
import Foundation
import Testing
@testable import VitruvianSpeakerCore

// MARK: - Test Doubles

private final class VoiceLabMockRunner: ColabCommandRunning, @unchecked Sendable {
    private let lock = NSLock()
    private var _commands: [[String]] = []
    private var _uploadedRemotePaths: [String] = []
    var onDownload: (@Sendable (_ remotePath: String, _ localPath: String) throws -> Void)?
    var failExec = false

    var commands: [[String]] { lock.withLock { _commands } }
    var uploadedRemotePaths: [String] { lock.withLock { _uploadedRemotePaths } }

    func run(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?,
        stdinData: Data?,
        timeout: TimeInterval?,
        onOutputLine: (@Sendable (String) -> Void)?
    ) async throws -> ColabCommandResult {
        lock.withLock { _commands.append(arguments) }

        if arguments.first == "upload", arguments.count >= 4 {
            let remote = arguments[arguments.count - 1]
            lock.withLock { _uploadedRemotePaths.append(remote) }
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }

        if arguments.first == "exec", failExec {
            return ColabCommandResult(exitCode: 1, stdout: "", stderr: "CUDA OOM")
        }

        if arguments.first == "download", arguments.count >= 4 {
            let remote = arguments[arguments.count - 2]
            let local = arguments[arguments.count - 1]
            if let onDownload {
                try onDownload(remote, local)
            }
            return ColabCommandResult(exitCode: 0, stdout: "", stderr: "")
        }

        return ColabCommandResult(exitCode: 0, stdout: "ok\n", stderr: "")
    }

    func spawnLongRunning(
        executable: String,
        arguments: [String],
        environment: [String: String],
        workingDirectory: URL?
    ) throws -> any ColabLongRunningProcess {
        fatalError("VoiceLab uses ColabEphemeralJob, not long-running processes")
    }
}

private func makeLabScratchDir() throws -> URL {
    let dir = FileManager.default.temporaryDirectory
        .appendingPathComponent("voicelab-test-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    return dir
}

private func makeFakeColabBinary(in dir: URL) throws -> String {
    let path = dir.appendingPathComponent("colab").path
    let ok = FileManager.default.createFile(
        atPath: path,
        contents: Data("#!/bin/sh\nexit 0\n".utf8),
        attributes: [.posixPermissions: 0o755]
    )
    #expect(ok)
    return path
}

private func makeToneWAV(seconds: Double, amplitude: Int16 = 8000, clipEveryNSamples: Int? = nil) -> Data {
    let count = Int(seconds * Double(AIVoiceAudio.sampleRate))
    var samples = [Int16](repeating: 0, count: count)
    for i in 0..<count {
        if let n = clipEveryNSamples, i % n == 0 {
            samples[i] = Int16.max
        } else {
            let phase = 2.0 * Double.pi * 440.0 * Double(i) / Double(AIVoiceAudio.sampleRate)
            samples[i] = Int16((sin(phase) * Double(amplitude)).rounded())
        }
    }
    return AIVoiceClip.wav(int16: samples)
}

// MARK: - Tests

@Suite("Voice Lab & Flagged-Clip Regression")
struct AIVoiceLabTests {

    @Test("CLI parsing handles eval, design, clone, and rejects invalid combinations")
    func cliParsing() {
        #expect(
            VitruvianSpeakerCommandLine.parse(["--voice-lab", "eval"])
                == .voiceLab(.success(.eval(
                    flagged: true,
                    texts: [],
                    models: ColabTTSModel.allCases,
                    voiceID: nil,
                    accelerator: .l4,
                    outputDirectory: nil
                )))
        )

        #expect(
            VitruvianSpeakerCommandLine.parse([
                "--voice-lab", "eval",
                "--text", "Hello world",
                "--text", "Second line",
                "--models", "qwen3-tts-bf16,f5-tts",
                "--voice", "ryan",
                "--gpu", "A100",
                "--output", "/tmp/out",
            ]) == .voiceLab(.success(.eval(
                flagged: false,
                texts: ["Hello world", "Second line"],
                models: [.qwen3TtsBf16, .f5Tts],
                voiceID: "ryan",
                accelerator: .a100,
                outputDirectory: "/tmp/out"
            )))
        )

        #expect(
            VitruvianSpeakerCommandLine.parse([
                "--voice-lab", "design", "Narrator", "Warm baritone voice", "--gpu", "H100",
            ]) == .voiceLab(.success(.design(
                name: "Narrator",
                description: "Warm baritone voice",
                accelerator: .h100,
                model: .qwen3TtsBf16
            )))
        )

        #expect(
            VitruvianSpeakerCommandLine.parse([
                "--voice-lab", "clone", "Mum", "~/Desktop/mum.m4a", "Hello love", "--model", "omnivoice", "--gpu", "L4",
            ]) == .voiceLab(.success(.clone(
                name: "Mum",
                file: "~/Desktop/mum.m4a",
                transcript: "Hello love",
                accelerator: .l4,
                model: .omniVoice
            )))
        )

        // Design rejects non-design models
        if case .voiceLab(.failure) = VitruvianSpeakerCommandLine.parse([
            "--voice-lab", "design", "Narrator", "Warm voice", "--model", "omnivoice",
        ]) {} else {
            Issue.record("Expected failure for design with omnivoice")
        }

        // Rejects unknown subcommand
        if case .voiceLab(.failure) = VitruvianSpeakerCommandLine.parse(["--voice-lab", "bogus"]) {} else {
            Issue.record("Expected failure for unknown --voice-lab subcommand")
        }
    }

    @Test("AIVoiceLabAudioMetrics analyzes duration, peak, RMS dB, and clipped samples")
    func audioMetricsAnalysis() throws {
        let wav = makeToneWAV(seconds: 2.0, amplitude: 16384, clipEveryNSamples: 1000)
        let metrics = try #require(AIVoiceLabAudioMetrics.analyze(wavData: wav))
        #expect(metrics.sampleRate == 24000)
        #expect(abs(metrics.audioSeconds - 2.0) < 0.001)
        #expect(abs(metrics.peakAmplitude - (32767.0 / 32768.0)) < 0.001)
        #expect(metrics.rmsDB > -15.0 && metrics.rmsDB < 0.0)
        #expect(metrics.clippedSamples == 48)
    }

    @Test("Flagged-clip discovery reads flagged/*/clip.json, baseline WAVs, and saved voice refs")
    func flaggedClipDiscovery() throws {
        let dir = try makeLabScratchDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let store = AIVoiceStore(root: dir.appendingPathComponent("ai-voices", isDirectory: true))
        let refWAV = makeToneWAV(seconds: 4.0)
        let savedVoice = try store.save(name: "Velvet", transcript: "Reference words.", source: .recorded, wav: refWAV)

        let clips = SpokenClipStore(root: dir.appendingPathComponent("spoken-clips", isDirectory: true))
        let flaggedClipDir = clips.flaggedRoot.appendingPathComponent("0000000001", isDirectory: true)
        try FileManager.default.createDirectory(at: flaggedClipDir, withIntermediateDirectories: true)

        let record = SpokenClipRecord(
            id: "0000000001",
            sequence: 1,
            status: .done,
            text: "Flagged announcement with distortion.",
            voiceID: savedVoice.id,
            voiceName: savedVoice.name,
            model: AIVoiceModel.clone.id,
            source: "Claude Code",
            started: Date(),
            firstAudioSeconds: 0.4,
            serverRate: 1.5,
            receivedSeconds: 2.0,
            keptSeconds: 2.0,
            truncated: false,
            doneAfterSeconds: 2.5,
            pauses: 0,
            outcome: .finished,
            message: nil,
            timeline: [],
            flaggedAt: Date(),
            flagPendingAt: nil
        )
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode(record).write(to: flaggedClipDir.appendingPathComponent(SpokenClipStore.recordFileName))
        try makeToneWAV(seconds: 2.0).write(to: flaggedClipDir.appendingPathComponent(SpokenClipStore.receivedFileName))

        let baselineOut = dir.appendingPathComponent("out/baseline", isDirectory: true)
        let cases = AIVoiceLab.loadFlaggedCases(
            clips: clips,
            store: store,
            voiceOverride: nil,
            baselineCopyDirectory: baselineOut
        )
        #expect(cases.count == 1)
        let first = try #require(cases.first)
        #expect(first.id == "0000000001")
        #expect(first.text == "Flagged announcement with distortion.")
        #expect(first.voiceID == savedVoice.id)
        #expect(first.referenceLocalPath == store.referenceURL(savedVoice.id).path)
        #expect(first.referenceTranscript == "Reference words.")
        #expect(first.baselineRelativeWAV == "baseline/0000000001_baseline.wav")
        #expect(FileManager.default.fileExists(atPath: baselineOut.appendingPathComponent("0000000001_baseline.wav").path))
    }

    @Test("Voice Lab eval runs ColabEphemeralJob, writes report.json and self-contained index.html, and guarantees colab stop")
    func evalGeneratesReportHTMLAndCleansUp() async throws {
        let dir = try makeLabScratchDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let colabBin = try makeFakeColabBinary(in: dir)
        let runner = VoiceLabMockRunner()
        let cli = ColabCLI(runner: runner, executablePath: colabBin)
        let job = ColabEphemeralJob(cli: cli)

        let store = AIVoiceStore(root: dir.appendingPathComponent("ai-voices", isDirectory: true))
        let clips = SpokenClipStore(root: dir.appendingPathComponent("spoken-clips", isDirectory: true))
        let outputDir = dir.appendingPathComponent("eval-output", isDirectory: true)

        let sampleWAV = makeToneWAV(seconds: 1.5, amplitude: 12000)
        runner.onDownload = { remote, local in
            let localURL = URL(fileURLWithPath: local)
            try FileManager.default.createDirectory(at: localURL.deletingLastPathComponent(), withIntermediateDirectories: true)
            if remote.hasSuffix("report.json") {
                let results = [
                    AIVoiceLabSampleResult(
                        promptID: "phrase-001",
                        text: "Build <passed> & verified!",
                        voiceID: "aiden",
                        model: .qwen3TtsBf16,
                        wavFilename: "phrase-001__qwen3-tts-bf16.wav",
                        generationSeconds: 0.45,
                        audioSeconds: 1.5,
                        rtf: 0.30,
                        peakAmplitude: 0.5,
                        rmsDB: -10.0,
                        clippedSamples: 0
                    ),
                    AIVoiceLabSampleResult(
                        promptID: "phrase-001",
                        text: "Build <passed> & verified!",
                        voiceID: "aiden",
                        model: .omniVoice,
                        wavFilename: "phrase-001__omnivoice.wav",
                        generationSeconds: 0.60,
                        audioSeconds: 1.5,
                        rtf: 0.40,
                        peakAmplitude: 0.5,
                        rmsDB: -10.0,
                        clippedSamples: 0
                    ),
                ]
                let report = AIVoiceLabReport(
                    accelerator: .l4,
                    models: [.qwen3TtsBf16, .omniVoice],
                    prompts: [],
                    results: results
                )
                try AIVoiceLab.encoder.encode(report).write(to: localURL)
            } else {
                try sampleWAV.write(to: localURL)
            }
        }

        let output = await AIVoiceLab.eval(
            flagged: false,
            texts: ["Build <passed> & verified!"],
            models: [.qwen3TtsBf16, .omniVoice],
            voiceID: "aiden",
            accelerator: .l4,
            outputDirectory: outputDir,
            clips: clips,
            store: store,
            job: job
        )
        #expect(output.exitCode == 0)

        // Guaranteed colab new + colab stop
        #expect(runner.commands.contains { $0.first == "new" })
        #expect(runner.commands.contains { $0.first == "stop" })

        let reportURL = outputDir.appendingPathComponent("report.json")
        let htmlURL = outputDir.appendingPathComponent("index.html")
        #expect(FileManager.default.fileExists(atPath: reportURL.path))
        #expect(FileManager.default.fileExists(atPath: htmlURL.path))

        let html = try String(contentsOf: htmlURL, encoding: .utf8)
        #expect(html.contains("<audio controls preload=\"none\" src=\"phrase-001__qwen3-tts-bf16.wav\">"))
        #expect(html.contains("<audio controls preload=\"none\" src=\"phrase-001__omnivoice.wav\">"))
        // XSS / HTML escaping check
        #expect(html.contains("Build &lt;passed&gt; &amp; verified!"))
        #expect(!html.contains("Build <passed>"))

        // Verify ColabEphemeralJob still runs `colab stop` even when exec fails
        runner.failExec = true
        let failedOutput = await AIVoiceLab.eval(
            flagged: false,
            texts: ["Failure check"],
            models: [.qwen3TtsBf16],
            voiceID: "aiden",
            accelerator: .t4,
            outputDirectory: dir.appendingPathComponent("eval-fail", isDirectory: true),
            clips: clips,
            store: store,
            job: job
        )
        #expect(failedOutput.exitCode == 1)
        let stopCount = runner.commands.filter { $0.first == "stop" }.count
        #expect(stopCount == 2)
    }

    @Test("Voice Lab design and clone offload to Colab GPU, validate via AIVoiceClip, and save to AIVoiceStore")
    func designAndCloneOffload() async throws {
        let dir = try makeLabScratchDir()
        defer { try? FileManager.default.removeItem(at: dir) }

        let colabBin = try makeFakeColabBinary(in: dir)
        let runner = VoiceLabMockRunner()
        let cli = ColabCLI(runner: runner, executablePath: colabBin)
        let job = ColabEphemeralJob(cli: cli)
        let store = AIVoiceStore(root: dir.appendingPathComponent("ai-voices", isDirectory: true))

        // 1) Design succeeds with 6s downloaded WAV
        let validDesignWAV = makeToneWAV(seconds: 6.0)
        runner.onDownload = { _, local in
            try validDesignWAV.write(to: URL(fileURLWithPath: local))
        }

        let designOut = await AIVoiceLab.design(
            name: "Colab Narrator",
            description: "Calm warm studio voice",
            accelerator: .l4,
            model: .qwen3TtsBf16,
            store: store,
            job: job
        )
        #expect(designOut.exitCode == 0)
        #expect(designOut.stdout.joined(separator: "\n").contains("VitruvianSpeaker --apply --json"))
        #expect(store.list().count == 1)
        #expect(store.list().first?.source == .designed)

        // 2) Design rejects clip that is too short (< 3 s)
        let tooShortWAV = makeToneWAV(seconds: 1.0)
        runner.onDownload = { _, local in
            try tooShortWAV.write(to: URL(fileURLWithPath: local))
        }
        let shortDesignOut = await AIVoiceLab.design(
            name: "Too Fast",
            description: "Very fast",
            accelerator: .l4,
            model: .qwen3TtsBf16,
            store: store,
            job: job
        )
        #expect(shortDesignOut.exitCode == 1)
        #expect(store.list().count == 1)

        // 3) Clone validates local clip via AIVoiceClip, uploads, verifies preview, and saves
        let inputClipURL = dir.appendingPathComponent("input_clone.wav")
        try makeToneWAV(seconds: 5.0).write(to: inputClipURL)
        runner.onDownload = { _, local in
            try makeToneWAV(seconds: 2.5).write(to: URL(fileURLWithPath: local))
        }

        let cloneOut = await AIVoiceLab.clone(
            name: "Colab Clone",
            file: inputClipURL.path,
            transcript: "This is a clear five second clip.",
            accelerator: .a100,
            model: .omniVoice,
            store: store,
            job: job
        )
        #expect(cloneOut.exitCode == 0)
        #expect(cloneOut.stdout.joined(separator: "\n").contains("VitruvianSpeaker --apply --json"))
        #expect(runner.uploadedRemotePaths.contains("/content/clone_ref.wav"))
        #expect(store.list().count == 2)
        #expect(store.list().contains { $0.name == "Colab Clone" && $0.source == .recorded })

        // Every ephemeral job stopped cleanly
        #expect(runner.commands.filter { $0.first == "stop" }.count == 3)
    }
}
