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

#if canImport(CoreAudio)
@preconcurrency import AVFoundation
import CoreAudio
import CScribeAudioTap
#endif
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif
import Foundation

public enum SystemAudioCaptureError: Error, LocalizedError, Equatable {
    case unsupportedOS
    case alreadyRunning
    case tapFailed(String)

    public var errorDescription: String? {
        switch self {
        case .unsupportedOS: return "Recording call audio needs macOS 14.4 or later"
        case .alreadyRunning: return "Call audio is already being recorded"
        case .tapFailed(let why): return "Could not record the Mac's audio: \(why)"
        }
    }
}

/// Whether macOS lets Atrium (and the tools it runs) record other apps' audio.
public enum SystemAudioPermission: String, Equatable, Sendable {
    case granted
    case denied
    case unknown

    public static let settingsURL =
        "x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture"

    /// Asks TCC without prompting. TCC's preflight is private, so it is looked up at run time;
    /// without it the answer is `.unknown` and the meeting just tries.
    public static func current() -> SystemAudioPermission {
        #if canImport(Darwin)
        typealias Preflight = @convention(c) (CFString, CFDictionary?) -> Int32
        guard let handle = dlopen("/System/Library/PrivateFrameworks/TCC.framework/TCC", RTLD_LAZY) else {
            return .unknown
        }
        defer { dlclose(handle) }
        guard let symbol = dlsym(handle, "TCCAccessPreflight") else { return .unknown }
        let preflight = unsafeBitCast(symbol, to: Preflight.self)
        switch preflight("kTCCServiceAudioCapture" as CFString, nil) {
        case 0: return .granted
        case 1: return .denied
        default: return .unknown
        }
        #else
        return .unknown
        #endif
    }
}

/// Records what the Mac plays (the far side of a call) as 16 kHz mono chunks.
public protocol SystemAudioCapturing: AnyObject, Sendable {
    /// macOS 14.4 or later: earlier Sonoma lacks the tap API this needs.
    var isSupported: Bool { get }
    /// Whether any sample so far was more than digital silence.
    var heardSound: Bool { get }
    func start(onSamples: @escaping @Sendable ([Float]) -> Void) throws
    func stop()
}

#if canImport(CoreAudio)
/// A private, mono Core Audio process tap of every process except Scribe and Atrium (whose
/// volume mixer re-renders other apps' sound), read through a private aggregate device
/// clocked by the default output, and rebuilt when the default output changes.
///
/// Audio arrives on `ioQueue`. Starting, stopping and rebuilding happen on `controlQueue`,
/// never on `ioQueue`, so starting a device never waits on its own callbacks. What both
/// share is behind `stateLock`.
public final class ProcessTapAudioCapture: SystemAudioCapturing, @unchecked Sendable {
    public static let targetSampleRate: Double = 16_000

    private let ioQueue = DispatchQueue(label: "dev.vitruvian.scribe.systemaudio.io", qos: .userInteractive)
    private let controlQueue = DispatchQueue(label: "dev.vitruvian.scribe.systemaudio.control", qos: .userInitiated)
    private static let teardownQueue = DispatchQueue(label: "dev.vitruvian.scribe.systemaudio.teardown", qos: .utility)

    /// One aggregate device and how to read it. Its converter is only used on `ioQueue`.
    private final class Pipeline: @unchecked Sendable {
        let aggregate: AudioObjectID
        let proc: AudioDeviceIOProcID
        let outputUID: String
        let converter: AVAudioConverter
        let source: AVAudioFormat
        let target: AVAudioFormat
        let channels: Int
        let nonInterleaved: Bool

        init(aggregate: AudioObjectID, proc: AudioDeviceIOProcID, outputUID: String, converter: AVAudioConverter,
             source: AVAudioFormat, target: AVAudioFormat, channels: Int, nonInterleaved: Bool) {
            self.aggregate = aggregate
            self.proc = proc
            self.outputUID = outputUID
            self.converter = converter
            self.source = source
            self.target = target
            self.channels = channels
            self.nonInterleaved = nonInterleaved
        }
    }

    // Behind `stateLock`.
    private let stateLock = NSLock()
    private var pipeline: Pipeline?
    private var running = false
    private var onSamples: (@Sendable ([Float]) -> Void)?
    private var sawSound = false

