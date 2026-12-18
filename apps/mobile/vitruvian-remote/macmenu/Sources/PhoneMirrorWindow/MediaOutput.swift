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
import CoreMedia
import Foundation
import MirrorKit

/// Shows the phone's H.264 stream. AVSampleBufferDisplayLayer decodes with
/// VideoToolbox (in hardware) and draws each frame as soon as it arrives.
final class VideoRenderer: @unchecked Sendable {
    let layer = AVSampleBufferDisplayLayer()
    /// Asks the phone for a fresh key frame after a decode failure.
    var requestKeyFrame: () -> Void = {}

    private var format: CMVideoFormatDescription?
    private var waitingForKeyFrame = true
    private let queue = DispatchQueue(label: "mirror.video.render")

    init() {
        layer.videoGravity = .resizeAspect
        layer.backgroundColor = CGColor(gray: 0, alpha: 1)
    }

    func handle(_ event: MediaEvent) {
        queue.async { [self] in
            switch event {
            case .session:
                waitingForKeyFrame = true
            case .config(let data):
                let sets = AnnexB.parameterSets(data)
                if let f = Self.formatDescription(sps: sets.sps, pps: sets.pps) {
                    format = f
                }
                waitingForKeyFrame = true
            case let .packet(data, keyFrame):
                if waitingForKeyFrame, !keyFrame { return }
                waitingForKeyFrame = false
                guard let format, let sample = Self.sampleBuffer(AnnexB.avcc(data), format: format, keyFrame: keyFrame) else { return }
                enqueue(sample)
            }
        }
    }

    private func enqueue(_ sample: CMSampleBuffer) {
        if #available(macOS 14.0, *) {
            let renderer = layer.sampleBufferRenderer
            if renderer.status == .failed {
                renderer.flush(removingDisplayedImage: false, completionHandler: nil)
                waitingForKeyFrame = true
                requestKeyFrame()
                return
            }
            renderer.enqueue(sample)
        } else {
            if layer.status == .failed {
                layer.flush()
                waitingForKeyFrame = true
                requestKeyFrame()
                return
            }
            layer.enqueue(sample)
        }
    }

    static func formatDescription(sps: [Data], pps: [Data]) -> CMVideoFormatDescription? {
        guard let s = sps.first, let p = pps.first else { return nil }
        var format: CMVideoFormatDescription?
        let status = s.withUnsafeBytes { sRaw in
            p.withUnsafeBytes { pRaw -> OSStatus in
                let pointers = [
                    sRaw.bindMemory(to: UInt8.self).baseAddress!,
                    pRaw.bindMemory(to: UInt8.self).baseAddress!,
                ]
                let sizes = [s.count, p.count]
                return CMVideoFormatDescriptionCreateFromH264ParameterSets(
                    allocator: kCFAllocatorDefault, parameterSetCount: 2,
                    parameterSetPointers: pointers, parameterSetSizes: sizes,
                    nalUnitHeaderLength: 4, formatDescriptionOut: &format)
            }
        }
        return status == noErr ? format : nil
    }

    static func sampleBuffer(_ avcc: Data, format: CMVideoFormatDescription, keyFrame: Bool) -> CMSampleBuffer? {
        guard !avcc.isEmpty else { return nil }
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(
            allocator: kCFAllocatorDefault, memoryBlock: nil, blockLength: avcc.count,
            blockAllocator: kCFAllocatorDefault, customBlockSource: nil, offsetToData: 0,
            dataLength: avcc.count, flags: 0, blockBufferOut: &block) == noErr, let block else { return nil }
        let copied = avcc.withUnsafeBytes {
            CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: avcc.count)
        }
        guard copied == noErr else { return nil }
        var sample: CMSampleBuffer?
        var size = avcc.count
        guard CMSampleBufferCreateReady(
            allocator: kCFAllocatorDefault, dataBuffer: block, formatDescription: format,
            sampleCount: 1, sampleTimingEntryCount: 0, sampleTimingArray: nil,
            sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &sample) == noErr,
            let sample else { return nil }
        if let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true),
           CFArrayGetCount(attachments) > 0 {
            let dict = unsafeBitCast(CFArrayGetValueAtIndex(attachments, 0), to: CFMutableDictionary.self)
            CFDictionarySetValue(dict, Unmanaged.passUnretained(kCMSampleAttachmentKey_DisplayImmediately).toOpaque(),
                                 Unmanaged.passUnretained(kCFBooleanTrue).toOpaque())
            if !keyFrame {
                CFDictionarySetValue(dict, Unmanaged.passUnretained(kCMSampleAttachmentKey_NotSync).toOpaque(),
                                     Unmanaged.passUnretained(kCFBooleanTrue).toOpaque())
            }
        }
        return sample
    }
}

