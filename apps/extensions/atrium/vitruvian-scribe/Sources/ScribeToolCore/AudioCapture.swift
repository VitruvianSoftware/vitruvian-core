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

@preconcurrency import AVFoundation
import AudioToolbox
import CoreAudio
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

/// Real macOS audio capture using `AVAudioEngine` + `AVAudioConverter` to 16 kHz mono Float32 PCM.
public final class AVAudioEngineAudioCapture: AudioCapturing, @unchecked Sendable {
    public static let targetSampleRate: Double = 16_000.0

    private let lock = NSLock()
    private var engine: AVAudioEngine?
    private var collectedSamples: [Float] = []
    private var active = false

    public init() {}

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
        let inputNode = newEngine.inputNode

        var chosenName = "System Default"
        if let uid = deviceUID, !uid.isEmpty {
            let devices = AudioDeviceManager.inputDevices()
            if let match = devices.first(where: { $0.uid == uid }) {
                chosenName = match.name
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
            } else {
                throw AudioCaptureError.deviceNotFound(uid)
            }
        } else if let defaultDev = AudioDeviceManager.inputDevices().first(where: \.isDefault) {
            chosenName = defaultDev.name
        }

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

        lock.withLock {
            collectedSamples.removeAll(keepingCapacity: true)
            collectedSamples.reserveCapacity(16_000 * 15)
            active = true
            engine = newEngine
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
            let stillActive = self.lock.withLock { () -> Bool in
                guard self.active else { return false }
                self.collectedSamples.append(contentsOf: chunk)
                return true
            }
            if stillActive {
                onSamples(chunk)
            }
        }

        newEngine.prepare()
        do {
            try newEngine.start()
        } catch {
            inputNode.removeTap(onBus: 0)
            lock.withLock {
                active = false
                engine = nil
            }
            throw AudioCaptureError.engineSetupFailed(error.localizedDescription)
        }
        return chosenName
    }

    public func stopCapture() -> [Float] {
        let (eng, samples): (AVAudioEngine?, [Float]) = lock.withLock {
            active = false
            let current = engine
            engine = nil
            let copy = collectedSamples
            collectedSamples.removeAll()
            return (current, copy)
        }
        eng?.inputNode.removeTap(onBus: 0)
        eng?.stop()
        return samples
    }

    public func cancelCapture() {
        _ = stopCapture()
    }
}
