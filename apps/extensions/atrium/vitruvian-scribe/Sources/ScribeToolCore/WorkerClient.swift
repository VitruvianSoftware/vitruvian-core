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

public enum WorkerClientError: Error, LocalizedError, Equatable, Sendable {
    case workerLaunchFailed(String)
    case workerCrashed(String)
    case remoteError(String)

    public var errorDescription: String? {
        switch self {
        case .workerLaunchFailed(let msg): return "Failed to start transcription worker: \(msg)"
        case .workerCrashed(let msg): return "Transcription worker exited unexpectedly: \(msg)"
        case .remoteError(let msg): return msg
        }
    }
}

/// Abstract transcription backend so `ScribeTool` can run with a fake engine in unit tests
/// and a process-isolated `--transcribe-worker` child in production.
public protocol TranscriptionEngine: Sendable {
    func ensureRuntime(onProgress: @escaping @Sendable (Double) -> Void) throws -> URL
    func loadModel(modelPath: String) throws -> LoadedModelInfo
    func transcribeBatch(modelPath: String, pcm: [Float], language: String?, useVad: Bool,
                         vadModelPath: String?) throws -> String
    func streamBegin(modelPath: String, language: String?) throws -> LoadedModelInfo
    func streamFeed(pcm: [Float]) throws -> String
    func streamFinalize() throws -> String
    func streamReset()
    func shutdown()
    /// Speaker turns for a 16 kHz mono WAV. Engines without diarization throw.
    func diarize(modelPath: String, audioPath: String) throws -> [WorkerSpeakerSegment]
}

extension TranscriptionEngine {
    public func diarize(modelPath: String, audioPath: String) throws -> [WorkerSpeakerSegment] {
        throw WorkerClientError.remoteError("This transcription engine cannot identify speakers")
    }
}

/// Supervises a dedicated `bin/tool --transcribe-worker` subprocess over framed pipes.
/// If the native inference worker crashes, the supervisor tears down the dead child and
/// respawns cleanly on the next dictation without crashing the Atrium Protocol 2 tool.
public final class WorkerClient: TranscriptionEngine, @unchecked Sendable {
    private let provisioner: RuntimeProvisioner
    private let executableURL: URL
    private let lock = NSLock()

    private var process: Process?
    private var stdinPipe: Pipe?
    private var stdoutPipe: Pipe?
    private var nextID = 0
    private var cachedLibraryPath: String?

    public init(provisioner: RuntimeProvisioner, executableURL: URL? = nil) {
        self.provisioner = provisioner
        self.executableURL = (executableURL ?? URL(fileURLWithPath: CommandLine.arguments[0]))
            .resolvingSymlinksInPath()
    }

    deinit {
        shutdown()
    }

    public func ensureRuntime(onProgress: @escaping @Sendable (Double) -> Void) throws -> URL {
        let libURL = try provisioner.ensureLibrary(onProgress: onProgress)
        lock.withLock { cachedLibraryPath = libURL.path }
        return libURL
    }

    public func loadModel(modelPath: String) throws -> LoadedModelInfo {
        let libPath = try resolveLibraryPath()
        let resp = try send(WorkerRequest(id: 0, op: .loadModel, libraryPath: libPath, modelPath: modelPath))
        guard let info = resp.modelInfo else {
            throw WorkerClientError.remoteError("Worker did not return model info")
        }
        return info
    }

    public func transcribeBatch(modelPath: String, pcm: [Float], language: String?, useVad: Bool,
                                vadModelPath: String?) throws -> String {
        let libPath = try resolveLibraryPath()
        let resp = try send(
            WorkerRequest(
                id: 0,
                op: .transcribeBatch,
                libraryPath: libPath,
                modelPath: modelPath,
                vadModelPath: vadModelPath,
                language: language,
                useVad: useVad
            ),
            pcm: pcm
        )
        return resp.text ?? ""
    }

    public func streamBegin(modelPath: String, language: String?) throws -> LoadedModelInfo {
        let libPath = try resolveLibraryPath()
        let resp = try send(
            WorkerRequest(id: 0, op: .streamBegin, libraryPath: libPath, modelPath: modelPath, language: language)
        )
        guard let info = resp.modelInfo else {
            throw WorkerClientError.remoteError("Worker did not return model info for stream")
        }
        return info
    }