/// Plays the phone's sound: Opus packets decoded by AudioToolbox, queued on
/// an AVAudioEngine player, with the queue kept short so sound stays in step
/// with the picture.
final class AudioPlayer: @unchecked Sendable {
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private let output = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 48000, channels: 2, interleaved: false)!
    private var converter: AVAudioConverter?
    private var input: AVAudioFormat?
    private let queue = DispatchQueue(label: "mirror.audio.play")
    private var queued = 0
    private let queuedLock = NSLock()
    /// About 200 ms of 20 ms packets.
    private let maxQueued = 10
    private var playing = false
    /// Reports once that sound is flowing (the mirror's log).
    var onFirstSound: () -> Void = {}

    func start(codec: UInt32) {
        queue.async { [self] in
            guard codec == MirrorCodec.opus else { return }
                var asbd = AudioStreamBasicDescription(
                    mSampleRate: 48000, mFormatID: kAudioFormatOpus, mFormatFlags: 0, mBytesPerPacket: 0,
                    mFramesPerPacket: 960, mBytesPerFrame: 0, mChannelsPerFrame: 2, mBitsPerChannel: 0, mReserved: 0)
                guard let format = AVAudioFormat(streamDescription: &asbd) else { return }
                input = format
                converter = AVAudioConverter(from: format, to: output)
                engine.attach(player)
                engine.connect(player, to: engine.mainMixerNode, format: output)
                do {
                    try engine.start()
                    player.play()
                } catch {
                    converter = nil
                }
        }
    }

    func handle(_ event: MediaEvent) {
        queue.async { [self] in
            if case .packet(let data, _) = event { decode(data) }
        }
    }

    private func decode(_ data: Data) {
        guard let converter, let input, !data.isEmpty else { return }
        queuedLock.lock()
        let backlog = queued
        queuedLock.unlock()
        if backlog >= maxQueued { return }
        let packet = AVAudioCompressedBuffer(format: input, packetCapacity: 1, maximumPacketSize: data.count)
        data.withUnsafeBytes { packet.data.copyMemory(from: $0.baseAddress!, byteCount: data.count) }
        packet.byteLength = UInt32(data.count)
        packet.packetCount = 1
        packet.packetDescriptions?.pointee = AudioStreamPacketDescription(
            mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: UInt32(data.count))
        guard let pcm = AVAudioPCMBuffer(pcmFormat: output, frameCapacity: 5760) else { return }
        var given = false
        var error: NSError?
        converter.convert(to: pcm, error: &error) { _, status in
            if given {
                status.pointee = .noDataNow
                return nil
            }
            given = true
            status.pointee = .haveData
            return packet
        }
        guard error == nil, pcm.frameLength > 0 else { return }
        if !playing {
            playing = true
            onFirstSound()
        }
        queuedLock.lock(); queued += 1; queuedLock.unlock()
        player.scheduleBuffer(pcm) { [weak self] in
            guard let self else { return }
            self.queuedLock.lock(); self.queued -= 1; self.queuedLock.unlock()
        }
    }

    func stop() {
        player.stop()
        engine.stop()
    }
}
