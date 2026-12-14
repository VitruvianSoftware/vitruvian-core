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

/// Framed binary IPC protocol between the main Protocol 2 tool and `--transcribe-worker`:
/// `[4-byte big-endian jsonLen][jsonBytes][4-byte big-endian pcmByteLen][little-endian float32 pcm]`
/// Mirrors Handy's `engine_supervisor/protocol.rs`.
public enum WorkerOp: String, Codable, Sendable {
    case ping
    case loadModel
    case transcribeBatch
    case streamBegin
    case streamFeed
    case streamFinalize
    case streamReset
    case shutdown
    /// Speaker turns for a whole 16 kHz mono WAV (`audioPath`) with a diarization model (`modelPath`).
    case diarizeFile
}

/// One speaker turn from a diarization model: who spoke from `startMs` to `endMs`.
public struct WorkerSpeakerSegment: Codable, Equatable, Sendable {
    public let startMs: Int64
    public let endMs: Int64
    /// 1-based speaker number, stable within one run.
    public let speaker: Int

    public init(startMs: Int64, endMs: Int64, speaker: Int) {
        self.startMs = startMs
        self.endMs = endMs
        self.speaker = speaker
    }
}

public struct WorkerRequest: Codable, Equatable, Sendable {
    public let id: Int
    public let op: WorkerOp
    public let libraryPath: String?
    public let modelPath: String?
    public let vadModelPath: String?
    public let language: String?
    public let useVad: Bool?
    /// A WAV file the worker reads itself (`diarizeFile`), so hour-long audio never crosses the pipe.
    public let audioPath: String?

    public init(id: Int, op: WorkerOp, libraryPath: String? = nil, modelPath: String? = nil,
                vadModelPath: String? = nil, language: String? = nil, useVad: Bool? = nil,
                audioPath: String? = nil) {
        self.id = id
        self.op = op
        self.libraryPath = libraryPath
        self.modelPath = modelPath
        self.vadModelPath = vadModelPath
        self.language = language
        self.useVad = useVad
        self.audioPath = audioPath
    }
}

public struct WorkerResponse: Codable, Equatable, Sendable {
    public let id: Int
    public let ok: Bool
    public let text: String?
    public let error: String?
    public let modelInfo: LoadedModelInfo?
    public let libraryVersion: String?
    public let speakerSegments: [WorkerSpeakerSegment]?

    public init(id: Int, ok: Bool, text: String? = nil, error: String? = nil,
                modelInfo: LoadedModelInfo? = nil, libraryVersion: String? = nil,
                speakerSegments: [WorkerSpeakerSegment]? = nil) {
        self.id = id
        self.ok = ok
        self.text = text
        self.error = error
        self.modelInfo = modelInfo
        self.libraryVersion = libraryVersion
        self.speakerSegments = speakerSegments
    }
}

public enum WorkerFrameError: Error, LocalizedError, Equatable, Sendable {
    case eof
    case frameTooLarge(Int)
    case writeFailed

    public var errorDescription: String? {
        switch self {
        case .eof: return "Worker pipe closed unexpectedly"
        case .frameTooLarge(let n): return "Worker IPC frame exceeds limit (\(n) bytes)"
        case .writeFailed: return "Failed to write worker IPC frame"
        }
    }
}

public enum WorkerFraming {
    /// Max 128 MB PCM frame (~33 minutes of 16 kHz mono f32).
    public static let maxPayloadBytes = 128 * 1_048_576
    public static let maxJSONBytes = 4 * 1_048_576

    public static func encodeFrame<T: Encodable>(_ header: T, pcm: [Float] = []) throws -> Data {
        let jsonData = try JSONEncoder().encode(header)
        let pcmByteCount = pcm.count * MemoryLayout<Float>.size
        var out = Data(capacity: 8 + jsonData.count + pcmByteCount)
        appendUInt32BE(&out, UInt32(jsonData.count))
        out.append(jsonData)
        appendUInt32BE(&out, UInt32(pcmByteCount))
        if !pcm.isEmpty {
            pcm.withUnsafeBytes { raw in
                // macOS arm64 and x86_64 are little-endian; copy f32 directly.
                out.append(contentsOf: raw)
            }
        }
        return out
    }

