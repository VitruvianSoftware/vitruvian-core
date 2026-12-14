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
import AudioToolbox
import CoreAudio
#endif
import Foundation

public enum MicrophonePermissionStatus: String, Equatable, Sendable {
    case authorized
    case notDetermined
    case denied
    case restricted
}

public enum AudioCaptureError: Error, LocalizedError, Equatable, Sendable {
    case permissionDenied
    case alreadyRecording
    case deviceNotFound(String)
    case engineSetupFailed(String)

    public var errorDescription: String? {
        switch self {
        case .permissionDenied:
            return "Microphone permission is denied. Grant Microphone access to Vitruvian Atrium in System Settings."
        case .alreadyRecording:
            return "Audio capture is already active"
        case .deviceNotFound(let uid):
            return "Selected microphone was not found (\(uid))"
        case .engineSetupFailed(let reason):
            return "Failed to start microphone capture: \(reason)"
        }
    }
}

/// Abstract audio capture interface producing 16 kHz mono Float32 PCM chunks.
public protocol AudioCapturing: Sendable {
    func microphonePermission() -> MicrophonePermissionStatus
    func availableInputDevices() -> [AudioInputDevice]
    func startCapture(deviceUID: String?, onSamples: @escaping @Sendable ([Float]) -> Void) throws -> String
    func stopCapture() -> [Float]
    func cancelCapture()
}

#if canImport(AVFoundation)
/// Real macOS audio capture using `AVAudioEngine` + `AVAudioConverter` to 16 kHz mono Float32 PCM.
///
/// Dictation keeps every sample for `stopCapture()`. A meeting passes `retainSamples: false`
/// (an hour would be 230 MB held for nothing, since the meeting writes its own WAV) and
/// `followDeviceChanges: true`, so a headset that connects mid-call does not end the recording.
public final class AVAudioEngineAudioCapture: AudioCapturing, @unchecked Sendable {
    public static let targetSampleRate: Double = 16_000.0

    private let retainSamples: Bool
    private let followDeviceChanges: Bool
    private let lock = NSLock()
    private var engine: AVAudioEngine?
    private var collectedSamples: [Float] = []
    private var active = false
    private var onSamples: (@Sendable ([Float]) -> Void)?
    private var configObserver: NSObjectProtocol?
    private let restartQueue = DispatchQueue(label: "dev.vitruvian.scribe.mic.restart", qos: .userInitiated)

    public init(retainSamples: Bool = true, followDeviceChanges: Bool = false) {
        self.retainSamples = retainSamples
        self.followDeviceChanges = followDeviceChanges
    }

    public func microphonePermission() -> MicrophonePermissionStatus {
        switch AVCaptureDevice.authorizationStatus(for: .audio) {
        case .authorized: return .authorized
        case .notDetermined: return .notDetermined
        case .denied: return .denied
        case .restricted: return .restricted
        @unknown default: return .denied
        }
    }

    public func availableInputDevices() -> [AudioInputDevice] {
        AudioDeviceManager.inputDevices()
    }

    public func startCapture(deviceUID: String?, onSamples: @escaping @Sendable ([Float]) -> Void) throws -> String {
        let perm = microphonePermission()
        if perm == .denied || perm == .restricted {
            throw AudioCaptureError.permissionDenied
        }
        if perm == .notDetermined {
            let grantedBox = LockedBox<Bool>(false)
            let sem = DispatchSemaphore(value: 0)
            AVCaptureDevice.requestAccess(for: .audio) { granted in
                grantedBox.set(granted)
                sem.signal()
            }
            _ = sem.wait(timeout: .now() + 15)
            if !grantedBox.get() {
                throw AudioCaptureError.permissionDenied
            }
        }

        let alreadyActive = lock.withLock { active }
        if alreadyActive {
            throw AudioCaptureError.alreadyRecording
        }

        let newEngine = AVAudioEngine()
        let chosenName = try bindDevice(deviceUID, to: newEngine)

        lock.withLock {
            collectedSamples.removeAll(keepingCapacity: true)
            if retainSamples {
                collectedSamples.reserveCapacity(16_000 * 15)
            }
            active = true
            engine = newEngine
            self.onSamples = onSamples
        }

        do {
            try installTapAndStart(newEngine)
        } catch {
            lock.withLock {
                active = false
                engine = nil
                self.onSamples = nil
            }
            throw error
        }

        if followDeviceChanges {
            let observer = NotificationCenter.default.addObserver(
                forName: .AVAudioEngineConfigurationChange, object: newEngine, queue: nil
            ) { [weak self] _ in
                guard let self else { return }
                self.restartQueue.async { self.restartAfterConfigurationChange(deviceUID: deviceUID) }
            }
            lock.withLock { configObserver = observer }
        }
        return chosenName
    }

