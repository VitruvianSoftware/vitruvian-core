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

#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif
import Foundation

/// Isolated `--transcribe-worker` event loop.
/// Reads framed `WorkerRequest`s on `stdin` and writes framed `WorkerResponse`s on `stdout`.
public final class TranscribeWorker {
    private var bridge: TranscribeBridge?
    private var loadedLibraryPath: String?

    public init() {}

    public func run(inputFD: Int32 = STDIN_FILENO, outputFD: Int32 = STDOUT_FILENO) -> Int32 {
        signal(SIGPIPE, SIG_IGN)
        // Duplicate stdout for binary IPC frames and redirect fd 1 -> stderr so any
        // stray printf from native C/Metal libraries can never corrupt framed responses.
        var frameOutFD = outputFD
        var duplicatedFD: Int32 = -1
        if outputFD == STDOUT_FILENO {
            let duped = LibC.dup(STDOUT_FILENO)
            if duped >= 0 {
                frameOutFD = duped
                duplicatedFD = duped
                LibC.dup2(STDERR_FILENO, STDOUT_FILENO)
            }
        }
        defer {
            if duplicatedFD >= 0 {
                LibC.close(duplicatedFD)
            }
        }

        while true {
            let req: WorkerRequest
            let pcm: [Float]
            do {
                (req, pcm) = try WorkerFraming.readFrame(WorkerRequest.self, from: inputFD)
            } catch {
                // Clean exit when parent closes pipe.
                return 0
            }

            let response = handle(req, pcm: pcm)
            do {
                try WorkerFraming.writeFrame(response, to: frameOutFD)
            } catch {
                return 1
            }

            if req.op == .shutdown {
                return 0
            }
        }
    }

    private func ensureBridge(libraryPath: String?) throws -> TranscribeBridge {
        if let bridge, libraryPath == nil || libraryPath == loadedLibraryPath {
            return bridge
        }
        guard let libraryPath, !libraryPath.isEmpty else {
            throw TranscribeBridgeError.dlopenFailed("libraryPath not provided")
        }
        let created = try TranscribeBridge(libraryURL: URL(fileURLWithPath: libraryPath))
        self.bridge = created
        self.loadedLibraryPath = libraryPath
        return created
    }

    private func handle(_ req: WorkerRequest, pcm: [Float]) -> WorkerResponse {
        do {
            switch req.op {
            case .ping:
                return WorkerResponse(id: req.id, ok: true, libraryVersion: bridge?.libraryVersion)

            case .loadModel:
                let b = try ensureBridge(libraryPath: req.libraryPath)
                guard let modelPath = req.modelPath, !modelPath.isEmpty else {
                    return WorkerResponse(id: req.id, ok: false, error: "modelPath required")
                }
                let info = try b.loadModel(at: modelPath)
                return WorkerResponse(id: req.id, ok: true, modelInfo: info, libraryVersion: b.libraryVersion)

            case .transcribeBatch:
                let b = try ensureBridge(libraryPath: req.libraryPath)
                if let modelPath = req.modelPath, !modelPath.isEmpty {
                    _ = try b.loadModel(at: modelPath)
                }
                let audio: [Float]
                if req.useVad == true, let vadPath = req.vadModelPath, !vadPath.isEmpty {
                    audio = b.filterWithVAD(pcm: pcm, vadModelPath: vadPath)
                } else {
                    audio = pcm
                }
                let text = try b.transcribeBatch(pcm: audio, language: req.language)
                return WorkerResponse(id: req.id, ok: true, text: text, modelInfo: b.currentModelInfo,
                                      libraryVersion: b.libraryVersion)

            case .streamBegin:
                let b = try ensureBridge(libraryPath: req.libraryPath)
                if let modelPath = req.modelPath, !modelPath.isEmpty {
                    _ = try b.loadModel(at: modelPath)
                }
                try b.streamBegin(language: req.language)
                return WorkerResponse(id: req.id, ok: true, modelInfo: b.currentModelInfo,
                                      libraryVersion: b.libraryVersion)

            case .streamFeed:
                let b = try ensureBridge(libraryPath: req.libraryPath)
                let text = try b.streamFeed(pcm: pcm)
                return WorkerResponse(id: req.id, ok: true, text: text)

            case .streamFinalize:
                let b = try ensureBridge(libraryPath: req.libraryPath)
                let text = try b.streamFinalize()
                return WorkerResponse(id: req.id, ok: true, text: text, modelInfo: b.currentModelInfo)

            case .streamReset:
                bridge?.streamReset()
                return WorkerResponse(id: req.id, ok: true)

            case .diarizeFile:
                let b = try ensureBridge(libraryPath: req.libraryPath)
                guard let modelPath = req.modelPath, !modelPath.isEmpty else {
                    return WorkerResponse(id: req.id, ok: false, error: "modelPath required")
                }
                guard let audioPath = req.audioPath, !audioPath.isEmpty else {
                    return WorkerResponse(id: req.id, ok: false, error: "audioPath required")
                }
                // Free the speech model first: a meeting's speech model and the diarizer together
                // would hold both in memory for nothing, since transcription is finished.
                b.unloadASR()
                let pcm = try WAVAudioLoader.load16kMonoFloat32(from: URL(fileURLWithPath: audioPath))
                let turns = try b.diarize(pcm: pcm, modelPath: modelPath)
                return WorkerResponse(id: req.id, ok: true, libraryVersion: b.libraryVersion,
                                      speakerSegments: turns)

            case .shutdown:
                bridge?.unloadASR()
                bridge?.unloadVAD()
                bridge?.unloadDiarizer()
                return WorkerResponse(id: req.id, ok: true)
            }
        } catch {
            return WorkerResponse(id: req.id, ok: false, error: error.localizedDescription)
        }
    }
}