    public static func writeFrame<T: Encodable>(_ header: T, pcm: [Float] = [], to fd: Int32) throws {
        let data = try encodeFrame(header, pcm: pcm)
        try writeAll(data, to: fd)
    }

    public static func readFrame<T: Decodable>(_ type: T.Type, from fd: Int32) throws -> (T, [Float]) {
        let jsonLenBytes = try readExact(4, from: fd)
        let jsonLen = Int(readUInt32BE(jsonLenBytes))
        guard jsonLen > 0, jsonLen <= maxJSONBytes else {
            throw WorkerFrameError.frameTooLarge(jsonLen)
        }
        let jsonData = try readExact(jsonLen, from: fd)
        let header = try JSONDecoder().decode(T.self, from: jsonData)

        let pcmLenBytes = try readExact(4, from: fd)
        let pcmByteLen = Int(readUInt32BE(pcmLenBytes))
        guard pcmByteLen >= 0, pcmByteLen <= maxPayloadBytes, pcmByteLen % 4 == 0 else {
            throw WorkerFrameError.frameTooLarge(pcmByteLen)
        }
        var pcm: [Float] = []
        if pcmByteLen > 0 {
            let pcmData = try readExact(pcmByteLen, from: fd)
            let count = pcmByteLen / 4
            pcm = [Float](repeating: 0, count: count)
            _ = pcm.withUnsafeMutableBytes { dst in
                pcmData.copyBytes(to: dst)
            }
        }
        return (header, pcm)
    }

    private static func appendUInt32BE(_ data: inout Data, _ value: UInt32) {
        var be = value.bigEndian
        withUnsafeBytes(of: &be) { data.append(contentsOf: $0) }
    }

    private static func readUInt32BE(_ data: Data) -> UInt32 {
        (UInt32(data[0]) << 24) | (UInt32(data[1]) << 16) | (UInt32(data[2]) << 8) | UInt32(data[3])
    }

    private static func writeAll(_ data: Data, to fd: Int32) throws {
        try data.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return }
            var written = 0
            while written < data.count {
                let n = LibC.write(fd, base.advanced(by: written), data.count - written)
                if n > 0 {
                    written += n
                } else if n < 0 && errno == EINTR {
                    continue
                } else {
                    throw WorkerFrameError.writeFailed
                }
            }
        }
    }

    private static func readExact(_ count: Int, from fd: Int32) throws -> Data {
        var data = Data(count: count)
        try data.withUnsafeMutableBytes { raw in
            guard let base = raw.baseAddress else { return }
            var got = 0
            while got < count {
                let n = LibC.read(fd, base.advanced(by: got), count - got)
                if n > 0 {
                    got += n
                } else if n == 0 {
                    throw WorkerFrameError.eof
                } else if errno == EINTR {
                    continue
                } else {
                    throw WorkerFrameError.eof
                }
            }
        }
        return data
    }
}

/// The C library's descriptor calls under a name of their own, so that a type with its own
/// `read`, `write` or `close` still reaches them: Darwin's on macOS, Glibc's on Linux.
enum LibC {
    static func read(_ fd: Int32, _ buffer: UnsafeMutableRawPointer, _ count: Int) -> Int {
        #if canImport(Darwin)
        Darwin.read(fd, buffer, count)
        #else
        Glibc.read(fd, buffer, count)
        #endif
    }

    static func write(_ fd: Int32, _ buffer: UnsafeRawPointer, _ count: Int) -> Int {
        #if canImport(Darwin)
        Darwin.write(fd, buffer, count)
        #else
        Glibc.write(fd, buffer, count)
        #endif
    }

    static func dup(_ fd: Int32) -> Int32 {
        #if canImport(Darwin)
        Darwin.dup(fd)
        #else
        Glibc.dup(fd)
        #endif
    }

    @discardableResult
    static func dup2(_ fd: Int32, _ fd2: Int32) -> Int32 {
        #if canImport(Darwin)
        Darwin.dup2(fd, fd2)
        #else
        Glibc.dup2(fd, fd2)
        #endif
    }

    @discardableResult
    static func close(_ fd: Int32) -> Int32 {
        #if canImport(Darwin)
        Darwin.close(fd)
        #else
        Glibc.close(fd)
        #endif
    }
}