    public func streamFeed(pcm: [Float]) throws -> String {
        let resp = try send(WorkerRequest(id: 0, op: .streamFeed), pcm: pcm)
        return resp.text ?? ""
    }

    public func streamFinalize() throws -> String {
        let resp = try send(WorkerRequest(id: 0, op: .streamFinalize))
        return resp.text ?? ""
    }

    public func streamReset() {
        _ = try? send(WorkerRequest(id: 0, op: .streamReset))
    }

    public func diarize(modelPath: String, audioPath: String) throws -> [WorkerSpeakerSegment] {
        let libPath = try resolveLibraryPath()
        let resp = try send(
            WorkerRequest(id: 0, op: .diarizeFile, libraryPath: libPath, modelPath: modelPath,
                          audioPath: audioPath)
        )
        return resp.speakerSegments ?? []
    }

    public func shutdown() {
        lock.withLock {
            if let proc = process, proc.isRunning {
                if let inPipe = stdinPipe {
                    _ = try? WorkerFraming.writeFrame(WorkerRequest(id: 0, op: .shutdown),
                                                      to: inPipe.fileHandleForWriting.fileDescriptor)
                }
                proc.terminate()
                proc.waitUntilExit()
            }
            cleanupUnlocked()
        }
    }

    private func resolveLibraryPath() throws -> String {
        if let cached = lock.withLock({ cachedLibraryPath }) {
            return cached
        }
        let lib = try provisioner.ensureLibrary()
        lock.withLock { cachedLibraryPath = lib.path }
        return lib.path
    }

    private func send(_ template: WorkerRequest, pcm: [Float] = []) throws -> WorkerResponse {
        try lock.withLock {
            try ensureRunningUnlocked()
            nextID += 1
            let req = WorkerRequest(
                id: nextID,
                op: template.op,
                libraryPath: template.libraryPath,
                modelPath: template.modelPath,
                vadModelPath: template.vadModelPath,
                language: template.language,
                useVad: template.useVad,
                audioPath: template.audioPath
            )
            guard let inFD = stdinPipe?.fileHandleForWriting.fileDescriptor,
                  let outFD = stdoutPipe?.fileHandleForReading.fileDescriptor else {
                throw WorkerClientError.workerCrashed("Worker pipes unavailable")
            }
            do {
                try WorkerFraming.writeFrame(req, pcm: pcm, to: inFD)
                let (resp, _) = try WorkerFraming.readFrame(WorkerResponse.self, from: outFD)
                if !resp.ok {
                    throw WorkerClientError.remoteError(resp.error ?? "Unknown worker error")
                }
                return resp
            } catch let err as WorkerClientError {
                throw err
            } catch {
                let statusInfo = process.map { $0.isRunning ? "running" : "exit \($0.terminationStatus)" } ?? "stopped"
                cleanupUnlocked()
                throw WorkerClientError.workerCrashed("\(error.localizedDescription) (\(statusInfo))")
            }
        }
    }

    private func ensureRunningUnlocked() throws {
        if let proc = process, proc.isRunning { return }
        cleanupUnlocked()

        let proc = Process()
        proc.executableURL = executableURL
        proc.arguments = ["--transcribe-worker"]
        let inPipe = Pipe()
        let outPipe = Pipe()
        proc.standardInput = inPipe
        proc.standardOutput = outPipe
        // Inherit stderr so worker diagnostics appear in Atrium's tool log without corrupting stdout frames.
        proc.standardError = FileHandle.standardError

        do {
            try proc.run()
        } catch {
            throw WorkerClientError.workerLaunchFailed(error.localizedDescription)
        }
        self.process = proc
        self.stdinPipe = inPipe
        self.stdoutPipe = outPipe
    }

    private func cleanupUnlocked() {
        if let proc = process, proc.isRunning {
            proc.terminate()
        }
        try? stdinPipe?.fileHandleForWriting.close()
        try? stdoutPipe?.fileHandleForReading.close()
        process = nil
        stdinPipe = nil
        stdoutPipe = nil
    }
}