    // Only on `controlQueue` (or the caller of start/stop, which runs there).
    private var tapID = AudioObjectID(kAudioObjectUnknown)
    private var tapUUID = ""
    private var tapFormat = AudioStreamBasicDescription()
    private var outputListener: AudioObjectPropertyListenerBlock?

    public init() {}

    public var isSupported: Bool {
        if #available(macOS 14.4, *) { return true }
        return false
    }

    public var heardSound: Bool { stateLock.withLock { sawSound } }

    public func start(onSamples: @escaping @Sendable ([Float]) -> Void) throws {
        guard #available(macOS 14.4, *) else { throw SystemAudioCaptureError.unsupportedOS }
        try controlQueue.sync {
            let alreadyRunning = stateLock.withLock { running }
            guard !alreadyRunning else { throw SystemAudioCaptureError.alreadyRunning }
            stateLock.withLock {
                self.onSamples = onSamples
                sawSound = false
                running = true
            }
            do {
                try createTap()
                try buildPipeline()
            } catch {
                stateLock.withLock {
                    running = false
                    self.onSamples = nil
                }
                destroyTap()
                throw error
            }
            watchDefaultOutput()
        }
    }

    public func stop() {
        controlQueue.sync {
            let wasRunning: Bool = stateLock.withLock {
                let was = running
                running = false
                onSamples = nil
                return was
            }
            guard wasRunning else { return }
            unwatchDefaultOutput()
            teardownPipeline()
            destroyTap()
        }
    }

    // MARK: Tap

    @available(macOS 14.4, *)
    private func createTap() throws {
        // Scribe never plays anything; Atrium's mixer re-renders apps it adjusts, which
        // would otherwise reach the recording twice.
        let excluded = [getpid(), getppid()]
            .filter { $0 > 1 }
            .compactMap(Self.processObject(pid:))
            .map { NSNumber(value: $0) }
        var tap = AudioObjectID(kAudioObjectUnknown)
        guard let uuid = scribeCreateMonoGlobalTap(excluding: excluded, name: "Vitruvian Scribe meeting", tapID: &tap)
        else {
            throw SystemAudioCaptureError.tapFailed("Core Audio refused the process tap")
        }
        tapID = tap
        tapUUID = uuid
        var format = AudioStreamBasicDescription()
        if Self.read(tap, kAudioTapPropertyFormat, into: &format), format.mChannelsPerFrame > 0 {
            tapFormat = format
        } else {
            tapFormat = AudioStreamBasicDescription(
                mSampleRate: 48_000, mFormatID: kAudioFormatLinearPCM,
                mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                mBytesPerPacket: 4, mFramesPerPacket: 1, mBytesPerFrame: 4, mChannelsPerFrame: 1,
                mBitsPerChannel: 32, mReserved: 0)
        }
        guard tapFormat.mFormatFlags & kAudioFormatFlagIsFloat != 0, tapFormat.mBitsPerChannel == 32 else {
            destroyTap()
            throw SystemAudioCaptureError.tapFailed("the tap's audio is not 32-bit float")
        }
    }