    /// Points the engine's input at the chosen microphone and answers its name. With no
    /// microphone chosen the engine follows the system default, unless `pinDefault` binds the
    /// current default explicitly (after the chosen one went away mid-recording).
    private func bindDevice(_ deviceUID: String?, to engine: AVAudioEngine, pinDefault: Bool = false) throws -> String {
        let inputNode = engine.inputNode
        let devices = AudioDeviceManager.inputDevices()
        let wanted: AudioInputDevice?
        if let uid = deviceUID, !uid.isEmpty {
            guard let match = devices.first(where: { $0.uid == uid }) else {
                throw AudioCaptureError.deviceNotFound(uid)
            }
            wanted = match
        } else if pinDefault {
            wanted = devices.first(where: \.isDefault)
        } else {
            wanted = nil
        }
        if let match = wanted {
            var devID = match.deviceID
            if let audioUnit = inputNode.audioUnit {
                let status = AudioUnitSetProperty(
                    audioUnit,
                    kAudioOutputUnitProperty_CurrentDevice,
                    kAudioUnitScope_Global,
                    0,
                    &devID,
                    UInt32(MemoryLayout<AudioDeviceID>.size)
                )
                if status != noErr {
                    throw AudioCaptureError.engineSetupFailed("Could not bind audio device \(match.name) (OSStatus \(status))")
                }
            }
            return match.name
        }
        return devices.first(where: \.isDefault)?.name ?? "System Default"
    }

    /// Converts whatever the microphone delivers to 16 kHz mono and starts the engine.
    private func installTapAndStart(_ engine: AVAudioEngine) throws {
        let inputNode = engine.inputNode
        let hardwareFormat = inputNode.outputFormat(forBus: 0)
        guard hardwareFormat.sampleRate > 0, hardwareFormat.channelCount > 0 else {
            throw AudioCaptureError.engineSetupFailed("Audio input format unavailable (check microphone permissions)")
        }
        guard let targetFormat = AVAudioFormat(
            commonFormat: .pcmFormatFloat32,
            sampleRate: Self.targetSampleRate,
            channels: 1,
            interleaved: false
        ) else {
            throw AudioCaptureError.engineSetupFailed("Could not create 16 kHz mono Float32 format")
        }
        guard let converter = AVAudioConverter(from: hardwareFormat, to: targetFormat) else {
            throw AudioCaptureError.engineSetupFailed("Could not create AVAudioConverter from \(hardwareFormat.sampleRate) Hz")
        }

        let bufferFrames = AVAudioFrameCount(max(512, Int(hardwareFormat.sampleRate * 0.1)))
        let sampleRateRatio = Self.targetSampleRate / hardwareFormat.sampleRate

        inputNode.installTap(onBus: 0, bufferSize: bufferFrames, format: hardwareFormat) { [weak self] buffer, _ in
            guard let self else { return }
            let capacity = AVAudioFrameCount(max(64, Int(ceil(Double(buffer.frameLength) * sampleRateRatio)) + 64))
            guard let outBuffer = AVAudioPCMBuffer(pcmFormat: targetFormat, frameCapacity: capacity) else { return }

            var error: NSError?
            let consumed = LockedBox<Bool>(false)
            let status = converter.convert(to: outBuffer, error: &error) { _, outStatus in
                if consumed.get() {
                    outStatus.pointee = .noDataNow
                    return nil
                }
                consumed.set(true)
                outStatus.pointee = .haveData
                return buffer
            }
            guard error == nil, status != .error, outBuffer.frameLength > 0,
                  let floatChannel = outBuffer.floatChannelData?[0] else {
                return
            }

            let count = Int(outBuffer.frameLength)
            let chunk = Array(UnsafeBufferPointer(start: floatChannel, count: count))
            let deliver: (@Sendable ([Float]) -> Void)? = self.lock.withLock {
                guard self.active else { return nil }
                if self.retainSamples {
                    self.collectedSamples.append(contentsOf: chunk)
                }
                return self.onSamples
            }
            deliver?(chunk)
        }

        engine.prepare()
        do {
            try engine.start()
        } catch {
            inputNode.removeTap(onBus: 0)
            throw AudioCaptureError.engineSetupFailed(error.localizedDescription)
        }
    }

    /// AVAudioEngine stops itself when the input device or its format changes. Start it again
    /// on the same microphone, or on the new default when that microphone went away.
    private func restartAfterConfigurationChange(deviceUID: String?) {
        guard let current = lock.withLock({ active ? engine : nil }) else { return }
        current.inputNode.removeTap(onBus: 0)
        current.stop()
        let chosen = deviceUID ?? ""
        let chosenStillThere = !chosen.isEmpty && AudioDeviceManager.inputDevices().contains { $0.uid == chosen }
        do {
            if chosenStillThere {
                _ = try bindDevice(chosen, to: current)
            } else {
                _ = try bindDevice(nil, to: current, pinDefault: !chosen.isEmpty)
            }
            try installTapAndStart(current)
        } catch {
            // The next change notification tries again; the meeting keeps its other track.
        }
    }

    public func stopCapture() -> [Float] {
        let (eng, samples, observer): (AVAudioEngine?, [Float], NSObjectProtocol?) = lock.withLock {
            active = false
            let current = engine
            engine = nil
            onSamples = nil
            let copy = collectedSamples
            collectedSamples.removeAll()
            let registered = configObserver
            configObserver = nil
            return (current, copy, registered)
        }
        if let observer {
            NotificationCenter.default.removeObserver(observer)
        }
        eng?.inputNode.removeTap(onBus: 0)
        eng?.stop()
        return samples
    }

    public func cancelCapture() {
        _ = stopCapture()
    }
}
#endif
