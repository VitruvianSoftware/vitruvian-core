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

import AVFoundation
import Foundation

// Reference clips for saved AI voices: whatever audio file a person gives,
// read with AVFoundation, made 24 kHz mono 16-bit WAV (what Qwen3-TTS
// reads), and refused under 3 seconds, which is too little speech to copy a
// voice from, or over 20 seconds: the voice is copied from the whole clip
// and its transcript, so a clip cut down to 20 seconds with the transcript
// of all of it would give the model words that are not in the audio.

public enum AIVoiceClip {
    public static let minimumSeconds: Double = 3
    public static let maximumSeconds: Double = 20

    /// How many seconds of a clip `seconds` long are kept: all of it. Throws
    /// for a clip too short to use, and for one too long, which is refused
    /// rather than cut (the transcript would no longer match it).
    public static func keptSeconds(of seconds: Double) throws -> Double {
        guard seconds.isFinite, seconds >= minimumSeconds else { throw AIVoiceError.clipTooShort(max(0, seconds)) }
        guard seconds <= maximumSeconds + 0.001 else { throw AIVoiceError.clipTooLong(seconds) }
        return min(seconds, maximumSeconds)
    }

    /// The audio file at `url` as a reference clip: 24 kHz mono 16-bit
    /// WAV. Throws when it does not read or is too short or too long.
    public static func referenceWAV(from url: URL) throws -> Data {
        let file: AVAudioFile
        do {
            file = try AVAudioFile(forReading: url)
        } catch {
            throw AIVoiceError.clipUnreadable(error.localizedDescription)
        }
        let input = file.processingFormat
        let seconds = Double(file.length) / input.sampleRate
        let kept = try keptSeconds(of: seconds)
        let inputFrames = AVAudioFrameCount(min(Double(file.length), (kept * input.sampleRate).rounded()))
        guard let source = AVAudioPCMBuffer(pcmFormat: input, frameCapacity: inputFrames) else {
            throw AIVoiceError.clipUnreadable("no memory for the audio")
        }
        do {
            try file.read(into: source, frameCount: inputFrames)
        } catch {
            throw AIVoiceError.clipUnreadable(error.localizedDescription)
        }
        let samples = try resample(source, seconds: kept)
        return wav(int16: samples)
    }

    /// `buffer` as 24 kHz mono 16-bit samples, at most `seconds` long.
    static func resample(_ buffer: AVAudioPCMBuffer, seconds: Double) throws -> [Int16] {
        guard let output = AVAudioFormat(
            commonFormat: .pcmFormatInt16, sampleRate: Double(AIVoiceAudio.sampleRate),
            channels: AVAudioChannelCount(AIVoiceAudio.channels), interleaved: true),
              let converter = AVAudioConverter(from: buffer.format, to: output) else {
            throw AIVoiceError.clipUnreadable("this audio format cannot be converted")
        }
        // Stereo and more is mixed down to one channel, not just its left.
        if buffer.format.channelCount > 1 { converter.downmix = true }
        let capacity = AVAudioFrameCount((seconds * Double(AIVoiceAudio.sampleRate)).rounded(.up)) + 1024
        guard let converted = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: capacity) else {
            throw AIVoiceError.clipUnreadable("no memory for the audio")
        }
        var fed = false
        var conversionError: NSError?
        let status = converter.convert(to: converted, error: &conversionError) { _, inputStatus in
            if fed {
                inputStatus.pointee = .endOfStream
                return nil
            }
            fed = true
            inputStatus.pointee = .haveData
            return buffer
        }
        if status == .error {
            throw AIVoiceError.clipUnreadable(conversionError?.localizedDescription ?? "conversion failed")
        }
        guard let channel = converted.int16ChannelData else { throw AIVoiceError.clipUnreadable("no samples") }
        let limit = Int((seconds * Double(AIVoiceAudio.sampleRate)).rounded())
        let count = min(Int(converted.frameLength), limit)
        return Array(UnsafeBufferPointer(start: channel[0], count: count))
    }

    /// 16-bit mono samples at 24 kHz under a WAV header.
    public static func wav(int16 samples: [Int16]) -> Data {
        var pcm = Data(capacity: samples.count * 2)
        for sample in samples {
            withUnsafeBytes(of: sample.littleEndian) { pcm.append(contentsOf: $0) }
        }
        return GeminiSpeaker.wavHeader(pcmBytes: pcm.count, sampleRate: AIVoiceAudio.sampleRate) + pcm
    }

    /// Seconds of audio in a WAV, through `GeminiSpeaker`'s reader.
    public static func duration(ofWAV wav: Data) -> Double? {
        GeminiSpeaker.duration(ofWAV: wav)
    }
}
