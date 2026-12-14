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

#if canImport(AVFoundation)
@preconcurrency import AVFoundation
#endif
import Foundation

/// Writes one meeting track as a 16 kHz mono 16-bit WAV while it records. The header's sizes
/// are rewritten every few seconds, so a crash leaves a file that still opens.
public final class WAVTrackWriter: @unchecked Sendable {
    public static let sampleRate: UInt32 = 16_000

    public let url: URL
    private let lock = NSLock()
    private var handle: FileHandle?
    private var samplesWritten: Int64 = 0
    private var samplesAtLastHeader: Int64 = 0

    public init(url: URL) throws {
        self.url = url
        let fm = FileManager.default
        try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard fm.createFile(atPath: url.path, contents: Self.header(dataBytes: 0),
                            attributes: [.posixPermissions: 0o600]) else {
            throw CocoaError(.fileWriteUnknown, userInfo: [NSFilePathErrorKey: url.path])
        }
        handle = try FileHandle(forWritingTo: url)
        try handle?.seekToEnd()
    }

    deinit {
        _ = try? finishUnlocked()
    }

    public var sampleCount: Int64 { lock.withLock { samplesWritten } }

    public func append(_ samples: [Float]) {
        guard !samples.isEmpty else { return }
        var data = Data(count: samples.count * 2)
        data.withUnsafeMutableBytes { raw in
            let out = raw.bindMemory(to: Int16.self)
            for (i, sample) in samples.enumerated() {
                let clamped = max(-1, min(1, sample.isFinite ? sample : 0))
                out[i] = Int16(clamped * 32_767).littleEndian
            }
        }
        lock.withLock {
            guard let handle else { return }
            do {
                try handle.write(contentsOf: data)
                samplesWritten += Int64(samples.count)
                if samplesWritten - samplesAtLastHeader >= Int64(Self.sampleRate) * 5 {
                    try writeSizes(handle)
                    samplesAtLastHeader = samplesWritten
                }
            } catch {
                // A full disk ends this track's audio; the transcript keeps going.
                try? handle.close()
                self.handle = nil
            }
        }
    }

    /// Fixes the header and closes the file. Answers the number of samples written.
    @discardableResult
    public func finish() throws -> Int64 {
        try lock.withLock { try finishUnlocked() }
    }

    private func finishUnlocked() throws -> Int64 {
        guard let handle else { return samplesWritten }
        self.handle = nil
        try writeSizes(handle)
        try handle.close()
        return samplesWritten
    }

    private func writeSizes(_ handle: FileHandle) throws {
        let dataBytes = UInt32(clamping: samplesWritten * 2)
        let end = try handle.offset()
        try handle.seek(toOffset: 4)
        try handle.write(contentsOf: Self.le32(36 &+ dataBytes))
        try handle.seek(toOffset: 40)
        try handle.write(contentsOf: Self.le32(dataBytes))
        try handle.seek(toOffset: end)
    }

    /// Up to `count` samples from `start` of a track this writer is still writing: the
    /// samples sit right after the 44-byte header, whatever sizes the header says so far.
    public static func readSamples(from url: URL, start: Int64, count: Int64) throws -> [Float] {
        guard count > 0, start >= 0 else { return [] }
        let handle = try FileHandle(forReadingFrom: url)
        defer { try? handle.close() }
        try handle.seek(toOffset: UInt64(44 + start * 2))
        let data = try handle.read(upToCount: Int(count * 2)) ?? Data()
        let samples = data.count / 2
        return data.withUnsafeBytes { raw in
            (0..<samples).map { i in
                Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32_767
            }
        }
    }

    static func header(dataBytes: UInt32) -> Data {
        var d = Data()
        d.append(contentsOf: Array("RIFF".utf8))
        d.append(le32(36 &+ dataBytes))
        d.append(contentsOf: Array("WAVEfmt ".utf8))
        d.append(le32(16))
        d.append(le16(1))
        d.append(le16(1))
        d.append(le32(sampleRate))
        d.append(le32(sampleRate * 2))
        d.append(le16(2))
        d.append(le16(16))
        d.append(contentsOf: Array("data".utf8))
        d.append(le32(dataBytes))
        return d
    }