    private func destroyTap() {
        let id = tapID
        tapID = AudioObjectID(kAudioObjectUnknown)
        tapUUID = ""
        guard id != AudioObjectID(kAudioObjectUnknown) else { return }
        if #available(macOS 14.4, *) {
            Self.teardownQueue.async { scribeDestroyTap(id) }
        }
    }

    // MARK: Aggregate device and IOProc

    /// The device is the clock only, not a sub-device: a USB output added as one stops
    /// delivering to the IOProc (what Hex found).
    private func buildPipeline() throws {
        guard let output = Self.defaultOutputUID() else {
            throw SystemAudioCaptureError.tapFailed("there is no audio output device")
        }
        let description: [String: Any] = [
            kAudioAggregateDeviceNameKey: "Vitruvian Scribe Meeting",
            kAudioAggregateDeviceUIDKey: "dev.vitruvian.scribe.meeting-tap.\(getpid()).\(UUID().uuidString)",
            kAudioAggregateDeviceIsPrivateKey: true,
            kAudioAggregateDeviceTapAutoStartKey: true,
            kAudioAggregateDeviceMainSubDeviceKey: output,
            kAudioAggregateDeviceClockDeviceKey: output,
            kAudioAggregateDeviceTapListKey: [[
                kAudioSubTapUIDKey: tapUUID,
                kAudioSubTapDriftCompensationKey: true,
            ]],
        ]
        var aggregate = AudioObjectID(kAudioObjectUnknown)
        let created = AudioHardwareCreateAggregateDevice(description as CFDictionary, &aggregate)
        guard created == noErr, aggregate != AudioObjectID(kAudioObjectUnknown) else {
            throw SystemAudioCaptureError.tapFailed("could not create the aggregate device (OSStatus \(created))")
        }

        var rate = Float64(0)
        if !Self.read(aggregate, kAudioDevicePropertyNominalSampleRate, into: &rate) || rate <= 0 {
            rate = tapFormat.mSampleRate > 0 ? tapFormat.mSampleRate : 48_000
        }
        guard let source = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: rate, channels: 1,
                                         interleaved: false),
              let target = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: Self.targetSampleRate,
                                         channels: 1, interleaved: false),
              let converter = AVAudioConverter(from: source, to: target) else {
            Self.destroyAggregate(aggregate, ioProc: nil)
            throw SystemAudioCaptureError.tapFailed("could not convert \(Int(rate)) Hz audio")
        }

        var proc: AudioDeviceIOProcID?
        let status = AudioDeviceCreateIOProcIDWithBlock(&proc, aggregate, ioQueue) { [weak self] _, input, _, _, _ in
            self?.receive(input)
        }
        guard status == noErr, let proc else {
            Self.destroyAggregate(aggregate, ioProc: nil)
            throw SystemAudioCaptureError.tapFailed("could not read the aggregate device (OSStatus \(status))")
        }
        let built = Pipeline(aggregate: aggregate, proc: proc, outputUID: output, converter: converter,
                             source: source, target: target, channels: max(1, Int(tapFormat.mChannelsPerFrame)),
                             nonInterleaved: tapFormat.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0)
        stateLock.withLock { pipeline = built }
        let started = AudioDeviceStart(aggregate, proc)
        guard started == noErr else {
            stateLock.withLock { pipeline = nil }
            Self.destroyAggregate(aggregate, ioProc: proc)
            throw SystemAudioCaptureError.tapFailed("could not start the aggregate device (OSStatus \(started))")
        }
    }

    private func teardownPipeline() {
        let previous: Pipeline? = stateLock.withLock {
            let current = pipeline
            pipeline = nil
            return current
        }
        guard let old = previous else { return }
        AudioDeviceStop(old.aggregate, old.proc)
        Self.destroyAggregate(old.aggregate, ioProc: old.proc)
    }

    /// Destroying a device can stall inside a broken audio path, so it never blocks a caller.
    private static func destroyAggregate(_ aggregate: AudioObjectID, ioProc: AudioDeviceIOProcID?) {
        let proc = UncheckedIOProc(value: ioProc)
        teardownQueue.async {
            if let ioProc = proc.value { AudioDeviceDestroyIOProcID(aggregate, ioProc) }
            AudioHardwareDestroyAggregateDevice(aggregate)
        }
    }

    /// On `ioQueue`: averages the tap's channels to mono, converts to 16 kHz and hands it on.
    private func receive(_ input: UnsafePointer<AudioBufferList>) {
        let (current, deliver): (Pipeline?, (@Sendable ([Float]) -> Void)?) = stateLock.withLock {
            running ? (pipeline, onSamples) : (nil, nil)
        }
        guard let pipe = current, let deliver else { return }
        let list = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
        let tapBuffers = pipe.nonInterleaved ? pipe.channels : 1
        guard list.count >= tapBuffers else { return }
        let first = list.count - tapBuffers

        var mono: [Float]
        if pipe.nonInterleaved {
            let frames = Int(list[first].mDataByteSize) / MemoryLayout<Float>.size
            guard frames > 0 else { return }
            mono = [Float](repeating: 0, count: frames)
            for c in 0..<tapBuffers {
                let buffer = list[first + c]
                guard let data = buffer.mData?.assumingMemoryBound(to: Float.self) else { continue }
                let n = min(frames, Int(buffer.mDataByteSize) / MemoryLayout<Float>.size)
                for i in 0..<n { mono[i] += data[i] }
            }
            if tapBuffers > 1 {
                let scale = 1 / Float(tapBuffers)
                for i in 0..<frames { mono[i] *= scale }
            }
        } else {
            let buffer = list[first]
            guard let data = buffer.mData?.assumingMemoryBound(to: Float.self) else { return }
            let perFrame = max(1, Int(buffer.mNumberChannels))
            let frames = Int(buffer.mDataByteSize) / MemoryLayout<Float>.size / perFrame
            guard frames > 0 else { return }
            mono = [Float](repeating: 0, count: frames)
            for f in 0..<frames {
                var sum: Float = 0
                for c in 0..<perFrame { sum += data[f * perFrame + c] }
                mono[f] = sum / Float(perFrame)
            }
        }

        if mono.contains(where: { $0 != 0 }) {
            stateLock.withLock { sawSound = true }
        }

        guard let inBuffer = AVAudioPCMBuffer(pcmFormat: pipe.source, frameCapacity: AVAudioFrameCount(mono.count)),
              let channel = inBuffer.floatChannelData?[0] else { return }
        inBuffer.frameLength = AVAudioFrameCount(mono.count)
        mono.withUnsafeBufferPointer { src in
            if let base = src.baseAddress { channel.update(from: base, count: mono.count) }
        }
        let ratio = pipe.target.sampleRate / pipe.source.sampleRate
        let capacity = AVAudioFrameCount(Double(mono.count) * ratio + 64)
        guard let outBuffer = AVAudioPCMBuffer(pcmFormat: pipe.target, frameCapacity: capacity) else { return }
        let consumed = LockedBox<Bool>(false)
        var error: NSError?
        let status = pipe.converter.convert(to: outBuffer, error: &error) { _, outStatus in
            if consumed.get() {
                outStatus.pointee = .noDataNow
                return nil
            }
            consumed.set(true)
            outStatus.pointee = .haveData
            return inBuffer
        }
        guard error == nil, status != .error, outBuffer.frameLength > 0,
              let out = outBuffer.floatChannelData?[0] else { return }
        deliver(Array(UnsafeBufferPointer(start: out, count: Int(outBuffer.frameLength))))
    }

    // MARK: Default output changes

    private func watchDefaultOutput() {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
            self?.defaultOutputChanged()
        }
        if AudioObjectAddPropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, controlQueue,
                                               block) == noErr {
            outputListener = block
        }
    }

    private func unwatchDefaultOutput() {
        guard let block = outputListener else { return }
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultOutputDevice,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        AudioObjectRemovePropertyListenerBlock(AudioObjectID(kAudioObjectSystemObject), &address, controlQueue, block)
        outputListener = nil
    }

    /// On `controlQueue`. Headphones that come and go would otherwise leave the rest of the
    /// call silent.
    private func defaultOutputChanged() {
        let (isRunning, currentOutput): (Bool, String?) = stateLock.withLock { (running, pipeline?.outputUID) }
        guard isRunning, let now = Self.defaultOutputUID(), now != currentOutput else { return }
        teardownPipeline()
        try? buildPipeline()
    }

    // MARK: Core Audio helpers

    @available(macOS 14.4, *)
    static func processObject(pid: pid_t) -> AudioObjectID? {
        var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var qualifier = pid
        var object = AudioObjectID(kAudioObjectUnknown)
        var size = UInt32(MemoryLayout<AudioObjectID>.size)
        let status = AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address,
                                                UInt32(MemoryLayout<pid_t>.size), &qualifier, &size, &object)
        guard status == noErr, object != AudioObjectID(kAudioObjectUnknown) else { return nil }
        return object
    }

    static func defaultOutputUID() -> String? {
        var device = AudioObjectID(kAudioObjectUnknown)
        guard read(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDefaultOutputDevice, into: &device),
              device != AudioObjectID(kAudioObjectUnknown) else { return nil }
        var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyDeviceUID,
                                                 mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var uid: Unmanaged<CFString>?
        var size = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        guard AudioObjectGetPropertyData(device, &address, 0, nil, &size, &uid) == noErr,
              let value = uid?.takeRetainedValue() else { return nil }
        return value as String
    }

    @discardableResult
    static func read<T>(_ object: AudioObjectID, _ selector: AudioObjectPropertySelector, into value: inout T) -> Bool {
        var address = AudioObjectPropertyAddress(mSelector: selector, mScope: kAudioObjectPropertyScopeGlobal,
                                                 mElement: kAudioObjectPropertyElementMain)
        var size = UInt32(MemoryLayout<T>.size)
        return withUnsafeMutablePointer(to: &value) { pointer in
            AudioObjectGetPropertyData(object, &address, 0, nil, &size, pointer) == noErr
        }
    }
}

/// An IOProc id handed to the teardown queue; Core Audio owns what it points to.
private struct UncheckedIOProc: @unchecked Sendable {
    let value: AudioDeviceIOProcID?
}
#endif