    private static func le32(_ v: UInt32) -> Data {
        withUnsafeBytes(of: v.littleEndian) { Data($0) }
    }

    private static func le16(_ v: UInt16) -> Data {
        withUnsafeBytes(of: v.littleEndian) { Data($0) }
    }
}

/// Shrinking and reading back meeting audio.
public enum MeetingAudioFiles {
    /// Writes `wav` as AAC (`.m4a`, about 11 MB an hour) beside it, removes the WAV, and
    /// answers the new file.
    public static func compress(_ wav: URL) throws -> URL {
        let out = wav.deletingPathExtension().appendingPathExtension("m4a")
        try? FileManager.default.removeItem(at: out)
        try encodeAAC(from: wav, to: out)
        let attributes = try FileManager.default.attributesOfItem(atPath: out.path)
        guard let size = attributes[.size] as? NSNumber, size.int64Value > 0 else {
            throw CocoaError(.fileWriteUnknown, userInfo: [NSFilePathErrorKey: out.path])
        }
        try FileManager.default.removeItem(at: wav)
        return out
    }

    #if canImport(AVFoundation)
    /// Kept in its own function so the output file is closed (released) before it is checked.
    private static func encodeAAC(from wav: URL, to out: URL) throws {
        let input = try AVAudioFile(forReading: wav)
        let format = input.processingFormat
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: format.sampleRate,
            AVNumberOfChannelsKey: format.channelCount,
        ]
        let output = try AVAudioFile(forWriting: out, settings: settings, commonFormat: format.commonFormat,
                                     interleaved: format.isInterleaved)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 16_000 * 10) else { return }
        while input.framePosition < input.length {
            try input.read(into: buffer)
            if buffer.frameLength == 0 { break }
            try output.write(from: buffer)
        }
    }

    /// A 16 kHz mono 16-bit WAV of `url` for the speaker model: the file itself when it is a
    /// WAV, or a temporary copy decoded from `.m4a` (`isTemporary`).
    public static func wavForAnalysis(_ url: URL) throws -> (url: URL, isTemporary: Bool) {
        if url.pathExtension.lowercased() == "wav" { return (url, false) }
        let temp = FileManager.default.temporaryDirectory
            .appendingPathComponent("scribe-\(UUID().uuidString).wav")
        let input = try AVAudioFile(forReading: url)
        guard let target = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1,
                                         interleaved: false),
              let converter = AVAudioConverter(from: input.processingFormat, to: target),
              let inBuffer = AVAudioPCMBuffer(pcmFormat: input.processingFormat, frameCapacity: 16_000 * 4) else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [NSFilePathErrorKey: url.path])
        }
        let writer = try WAVTrackWriter(url: temp)
        while input.framePosition < input.length {
            try input.read(into: inBuffer)
            if inBuffer.frameLength == 0 { break }
            let ratio = target.sampleRate / input.processingFormat.sampleRate
            guard let outBuffer = AVAudioPCMBuffer(
                pcmFormat: target, frameCapacity: AVAudioFrameCount(Double(inBuffer.frameLength) * ratio + 64)
            ) else { break }
            let consumed = LockedBox<Bool>(false)
            var error: NSError?
            _ = converter.convert(to: outBuffer, error: &error) { _, status in
                if consumed.get() {
                    status.pointee = .noDataNow
                    return nil
                }
                consumed.set(true)
                status.pointee = .haveData
                return inBuffer
            }
            if let error { throw error }
            if let channel = outBuffer.floatChannelData?[0], outBuffer.frameLength > 0 {
                writer.append(Array(UnsafeBufferPointer(start: channel, count: Int(outBuffer.frameLength))))
            }
        }
        try writer.finish()
        return (temp, true)
    }
    #else
    private static func encodeAAC(from wav: URL, to out: URL) throws {
        throw CocoaError(.featureUnsupported)
    }

    public static func wavForAnalysis(_ url: URL) throws -> (url: URL, isTemporary: Bool) {
        if url.pathExtension.lowercased() == "wav" { return (url, false) }
        throw CocoaError(.featureUnsupported)
    }
    #endif
}
