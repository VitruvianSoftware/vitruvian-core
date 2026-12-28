// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import AudioToolbox
import Combine
import CoreAudio
import Foundation
import VitruvianAtriumCore
import VitruvianAtriumDesign
import VitruvianAtriumServices
import VitruvianAtriumUI

/// The real input and mute services over an in-memory HAL, queues the test
/// runs by hand and a private settings suite. The HAL calls back the listeners
/// the services register, the way CoreAudio does. No microphone, hotkey or
/// real user preference is changed.
enum MixerInputVolumeContract {
    /// A serial queue the test runs one job at a time, on the main thread.
    nonisolated final class Queue: @unchecked Sendable {
        static let main = Queue()
        nonisolated(unsafe) static var queues: [Queue] = [main]
        var work: [() -> Void] = []
        /// Work queued to run after a delay; a test fires it with `runTimers`.
        var delayed: [() -> Void] = []
        func runTimers() {
            let pending = delayed
            delayed.removeAll()
            for item in pending { item() }
        }
        func run() { if !work.isEmpty { work.removeFirst()() } }
        static func make() -> Queue {
            let queue = Queue()
            queues.append(queue)
            return queue
        }
        static func drain() {
            for _ in 0..<100 {
                if queues.allSatisfy({ $0.work.isEmpty }) { return }
                for q in queues { q.run() }
            }
            fatalError("queue did not settle")
        }
        /// The queue as the services see it: `sync` runs what is queued first.
        var serial: AudioWorkQueue {
            AudioWorkQueue(async: { [self] in work.append($0) },
                           sync: { [self] body in
                               while !work.isEmpty { run() }
                               body()
                           },
                           after: { [self] _, work in delayed.append(work) })
        }
    }
    /// What the mute shows: the island's microphone notice and the HUD.
    nonisolated enum Feedback {
        nonisolated(unsafe) static var messages: [String] = []
        nonisolated(unsafe) static var showsMicrophone = false
        nonisolated(unsafe) static var microphone: [Bool] = []
        nonisolated(unsafe) static var retractions = 0
        nonisolated(unsafe) static var reactions: [NotchMascotReaction] = []
    }
    nonisolated struct Key: Hashable {
        let d: UInt32
        let s: UInt32
        let e: UInt32
        let scope: AudioObjectPropertyScope
        init(_ d: UInt32, _ a: AudioObjectPropertyAddress) {
            self.d = d
            s = a.mSelector
            e = a.mElement
            scope = a.mScope
        }
    }
    nonisolated enum HAL {
        nonisolated(unsafe) static var levels: [Key: Float] = [:]
        nonisolated(unsafe) static var readOnly: Set<Key> = []
        nonisolated(unsafe) static var readFails: Set<Key> = []
        nonisolated(unsafe) static var nextReadFails: Set<Key> = []
        /// Properties whose size cannot be read.
        nonisolated(unsafe) static var sizeReadFails: Set<Key> = []
        nonisolated(unsafe) static var writeFails: Set<Key> = []
        nonisolated(unsafe) static var mute: [UInt32: UInt32] = [:]
        /// Per-element mute switches, for devices that mute each channel.
        nonisolated(unsafe) static var muteElements: [Key: UInt32] = [:]
        nonisolated(unsafe) static var writes: [Key] = []
        /// The addresses with a registered listener.
        static var listeners: Set<Key> { Set(procs.filter { !$0.value.isEmpty }.keys) }
        /// Every add and remove the services asked for, in order, failed or not.
        nonisolated(unsafe) static var listenerAdds: [Key] = []
        nonisolated(unsafe) static var listenerRemovals: [Key] = []
        nonisolated(unsafe) static var afterListenerAdd: [Key: () -> Void] = [:]
        nonisolated(unsafe) static var afterListenerRemoval: [Key: () -> Void] = [:]
        nonisolated(unsafe) static var failedListenerKeys: Set<Key> = []
        nonisolated(unsafe) static var failedListenerRemovals: Set<Key> = []
        nonisolated(unsafe) static var listenerFails = false
        nonisolated(unsafe) static var ignoreWrites = false
        /// Controls that accept a write and keep their old value.
        nonisolated(unsafe) static var ignoredWrites: Set<Key> = []
        nonisolated(unsafe) static var devices: [UInt32] = [10]
        nonisolated(unsafe) static var deviceListReads = 0
        /// Listed inputs that offer no input stream for now, or are not alive.
        nonisolated(unsafe) static var inputsWithoutStreams: Set<UInt32> = []
        nonisolated(unsafe) static var inactiveDevices: Set<UInt32> = []
        nonisolated(unsafe) static var streamChannels: [UInt32: [UInt32]] = [:]
        nonisolated(unsafe) static var streamReadFails = false
        nonisolated(unsafe) static var afterWrite: (() -> Void)?
        nonisolated(unsafe) static var afterGainRead: [Key: () -> Void] = [:]
        nonisolated(unsafe) static var afterSwitchRead: [Key: () -> Void] = [:]
        nonisolated(unsafe) static var afterSettableCheck: [Key: () -> Void] = [:]
        nonisolated(unsafe) static var beforeControlWrite: ((Key, Double) -> Void)?
        nonisolated(unsafe) static var afterUIDRead: (() -> Void)?
        nonisolated(unsafe) static var current: UInt32 = 10
        nonisolated(unsafe) static var uids: [UInt32: String] = [:]
        nonisolated(unsafe) static var aggregates: Set<UInt32> = []
        nonisolated(unsafe) static var running: Set<UInt32> = []
        /// Virtual drivers: their transport type reads as virtual.
        nonisolated(unsafe) static var virtual: Set<UInt32> = []
        /// The audio server's process list: each process, whether it is
        /// recording, and from which devices.
        nonisolated(unsafe) static var processes: [(object: UInt32, pid: Int32, recording: Bool, devices: [UInt32])] = []
        nonisolated(unsafe) static var processListReads = 0
        nonisolated(unsafe) static var afterProcessListRead: (() -> Void)?
        static func key(_ d: UInt32, _ e: UInt32 = 0, _ s: UInt32 = kAudioDevicePropertyVolumeScalar,
                        scope: AudioObjectPropertyScope = kAudioDevicePropertyScopeInput)
            -> Key
        {
            Key(
                d,
                AudioObjectPropertyAddress(
                    mSelector: s, mScope: scope, mElement: e))
        }
        nonisolated(unsafe) static var procs: [Key: [(AudioObjectPropertyListenerProc, UnsafeMutableRawPointer?)]] = [:]
        nonisolated(unsafe) static var removals = 0
        /// Devices with no input stream: speakers, which are not microphones.
        nonisolated(unsafe) static var outputOnly: Set<UInt32> = []
        nonisolated(unsafe) static var clock: CFAbsoluteTime = 0
        /// The mute's uptime, which only a test moves.
        nonisolated(unsafe) static var now: TimeInterval = 0
        nonisolated(unsafe) static var suite = ""
        nonisolated(unsafe) static var defaults = Foundation.UserDefaults()
        nonisolated(unsafe) static var inputQueue = Queue()
        nonisolated(unsafe) static var muteQueue = Queue()
        @MainActor static var muteService = makeMute()

        static var hal: AudioHAL {
            AudioHAL(hasProperty: HasProperty, isPropertySettable: IsPropertySettable,
                     getPropertyDataSize: GetPropertyDataSize, getPropertyData: GetPropertyData,
                     setPropertyData: SetPropertyData, addPropertyListener: AddPropertyListener,
                     removePropertyListener: { RemovePropertyListener($0, $1, $2, $3) })
        }
        static let main: @Sendable (@escaping @MainActor @Sendable () -> Void) -> Void = { work in
            Queue.main.work.append { MainActor.assumeIsolated { work() } }
        }

        @MainActor static func makeMute() -> MicMuteService {
            MicMuteService(environment: .init(
                hal: hal, halQueue: muteQueue.serial, main: main, defaults: defaults,
                showMicrophone: { muted in
                    guard Feedback.showsMicrophone else { return false }
                    Feedback.microphone.append(muted)
                    return true
                },
                retractMicrophoneNotice: { Feedback.retractions += 1 },
                hud: { _, message in Feedback.messages.append(message) },
                reactMascot: { Feedback.reactions.append($0) },
                uptime: { now }))
        }

        @MainActor static func makeManager() -> AudioInputDeviceManager {
            AudioInputDeviceManager(environment: .init(
                hal: hal, halQueue: inputQueue.serial, main: main,
                after: { _, work in Queue.main.work.append { MainActor.assumeIsolated { work() } } },
                // Every reading a second later: a notification refreshes at once.
                now: {
                    clock += 1
                    return clock
                },
                defaults: defaults, micMute: muteService))
        }

        /// The HAL reporting a change of one property of an object, the way
        /// CoreAudio calls the listeners registered on it: with the address,
        /// scope included, each one registered.
        static func notify(_ d: UInt32, _ selector: UInt32, element: UInt32 = 0) {
            for (key, registered) in procs where key.d == d && key.s == selector && key.e == element {
                call(registered, for: key)
            }
        }

        /// True when no audio can come out of the device: its mute switch is
        /// on, or its first level reads silent.
        static func silenced(_ d: UInt32) -> Bool {
            if mute[d] == 1 { return true }
            guard let level = [UInt32(0), 1, 2].lazy.compactMap({ levels[key(d, $0)] }).first else { return false }
            return level <= 0.01
        }

        @MainActor static func reset() {
            levels = [:]
            readOnly = []
            readFails = []
            nextReadFails = []
            sizeReadFails = []
            writeFails = []
            mute = [:]
            muteElements = [:]
            writes = []
            listenerAdds = []
            listenerRemovals = []
            afterListenerAdd = [:]
            afterListenerRemoval = [:]
            failedListenerKeys = []
            failedListenerRemovals = []
            procs = [:]
            removals = 0
            outputOnly = []
            listenerFails = false
            ignoreWrites = false
            ignoredWrites = []
            devices = [10]
            deviceListReads = 0
            inputsWithoutStreams = []
            inactiveDevices = []
            current = 10
            uids = [:]
            aggregates = []
            virtual = []
            running = []
            streamChannels = [:]
            streamReadFails = false
            afterWrite = nil
            afterGainRead = [:]
            afterSwitchRead = [:]
            afterSettableCheck = [:]
            beforeControlWrite = nil
            afterUIDRead = nil
            processes = []
            processListReads = 0
            afterProcessListRead = nil
            if !suite.isEmpty { defaults.removePersistentDomain(forName: suite) }
            let name = "vitru.tests.mixer-input.\(UUID().uuidString)"
            suite = name
            defaults = ScratchDefaults.suite(named: name)!
            for feature in [AppFeature.mixer, .audioPriority, .micMute] {
                defaults.set(true, forKey: feature.availabilityKey)
            }
            Queue.queues = [Queue.main]
            Queue.main.work = []
            inputQueue = Queue.make()
            muteQueue = Queue.make()
            muteService = makeMute()
        }

        static func finish() {
            if !suite.isEmpty { defaults.removePersistentDomain(forName: suite) }
            suite = ""
        }

        static func HasProperty(_ d: UInt32, _ a: UnsafePointer<AudioObjectPropertyAddress>) -> Bool {
            let key = Key(d, a.pointee)
            switch key.s {
            case kAudioHardwarePropertyDevices, kAudioHardwarePropertyDefaultInputDevice,
                 kAudioHardwarePropertyServiceRestarted:
                return d == AudioObjectID(kAudioObjectSystemObject) && key.e == 0
                    && key.scope == kAudioObjectPropertyScopeGlobal
            case kAudioObjectPropertyControlList, kAudioDevicePropertyDeviceHasChanged,
                 kAudioDevicePropertyDeviceIsRunningSomewhere, kAudioDevicePropertyDeviceIsAlive:
                return devices.contains(d) && key.e == 0 && key.scope == kAudioObjectPropertyScopeGlobal
            case kAudioDevicePropertyStreamConfiguration, kAudioDevicePropertyStreams:
                return devices.contains(d) && key.e == 0 && key.scope == kAudioDevicePropertyScopeInput
            case kAudioDevicePropertyMute:
                return muteElements[key] != nil
                    || (key.e == 0 && key.scope == kAudioDevicePropertyScopeInput && mute[d] != nil)
            default:
                return levels[key] != nil
            }
        }
        static func IsPropertySettable(
            _ d: UInt32, _ a: UnsafePointer<AudioObjectPropertyAddress>,
            _ v: UnsafeMutablePointer<DarwinBoolean>
        ) -> OSStatus {
            let key = Key(d, a.pointee)
            v.pointee = DarwinBoolean(!readOnly.contains(key))
            afterSettableCheck.removeValue(forKey: key)?()
            return noErr
        }
        static func GetPropertyDataSize(
            _ d: UInt32, _ a: UnsafePointer<AudioObjectPropertyAddress>, _ q: UInt32,
            _ qp: UnsafeRawPointer?, _ size: UnsafeMutablePointer<UInt32>
        ) -> OSStatus {
            if sizeReadFails.contains(Key(d, a.pointee)) { return -1 }
            if a.pointee.mSelector == kAudioDevicePropertyStreams {
                size.pointee = inputsWithoutStreams.contains(d) || outputOnly.contains(d)
                    ? 0 : UInt32(MemoryLayout<AudioStreamID>.size)
                return noErr
            }
            if a.pointee.mSelector == kAudioDevicePropertyStreamConfiguration {
                size.pointee = UInt32(
                    MemoryLayout<AudioBufferList>.size + max(0, (streamChannels[d] ?? [2]).count - 1)
                        * MemoryLayout<AudioBuffer>.stride)
                return streamReadFails ? -1 : noErr
            }
            if a.pointee.mSelector == kAudioHardwarePropertyProcessObjectList {
                size.pointee = UInt32(processes.count * 4)
                return noErr
            }
            if a.pointee.mSelector == kAudioProcessPropertyDevices {
                guard a.pointee.mScope == kAudioObjectPropertyScopeInput else { return -1 }
                size.pointee = UInt32((processes.first { $0.object == d }?.devices.count ?? 0) * 4)
                return noErr
            }
            size.pointee =
                a.pointee.mSelector == kAudioHardwarePropertyDevices ? UInt32(devices.count * 4) : 4
            return noErr
        }
        static func GetPropertyData(
            _ d: UInt32, _ a: UnsafePointer<AudioObjectPropertyAddress>, _ q: UInt32,
            _ qp: UnsafeRawPointer?, _ size: UnsafeMutablePointer<UInt32>, _ p: UnsafeMutableRawPointer
        ) -> OSStatus {
            let k = Key(d, a.pointee)
            if readFails.contains(k) || nextReadFails.remove(k) != nil { return -1 }
            if let v = levels[k] {
                p.storeBytes(of: v, as: Float.self)
                afterGainRead.removeValue(forKey: k)?()
                return noErr
            }
            switch a.pointee.mSelector {
            case kAudioDevicePropertyStreamConfiguration:
                if streamReadFails { return -1 }
                let channels = streamChannels[d] ?? [2]
                let list = p.assumingMemoryBound(to: AudioBufferList.self)
                list.pointee.mNumberBuffers = UInt32(channels.count)
                let buffers = UnsafeMutableAudioBufferListPointer(list)
                for (i, n) in channels.enumerated() {
                    buffers[i] = AudioBuffer(mNumberChannels: n, mDataByteSize: 0, mData: nil)
                }
            case kAudioHardwarePropertyDevices:
                deviceListReads += 1
                for (i, v) in devices.enumerated() {
                    p.storeBytes(of: v, toByteOffset: i * 4, as: UInt32.self)
                }
            case kAudioHardwarePropertyDefaultInputDevice: p.storeBytes(of: current, as: UInt32.self)
            case kAudioHardwarePropertyProcessObjectList:
                processListReads += 1
                for (i, process) in processes.enumerated() {
                    p.storeBytes(of: process.object, toByteOffset: i * 4, as: UInt32.self)
                }
                let callback = afterProcessListRead
                afterProcessListRead = nil
                callback?()
            case kAudioProcessPropertyPID:
                guard let process = processes.first(where: { $0.object == d }) else { return -1 }
                p.storeBytes(of: process.pid, as: Int32.self)
            case kAudioProcessPropertyIsRunningInput:
                guard let process = processes.first(where: { $0.object == d }) else { return -1 }
                p.storeBytes(of: UInt32(process.recording ? 1 : 0), as: UInt32.self)
            case kAudioProcessPropertyDevices:
                guard a.pointee.mScope == kAudioObjectPropertyScopeInput,
                      let process = processes.first(where: { $0.object == d }) else { return -1 }
                for (i, device) in process.devices.enumerated() {
                    p.storeBytes(of: device, toByteOffset: i * 4, as: UInt32.self)
                }
            case kAudioDevicePropertyDeviceUID, kAudioObjectPropertyName:
                p.assumingMemoryBound(to: CFString.self).pointee = (uids[d] ?? "device-\(d)") as CFString
                let callback = afterUIDRead
                afterUIDRead = nil
                callback?()
            case kAudioDevicePropertyDeviceIsAlive:
                p.storeBytes(of: UInt32(inactiveDevices.contains(d) ? 0 : 1), as: UInt32.self)
            case kAudioDevicePropertyDeviceCanBeDefaultDevice:
                p.storeBytes(of: UInt32(1), as: UInt32.self)
            case kAudioDevicePropertyIsHidden: p.storeBytes(of: UInt32(0), as: UInt32.self)
            case kAudioDevicePropertyTransportType:
                if virtual.contains(d) {
                    p.storeBytes(of: kAudioDeviceTransportTypeVirtual, as: UInt32.self)
                } else if aggregates.contains(d) {
                    p.storeBytes(of: kAudioDeviceTransportTypeAggregate, as: UInt32.self)
                } else {
                    return -1
                }
            case kAudioDevicePropertyDeviceIsRunningSomewhere:
                p.storeBytes(of: UInt32(running.contains(d) ? 1 : 0), as: UInt32.self)
            case kAudioDevicePropertyMute:
                guard let v = muteElements[k] ?? (a.pointee.mElement == 0 ? mute[d] : nil) else { return -1 }
                p.storeBytes(of: v, as: UInt32.self)
                afterSwitchRead.removeValue(forKey: k)?()
            default: return -1
            }
            return noErr
        }
        static func SetPropertyData(
            _ d: UInt32, _ a: UnsafePointer<AudioObjectPropertyAddress>, _ q: UInt32,
            _ qp: UnsafeRawPointer?, _ size: UInt32, _ p: UnsafeRawPointer
        ) -> OSStatus {
            let k = Key(d, a.pointee)
            writes.append(k)
            if let beforeControlWrite {
                if k.s == kAudioDevicePropertyMute {
                    beforeControlWrite(k, Double(p.load(as: UInt32.self)))
                } else if levels[k] != nil {
                    beforeControlWrite(k, Double(p.load(as: Float.self)))
                }
            }
            if writeFails.contains(k) { return -1 }
            if ignoreWrites || ignoredWrites.contains(k) { return noErr }
            if a.pointee.mSelector == kAudioHardwarePropertyDefaultInputDevice {
                current = p.load(as: UInt32.self)
                return noErr
            }
            if a.pointee.mSelector == kAudioDevicePropertyMute {
                if muteElements[k] != nil {
                    muteElements[k] = p.load(as: UInt32.self)
                } else if a.pointee.mElement == 0, mute[d] != nil {
                    mute[d] = p.load(as: UInt32.self)
                } else {
                    return -1
                }
                return noErr
            }
            guard levels[k] != nil else { return -1 }
            levels[k] = p.load(as: Float.self)
            let callback = afterWrite
            afterWrite = nil
            callback?()
            return noErr
        }
        static func AddPropertyListener(
            _ d: UInt32, _ a: UnsafePointer<AudioObjectPropertyAddress>,
            _ cb: AudioObjectPropertyListenerProc, _ client: UnsafeMutableRawPointer?
        ) -> OSStatus {
            let key = Key(d, a.pointee)
            listenerAdds.append(key)
            if listenerFails || failedListenerKeys.contains(key) { return -1 }
            procs[key, default: []].append((cb, client))
            afterListenerAdd.removeValue(forKey: key)?()
            return noErr
        }
        @discardableResult
        static func RemovePropertyListener(
            _ d: UInt32, _ a: UnsafePointer<AudioObjectPropertyAddress>,
            _ cb: @escaping AudioObjectPropertyListenerProc, _ client: UnsafeMutableRawPointer?
        ) -> OSStatus {
            let key = Key(d, a.pointee)
            listenerRemovals.append(key)
            if failedListenerRemovals.contains(key) { return kAudioHardwareNotReadyError }
            if let entries = procs[key], !entries.isEmpty {
                let procedure = unsafeBitCast(cb, to: UInt.self)
                guard let index = entries.firstIndex(where: {
                    unsafeBitCast($0.0, to: UInt.self) == procedure && $0.1 == client
                }) else {
                    return kAudioHardwareIllegalOperationError
                }
                var remaining = entries
                remaining.remove(at: index)
                procs[key] = remaining.isEmpty ? nil : remaining
            }
            removals += 1
            afterListenerRemoval.removeValue(forKey: key)?()
            return noErr
        }
        static func soleListenerClient(for key: Key) -> UnsafeMutableRawPointer? {
            guard let registered = procs[key], registered.count == 1 else { return nil }
            return registered[0].1
        }
        /// The callback a listener registered now would still get after it is
        /// gone: one CoreAudio had already queued.
        static func pendingNotification(for key: Key, changes: [Key]? = nil) -> (() -> Void)? {
            guard let registered = procs[key], !registered.isEmpty else { return nil }
            let changed = changes ?? [key]
            guard !changed.isEmpty, changed.allSatisfy({ $0.d == key.d }) else { return nil }
            let addresses = changed.map { AudioObjectPropertyAddress(mSelector: $0.s, mScope: $0.scope, mElement: $0.e) }
            return {
                addresses.withUnsafeBufferPointer { buffer in
                    guard let first = buffer.baseAddress else { return }
                    for (proc, client) in registered { _ = proc(key.d, UInt32(buffer.count), first, client) }
                }
            }
        }
        @discardableResult
        static func notifyIfRegistered(_ key: Key, changes: [Key]? = nil) -> Bool {
            guard let notify = pendingNotification(for: key, changes: changes) else { return false }
            notify()
            return true
        }
        /// Calls back each listener registered at `key`, as CoreAudio does.
        static func call(_ registered: [(AudioObjectPropertyListenerProc, UnsafeMutableRawPointer?)], for key: Key) {
            var address = AudioObjectPropertyAddress(mSelector: key.s, mScope: key.scope, mElement: key.e)
            for (proc, client) in registered { _ = proc(key.d, 1, &address, client) }
        }
        @discardableResult
        static func restartAudioService() -> Bool {
            let reset = key(AudioObjectID(kAudioObjectSystemObject), 0, kAudioHardwarePropertyServiceRestarted,
                            scope: kAudioObjectPropertyScopeGlobal)
            // The restarted server has forgotten every registration.
            let registered = procs[reset] ?? []
            procs.removeAll()
            call(registered, for: reset)
            return !registered.isEmpty
        }
        static func dropListeners(forDevice device: UInt32) {
            procs = procs.filter { $0.key.d != device }
        }
    }
    static func run(_ suite: TestSuite) {
        func check(_ condition: @autoclosure () -> Bool, _ name: String) {
            suite.expect(condition(), name)
        }
        func signal(_ key: Key) {
            check(HAL.notifyIfRegistered(key), "the HAL delivers the registered property notification")
        }
        func near(_ x: Double?, _ y: Double) -> Bool { x.map { abs($0 - y) < 0.0001 } ?? false }
        // What the floating confirmation says, in the app's language.
        let text = L10n.shared.s
        func manager() -> AudioInputDeviceManager {
            let m = HAL.makeManager()
            m.start()
            Queue.drain()
            return m
        }
        defer { HAL.finish() }
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.4
        var m = manager()
        check(near(m.inputVolume, 0.4), "initial discovery publishes gain")
        m.setInputVolume(0.7)
        Queue.drain()
        check(near(m.inputVolume, 0.7), "normal write and readback")
        HAL.ignoreWrites = true
        m.setInputVolume(0.8)
        Queue.drain()
        check(near(m.inputVolume, 0.7), "successful ignored write reads back")
        HAL.ignoreWrites = false
        HAL.writeFails.insert(HAL.key(10))
        m.setInputVolume(0.9)
        Queue.drain()
        check(near(m.inputVolume, 0.7), "failed write reads back")
        m.stop()
        Queue.drain()
        check(m.inputVolume == nil && HAL.listeners.isEmpty, "stop clears volume and observers")
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.4
        m = manager()
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(20)] = 0.6
        m.start()
        Queue.drain()
        check(m.inputDevices.count == 2, "starting a running manager reads its devices again")
        m.stop()
        m.start()
        Queue.drain()
        HAL.removals = 0
        m.stop()
        check(HAL.removals == 3 && HAL.listeners.isEmpty, "a restarted manager removes each listener once")
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.6
        HAL.readOnly.insert(HAL.key(10))
        m = manager()
        check(m.inputVolume == nil && !HAL.listeners.contains(HAL.key(10)),
              "read-only gain hidden and not listened to")
        m.stop()
        for (label, bad) in [("positive infinity", Float.infinity),
                             ("negative infinity", -Float.infinity),
                             ("NaN", Float.nan)] {
            HAL.reset()
            HAL.levels[HAL.key(10)] = bad
            m = manager()
            check(m.inputVolume == nil, "\(label) main gain is hidden")
            m.stop()
            HAL.reset()
            HAL.levels[HAL.key(10, 1)] = 0.4
            HAL.levels[HAL.key(10, 2)] = bad
            m = manager()
            check(m.inputVolume == nil, "\(label) on one channel hides the gain")
            m.stop()
        }
        HAL.reset()
        HAL.levels[HAL.key(10)] = -0.5
        m = manager()
        check(near(m.inputVolume, 0), "negative gain clamps to 0")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 1.5
        m = manager()
        check(near(m.inputVolume, 1), "gain above 1 clamps to 1")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10, 1)] = 0.2
        HAL.levels[HAL.key(10, 2)] = 0.8
        m = manager()
        check(near(m.inputVolume, 0.5), "channel mean")
        m.setInputVolume(0.6)
        Queue.drain()
        check(HAL.levels.values.allSatisfy { abs($0 - 0.6) < 0.0001 }, "writes both channels")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10, 0, kAudioHardwareServiceDeviceProperty_VirtualMainVolume)] = 0.5
        HAL.levels[HAL.key(10)] = 0.5
        HAL.levels[HAL.key(10, 1)] = 0.2
        HAL.levels[HAL.key(10, 2)] = 0.8
        m = manager()
        m.setInputVolume(0.6)
        Queue.drain()
        check(
            HAL.writes.count == 1
                && HAL.writes[0].s == kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
            "virtual master preferred and channel balance intact")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.3
        m = manager()
        HAL.devices = [10, 20]
        HAL.current = 20
        HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
        Queue.main.run()
        m.setInputVolume(0.8)
        Queue.drain()
        check(
            m.effectiveInputDeviceUID == "device-20" && m.inputVolume == nil
                && !HAL.listeners.contains(HAL.key(10)),
            "device changes during drag clear unsupported volume and the old device's listener")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.4
        m = manager()
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.main.run()
        Queue.main.run()
        HAL.inputQueue.run()
        m.setInputVolume(0.9)
        Queue.main.run()
        check(near(m.inputVolume, 0.9), "older volume result cannot undo latest drag")
        Queue.drain()
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.4
        HAL.listenerFails = true
        HAL.ignoreWrites = true
        m = manager()
        m.setInputVolume(0.9)
        Queue.drain()
        check(near(m.inputVolume, 0.4), "listener failure still reads back ignored writes")
        m.stop()
        HAL.reset()
        HAL.streamChannels[10] = [1, 3]
        for channel: UInt32 in 1...4 { HAL.levels[HAL.key(10, channel)] = 0.5 }
        m = manager()
        m.setInputVolume(0)
        Queue.drain()
        check(
            near(m.inputVolume, 0) && HAL.levels[HAL.key(10, 3)] == 0 && HAL.levels[HAL.key(10, 4)] == 0,
            "all input channels across multiple streams follow the slider")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            HAL.muteService.isMuted && HAL.silenced(10),
            "production mute falls back to zero gain")
        m.setInputVolume(0.8)
        Queue.drain()
        check(
            HAL.silenced(10) && HAL.muteService.isMuted,
            "slider preserves the active gain mute")
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(
            !HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0.5,
            "explicit unmute restores the saved gain")
        m.setInputVolume(0.8)
        Queue.drain()
        check(near(m.inputVolume, 0.8), "gain remains adjustable after unmute")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.mute[10] = 0
        m = manager()
        HAL.muteService.setMuted(true)
        Queue.drain()
        m.setInputVolume(0.8)
        Queue.drain()
        check(HAL.silenced(10), "hardware mute switch remains silent after gain gesture")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        m.stop()
        Queue.drain()
        check(
            HAL.levels[HAL.key(10)] == 0.5 && m.inputVolume == nil, "stop cancels queued volume writes")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.2
        m = manager()
        HAL.devices = [20]
        HAL.current = 20
        HAL.uids[20] = "device-10"
        HAL.levels[HAL.key(20)] = 0.7
        HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
        Queue.main.run()
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.main.run()
        HAL.inputQueue.run()
        Queue.drain()
        check(
            HAL.listeners.contains(HAL.key(20)) && near(m.inputVolume, 0.7),
            "same UID reconnect publishes new gain despite old notification")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.2
        m = manager()
        HAL.devices = [20]
        HAL.current = 20
        HAL.levels[HAL.key(20)] = 0.7
        HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
        Queue.main.run()
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.main.run()
        HAL.inputQueue.run()
        Queue.drain()
        check(
            near(m.inputVolume, 0.7),
            "different UID reconnect publishes new gain despite old notification")
        m.stop()
        HAL.reset()
        HAL.streamChannels[10] = [4]
        HAL.levels[HAL.key(10, 3)] = 0.7
        m = manager()
        check(near(m.inputVolume, 0.7), "gain on channel 3 is discovered")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10, 1)] = 0.5
        HAL.levels[HAL.key(10, 2)] = 0.7
        HAL.readOnly.insert(HAL.key(10, 2))
        m = manager()
        m.setInputVolume(0.4)
        Queue.drain()
        check(
            HAL.levels[HAL.key(10, 2)] == 0.7 && near(m.inputVolume, 0.4), "read-only channel left intact"
        )
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(-1)
        Queue.drain()
        check(near(m.inputVolume, 0), "negative volume clamped")
        m.setInputVolume(2)
        Queue.drain()
        check(near(m.inputVolume, 1), "volume above one clamped")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.main.run()
        m.stop()
        Queue.drain()
        check(m.inputVolume == nil && HAL.listeners.isEmpty, "pending read canceled by stop")
        m.start()
        Queue.drain()
        check(near(m.inputVolume, 0.5), "restart rediscovers volume")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setPreferredInputDeviceUID("missing")
        Queue.drain()
        check(
            m.preferredUnavailable && m.effectiveInputDeviceUID == "device-10"
                && near(m.inputVolume, 0.5), "missing preference uses active input")
        m.setPreferredInputDeviceUID(nil)
        Queue.drain()
        check(
            !m.preferredUnavailable && near(m.inputVolume, 0.5), "clear missing preference preserves gain"
        )
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(20)] = 0.8
        m.setPreferredInputDeviceUID("device-20")
        Queue.drain()
        check(
            HAL.current == 20 && near(m.inputVolume, 0.8), "preferred input selected with its own gain")
        m.stop()
        check(HAL.current == 10, "stop restores original input selection")

        // Audio device priority: a microphone it puts in use becomes the
        // system's own choice, so quitting leaves it there. Only a change made
        // by the saved preferred microphone is undone.
        func priorityManager() -> AudioInputDeviceManager {
            HAL.reset()
            HAL.devices = [10, 20, 30]
            HAL.levels[HAL.key(10)] = 0.5
            HAL.levels[HAL.key(20)] = 0.5
            HAL.levels[HAL.key(30)] = 0.5
            let m = manager()
            m.setInputPriorityActive(true)
            Queue.drain()
            m.setCurrentInputDeviceUID("device-20")
            Queue.drain()
            return m
        }
        m = priorityManager()
        check(HAL.current == 20, "a priority pick becomes the system input")
        m.stop()
        check(HAL.current == 20, "quitting keeps the microphone the priority list picked")
        m = priorityManager()
        m.setInputPriorityActive(false)
        Queue.drain()
        m.stop()
        check(HAL.current == 20, "turning priority off does not make quitting undo its pick")
        m = priorityManager()
        m.setInputPriorityActive(false)
        Queue.drain()
        m.setPreferredInputDeviceUID("device-30")
        Queue.drain()
        check(HAL.current == 30, "the saved preferred microphone takes over once priority is off")
        m.stop()
        check(HAL.current == 20, "quitting then goes back to the microphone the priority list picked")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.6
        m = manager()
        for _ in 0..<20 { HAL.notify(10, kAudioDevicePropertyVolumeScalar) }
        for _ in 0..<21 { Queue.main.run() }
        check(HAL.inputQueue.work.isEmpty, "superseded callback burst does not issue stale read")
        Queue.drain()
        check(
            near(m.inputVolume, 0.6) && HAL.inputQueue.work.isEmpty,
            "callback burst settles without recurring work")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.6
        HAL.readFails.insert(HAL.key(10))
        m = manager()
        check(m.inputVolume == nil, "unreadable gain hidden")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10, 0, kAudioHardwareServiceDeviceProperty_VirtualMainVolume)] = 0.6
        HAL.levels[HAL.key(10)] = 0.6
        HAL.writeFails.insert(HAL.key(10, 0, kAudioHardwareServiceDeviceProperty_VirtualMainVolume))
        m = manager()
        m.setInputVolume(0.2)
        Queue.drain()
        check(
            HAL.writes.count == 2 && HAL.levels[HAL.key(10)] == 0.2,
            "failed virtual master falls back to scalar")
        m.stop()

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0,
            "mute requested after a queued adjustment wins")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        HAL.muteService.setMuted(true)
        HAL.muteQueue.run()
        Queue.main.run()
        HAL.muteService.setMuted(false)
        HAL.muteQueue.run()
        Queue.main.run()
        Queue.drain()
        check(
            !HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0.5,
            "mute and unmute invalidate a drag from before the mute")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        HAL.afterWrite = { HAL.muteService.setMuted(true) }
        m.setInputVolume(0.8)
        Queue.drain()
        check(
            HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0,
            "mute serializes after an adjustment already writing")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        HAL.muteService.setMuted(true)
        HAL.muteService.syncWithPreferences()
        m.setInputVolume(0.8)
        Queue.drain()
        check(
            HAL.levels[HAL.key(10)] == 0 && HAL.muteService.isMuted,
            "preference sync cannot reopen a pending mute")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        HAL.writeFails.insert(HAL.key(10))
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.writeFails = []
        m.setInputVolume(0.8)
        Queue.drain()
        check(
            !HAL.muteService.isMuted && near(m.inputVolume, 0.8),
            "a failed mute does not permanently disable gain control")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        m.stop()
        m.start()
        Queue.drain()
        check(
            HAL.levels[HAL.key(10)] == 0.5 && near(m.inputVolume, 0.5),
            "stop and restart do not revive an old gain adjustment")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        HAL.current = 20
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(20)] = 0.2
        Queue.drain()
        check(HAL.writes.isEmpty, "current hardware input overrides an outdated cached selection")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        HAL.uids[10] = "replacement"
        Queue.drain()
        check(HAL.writes.isEmpty, "recycled audio object cannot receive an old gain adjustment")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        m.setPreferredInputDeviceUID("missing")
        Queue.drain()
        check(
            HAL.writes.isEmpty && near(m.inputVolume, 0.5),
            "a new preference cancels earlier adjustments even if effective input stays the same")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(.nan)
        m.setInputVolume(.infinity)
        Queue.drain()
        check(
            HAL.writes.isEmpty && near(m.inputVolume, 0.5),
            "nonfinite gain requests do not write or publish")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        HAL.afterUIDRead = { m.stop() }
        Queue.drain()
        check(
            HAL.writes.isEmpty && m.inputVolume == nil,
            "stop during hardware identity validation cancels the pending gain write")
        m.stop()

        HAL.reset()
        HAL.streamChannels[10] = []
        m = manager()
        check(m.inputVolume == nil, "zero input channels expose no gain control")
        m.stop()
        HAL.reset()
        HAL.streamReadFails = true
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        Queue.drain()
        check(near(m.inputVolume, 0.8), "master gain works even if channel discovery fails")
        m.stop()
        HAL.reset()
        HAL.streamReadFails = true
        HAL.levels[HAL.key(10, 1)] = 0.5
        m = manager()
        check(m.inputVolume == nil, "channel discovery failure does not guess channel addresses")
        m.stop()
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.readOnly.insert(HAL.key(10))
        HAL.running = [10]
        Feedback.showsMicrophone = true
        Feedback.microphone = []
        Feedback.reactions = []
        Feedback.retractions = 0
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(Feedback.messages == [text.micMutePartialHUD]
                && Feedback.microphone.isEmpty
                && Feedback.reactions.isEmpty
                && Feedback.retractions == 1,
              "a wholly refused mute warns and retracts an older island confirmation")
        check(!HAL.muteService.isMuted
                && !HAL.defaults[Preferences.micMuteActive]
                && !HAL.muteService.hasOutstandingClaims
                && HAL.muteService.inputVolumeAdjustmentLifetime != nil
                && HAL.levels[HAL.key(10)] == 0.5,
              "a wholly refused mute keeps its state off and the original gain unclaimed")
        HAL.reset()
        HAL.mute[10] = 0
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.writeFails.insert(HAL.key(10, 0, kAudioDevicePropertyMute))
        Feedback.microphone = []
        Feedback.reactions = []
        Feedback.retractions = 0
        Feedback.messages = []
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(Feedback.messages == [text.micUnmutePartialHUD]
                && Feedback.microphone.isEmpty
                && Feedback.reactions.isEmpty
                && Feedback.retractions == 1,
              "a wholly refused unmute warns without announcing that mute is off")
        check(HAL.muteService.isMuted && HAL.muteService.hasOutstandingClaims
                && HAL.defaults[Preferences.micMuteActive]
                && HAL.muteService.inputVolumeAdjustmentLifetime == nil
                && HAL.mute[10] == 1,
              "a wholly refused unmute preserves the state and claim for retry")
        HAL.writeFails = []
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(!HAL.muteService.isMuted && !HAL.muteService.hasOutstandingClaims
                && HAL.mute[10] == 0,
              "retrying a refused unmute releases the device still owned by the app")
        HAL.reset()
        HAL.mute[10] = 0
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.mute[10] = 0
        HAL.running = [10]
        HAL.writeFails.insert(HAL.key(10, 0, kAudioDevicePropertyMute))
        Feedback.microphone = []
        Feedback.retractions = 0
        Feedback.messages = []
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        check(Feedback.messages.isEmpty && Feedback.microphone.isEmpty
                && Feedback.retractions == 0,
              "a failed background reapply stays silent instead of repeating the warning")
        Feedback.showsMicrophone = false
        HAL.reset()
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(10)] = 0.5
        HAL.levels[HAL.key(20)] = 0.5
        HAL.readOnly.insert(HAL.key(20))
        HAL.running = [20]
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            Feedback.messages == [text.micMutePartialHUD] && HAL.levels[HAL.key(20)] == 0.5,
            "a microphone left open is announced instead of a plain mute")
        HAL.reset()
        HAL.devices = [10, 20]
        HAL.mute[10] = 0
        HAL.mute[20] = 0
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.writeFails.insert(HAL.key(20, 0, kAudioDevicePropertyMute))
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(
            Feedback.messages == [text.micMutedHUD, text.micUnmutePartialHUD] && HAL.mute[10] == 0 && HAL.mute[20] == 1,
            "a claimed microphone that stays muted is announced instead of a plain unmute")
        HAL.reset()
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(10)] = 0.5
        HAL.mute[20] = 1
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            Feedback.messages == [text.micMutedHUD] && HAL.silenced(10),
            "every microphone silent, one by the user, still announces a plain mute")
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(HAL.mute[20] == 1 && HAL.levels[HAL.key(10)] == 0.5,
              "unmuting leaves the microphone the user muted themselves")
        HAL.reset()
        HAL.devices = [10, 30]
        HAL.levels[HAL.key(10)] = 0.5
        HAL.aggregates = [30]
        HAL.running = [30]
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            Feedback.messages == [text.micMutedHUD] && HAL.silenced(10),
            "an aggregate with no mute or level of its own does not make the mute partial")
        HAL.reset()
        HAL.devices = [10, 40]
        HAL.levels[HAL.key(10)] = 0.5
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            Feedback.messages == [text.micMutedHUD] && HAL.silenced(10),
            "an idle microphone with no mute or level of its own does not make the mute partial")
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        Feedback.showsMicrophone = true
        Feedback.messages = []
        Feedback.reactions = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(
            Feedback.messages.isEmpty && Feedback.microphone == [true, false],
            "with Dynamic Island showing it, the switch reports there instead of a floating confirmation")
        check(Feedback.reactions == [.hush, .perk],
              "the companion hushes as the microphone mutes and perks up as it opens")
        HAL.reset()
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(10)] = 0.5
        HAL.levels[HAL.key(20)] = 0.5
        HAL.readOnly.insert(HAL.key(20))
        HAL.running = [20]
        Feedback.microphone = []
        Feedback.retractions = 0
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            Feedback.messages == [text.micMutePartialHUD] && Feedback.microphone.isEmpty,
            "a microphone left open keeps its whole warning in the floating confirmation")
        check(Feedback.retractions == 1,
              "a partial result takes back the island notice of the press before it")
        Feedback.showsMicrophone = false
        Feedback.microphone = []
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.levels[HAL.key(10, 1)] = 1
        HAL.levels[HAL.key(10, 2)] = 0.6
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(
            HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0
                && HAL.levels[HAL.key(10, 1)] == 0 && HAL.levels[HAL.key(10, 2)] == 0,
            "a gain mute lowers the main level and every channel")
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(
            HAL.levels[HAL.key(10)] == 0.5 && HAL.levels[HAL.key(10, 1)] == 1
                && HAL.levels[HAL.key(10, 2)] == 0.6,
            "a gain unmute puts back the main level and the balance between channels")
        HAL.reset()
        HAL.levels[HAL.key(10, 1)] = 0.8
        HAL.levels[HAL.key(10, 2)] = 0.4
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(
            HAL.levels[HAL.key(10, 1)] == 0.8 && HAL.levels[HAL.key(10, 2)] == 0.4,
            "a device with channel levels only keeps their balance through a gain mute")
        // What a version without saved channel levels leaves behind: the main
        // level and both channels at zero, with only the main level saved.
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0
        HAL.levels[HAL.key(10, 1)] = 0
        HAL.levels[HAL.key(10, 2)] = 0
        HAL.defaults.set(true, forKey: DefaultsKey.micMuteActive)
        HAL.defaults.set(["device-10": 0.5], forKey: DefaultsKey.micMuteSavedVolumes)
        HAL.defaults.set(["device-10"], forKey: DefaultsKey.micMuteMutedDevices)
        HAL.muteService = HAL.makeMute()
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(
            !HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0.5
                && HAL.levels[HAL.key(10, 1)] == 0.5 && HAL.levels[HAL.key(10, 2)] == 0.5,
            "an unmute after updating brings back the channels an earlier version lowered")

        // What the copy of these services never reached.
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(-1)
        check(near(m.inputVolume, 0), "the slider shows the clamped level at once")
        Queue.drain()
        HAL.levels[HAL.key(10)] = 0.3
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.drain()
        check(near(m.inputVolume, 0.3), "a change made elsewhere reaches the slider through the device's notification")
        HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
        Queue.main.run()
        m.setInputVolume(0.9)
        HAL.inputQueue.run()
        Queue.main.run()
        check(near(m.inputVolume, 0.9), "a sweep that began before a drag cannot pull the slider back")
        Queue.drain()
        m.stop()

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        m = manager()
        m.setInputVolume(0.8)
        HAL.devices = [10, 20]
        HAL.current = 20
        HAL.uids[20] = "device-10"
        HAL.uids[10] = "replacement"
        Queue.drain()
        check(!HAL.writes.contains(HAL.key(10)), "a gain change never reaches an object whose identity changed")
        m.stop()

        HAL.reset()
        HAL.devices = [10, 20]
        HAL.outputOnly = [20]
        HAL.levels[HAL.key(10)] = 0.5
        HAL.levels[HAL.key(20)] = 0.5
        m = manager()
        check(m.inputDevices.map(\.uid) == ["device-10"], "a device without input streams is not offered as a microphone")
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(HAL.levels[HAL.key(20)] == 0.5, "the mute leaves a device without input streams alone")
        HAL.muteService.setMuted(false)
        Queue.drain()
        m.stop()

        // A notification already on its way when the manager stops.
        HAL.reset()
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(10)] = 0.5
        HAL.levels[HAL.key(20)] = 0.5
        m = manager()
        m.setPreferredInputDeviceUID("device-20")
        Queue.drain()
        HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
        m.stop()
        Queue.drain()
        check(HAL.current == 10, "a notification arriving after stop changes no input")

        // Priority over a preferred microphone that was already applied.
        HAL.reset()
        HAL.devices = [10, 20, 30]
        for device: UInt32 in [10, 20, 30] { HAL.levels[HAL.key(device)] = 0.5 }
        m = manager()
        m.setPreferredInputDeviceUID("device-20")
        Queue.drain()
        m.setInputPriorityActive(true)
        Queue.drain()
        m.stop()
        check(HAL.current == 20, "with priority on, quitting keeps the input even after a preferred microphone")
        HAL.reset()
        HAL.devices = [10, 20, 30]
        for device: UInt32 in [10, 20, 30] { HAL.levels[HAL.key(device)] = 0.5 }
        m = manager()
        m.setPreferredInputDeviceUID("device-20")
        Queue.drain()
        m.setInputPriorityActive(true)
        Queue.drain()
        m.setPreferredInputDeviceUID("device-30")
        Queue.drain()
        check(HAL.current == 30 && HAL.defaults.string(forKey: DefaultsKey.preferredInputDevice) == "device-20",
              "with priority on, the picker picks the input and keeps the saved preferred microphone")
        m.setInputPriorityActive(false)
        Queue.drain()
        m.stop()
        check(HAL.current == 30, "a priority pick replaces where an earlier preferred microphone goes back to")

        // The mute's own bookkeeping.
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(HAL.defaults.bool(forKey: DefaultsKey.micMuteActive), "a mute is saved for the next launch")
        HAL.muteService.setMuted(false)
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        check(!HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0.5,
              "a preference sync during an unmute does not mute again")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        HAL.muteService.setMuted(false)
        Queue.drain()
        check(Feedback.messages == [text.micUnmutedHUD] && HAL.levels[HAL.key(10)] == 0.5,
              "a quick double press announces only the state it ends in")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.muteService.setMuted(true)
        HAL.muteService.unmuteForTeardown()
        Queue.drain()
        check(!HAL.muteService.isMuted && !HAL.defaults.bool(forKey: DefaultsKey.micMuteActive)
                && HAL.levels[HAL.key(10)] == 0.5,
              "a teardown outlasts a mute still in flight")

        HAL.reset()
        HAL.devices = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.devices = [10]
        HAL.levels[HAL.key(10)] = 0.5
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        check(!HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0.5,
              "a mute that reached no microphone is dropped")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.defaults.set(true, forKey: DefaultsKey.micMuteActive)
        HAL.muteService = HAL.makeMute()
        m = manager()
        m.setInputVolume(0.8)
        Queue.drain()
        check(!HAL.writes.contains(HAL.key(10)), "a mute saved by the last run blocks gain changes before it is applied")
        m.stop()

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.devices = []
        HAL.defaults.set(false, forKey: AppFeature.micMute.availabilityKey)
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        let system = AudioObjectID(kAudioObjectSystemObject)
        let devicesChanged = Key(system, AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices,
                                                                    mScope: kAudioObjectPropertyScopeGlobal,
                                                                    mElement: kAudioObjectPropertyElementMain))
        check(HAL.listeners.contains(devicesChanged),
              "disabling mic mute keeps device discovery until an unplugged microphone is restored")
        HAL.devices = [10]
        HAL.notify(system, kAudioHardwarePropertyDevices)
        Queue.drain()
        check(HAL.levels[HAL.key(10)] == 0.5 && !HAL.muteService.hasOutstandingClaims && HAL.listeners.isEmpty,
              "a claimed microphone regains its volume on reconnection with the feature disabled")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.ignoreWrites = true
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(!(HAL.defaults.stringArray(forKey: DefaultsKey.micMuteMutedDevices) ?? []).contains("device-10"),
              "a driver that ignores the level is not recorded as muted")
        HAL.reset()
        HAL.mute[10] = 0
        HAL.ignoreWrites = true
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(!(HAL.defaults.stringArray(forKey: DefaultsKey.micMuteMutedDevices) ?? []).contains("device-10"),
              "a mute switch that does not move is not recorded as muted")
        HAL.reset()
        HAL.mute[10] = 0
        HAL.levels[HAL.key(10)] = 0.5
        HAL.readOnly.insert(HAL.key(10, 0, kAudioDevicePropertyMute))
        HAL.muteService.setMuted(true)
        Queue.drain()
        check(HAL.mute[10] == 0 && HAL.levels[HAL.key(10)] == 0,
              "a mute switch that cannot be written falls back to the level")

        let legacyFirstMute = HAL.key(10, 1, kAudioDevicePropertyMute)
        for mainMute in [UInt32(0), 1] {
            HAL.reset()
            HAL.mute[10] = mainMute
            HAL.levels[HAL.key(10, 1)] = 0
            HAL.levels[HAL.key(10, 2)] = 0.5
            HAL.muteElements[legacyFirstMute] = 1
            HAL.defaults.set(true, forKey: DefaultsKey.micMuteActive)
            HAL.defaults.set(["device-10"], forKey: DefaultsKey.micMuteMutedDevices)
            HAL.muteService = HAL.makeMute()
            HAL.muteService.syncWithPreferences()
            Queue.drain()
            HAL.muteService.setMuted(false)
            Queue.drain()
            check(HAL.mute[10] == 0 && HAL.levels[HAL.key(10, 2)] == 0.5
                    && HAL.levels[HAL.key(10, 1)] == 0 && HAL.muteElements[legacyFirstMute] == 1
                    && !HAL.muteService.hasOutstandingClaims,
                  "a legacy switch mute preserves the channel mix even if another client already released the switch")
        }

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.devices = [10, 20]
        HAL.levels[HAL.key(20)] = 0.5
        HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
        Queue.drain()
        check(HAL.levels[HAL.key(20)] == 0, "a microphone that arrives while muted is muted as it appears")
        HAL.defaults.set(false, forKey: AppFeature.micMute.availabilityKey)
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        check(!HAL.muteService.isMuted && HAL.levels[HAL.key(10)] == 0.5 && HAL.levels[HAL.key(20)] == 0.5,
              "switching the feature off gives every microphone its level back")

        HAL.reset()
        HAL.mute[10] = 0
        HAL.levels[HAL.key(10)] = 0
        HAL.defaults.set(0.625, forKey: DefaultsKey.micMuteSavedVolume)
        HAL.defaults.set(["device-10"], forKey: DefaultsKey.micMuteMutedDevices)
        HAL.muteService = HAL.makeMute()
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        check(HAL.levels[HAL.key(10)] == 0.625 && !HAL.muteService.hasOutstandingClaims,
              "a zeroed legacy gain mute still uses its saved fallback when the main switch is off")

        HAL.reset()
        HAL.mute[10] = 1
        HAL.levels[HAL.key(10)] = 0
        HAL.muteElements[legacyFirstMute] = 1
        HAL.defaults.set(["device-10"], forKey: DefaultsKey.micMuteMutedDevices)
        HAL.muteService = HAL.makeMute()
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        check(HAL.mute[10] == 0 && HAL.levels[HAL.key(10)] == 0 && HAL.muteElements[legacyFirstMute] == 1
                && !HAL.muteService.hasOutstandingClaims,
              "a pending legacy unmute restores only the claimed main switch when the microphone returns")

        func changed(_ device: UInt32) {
            HAL.notify(device, kAudioDevicePropertyVolumeScalar)
            Queue.drain()
        }

        HAL.reset()
        HAL.now = 20
        HAL.virtual = [10]
        HAL.levels[HAL.key(10)] = 1
        HAL.muteService.setMuted(true)
        Queue.drain()
        for _ in 0..<10 {
            HAL.levels[HAL.key(10)] = 1
            changed(10)
        }
        check(HAL.writes.filter { $0 == HAL.key(10) }.count == 3,
              "a virtual driver that resets after successful readback cannot loop on its own notifications")
        HAL.now += 0.25
        HAL.muteQueue.runTimers()
        Queue.drain()
        check(HAL.levels[HAL.key(10)] == 0, "a virtual driver that recovers without notifying is silenced")
        HAL.muteService.setMuted(false)
        Queue.drain()
        HAL.now += 1
        HAL.muteQueue.runTimers()
        Queue.drain()
        check(HAL.levels[HAL.key(10)] == 1, "an explicit unmute cancels a pending virtual driver retry")

        HAL.reset()
        HAL.now = 30
        HAL.virtual = [10]
        HAL.levels[HAL.key(10)] = 1
        HAL.muteService.setMuted(true)
        Queue.drain()
        for _ in 0..<3 {
            HAL.levels[HAL.key(10)] = 1
            changed(10)
        }
        let runningKey = HAL.key(10, 0, kAudioDevicePropertyDeviceIsRunningSomewhere,
                                 scope: kAudioObjectPropertyScopeGlobal)
        check(HAL.listeners.contains(runningKey) && HAL.muteService.retryDeadline != nil,
              "a virtual driver in backoff keeps its recording-start listener")
        HAL.listenerAdds = []
        HAL.listenerRemovals = []
        HAL.running = [10]
        HAL.notify(10, kAudioDevicePropertyDeviceIsRunningSomewhere)
        Queue.drain()
        for _ in 0..<5 {
            HAL.levels[HAL.key(10)] = 1
            changed(10)
            check(HAL.levels[HAL.key(10)] == 0, "a recording virtual input is immediately silenced")
        }
        check(HAL.muteService.retryDeadline == nil,
              "starting capture bypasses a previously idle virtual input's backoff")
        check(HAL.listenerAdds.isEmpty && HAL.listenerRemovals == [runningKey],
              "leaving idle-only backoff removes only the recording-start listener")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.muteService.setMuted(true)
        Queue.drain()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.afterWrite = { HAL.levels[HAL.key(10)] = 0.5 }
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.drain()
        check(HAL.listeners.contains(HAL.key(10)),
              "a gain raised again right after the re-mute keeps the microphone watched")

        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.muteService.setMuted(true)
        Queue.drain()
        for _ in 0..<5 { HAL.notify(10, kAudioDevicePropertyVolumeScalar) }
        check(Queue.main.work.count == 1, "a burst of device changes is answered by one handoff")
        Queue.drain()
        let service = HAL.muteService
        HAL.levels[HAL.key(10)] = 0.5
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.main.run()
        check(Queue.main.work.isEmpty && HAL.muteQueue.work.count == 1,
              "the first callback queues an audio sweep immediately, without a mute delay")
        // Let main handle each arrival separately while the audio queue is busy.
        for _ in 0..<8 {
            HAL.notify(10, kAudioDevicePropertyVolumeScalar)
            Queue.main.run()
        }
        check(HAL.muteQueue.work.count == 1,
              "a busy audio queue never accumulates additional listener sweeps")
        HAL.muteQueue.run()
        HAL.levels[HAL.key(10)] = 0.75
        Queue.drain()
        check(HAL.levels[HAL.key(10)] == 0 && HAL.muteQueue.work.isEmpty,
              "one trailing sweep covers changes the busy sweep missed")

        HAL.writeFails.insert(HAL.key(10))
        Feedback.messages = []
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        service.setMuted(false)
        Queue.main.run()
        service.syncWithPreferences()
        Queue.drain()
        check(Feedback.messages == [text.micUnmutePartialHUD] && service.isMuted && service.hasOutstandingClaims,
              "an older device notification or preference sync cannot hide a failed manual unmute")
        HAL.writeFails = []
        service.setMuted(false)
        Queue.drain()
        check(!service.isMuted && HAL.levels[HAL.key(10)] == 0.5,
              "a later manual retry restores the original input gain")

        HAL.reset()
        let stopped = HAL.muteService
        HAL.levels[HAL.key(10)] = 0.65
        HAL.mute[20] = 1
        HAL.devices = [10, 20]
        stopped.toggle()
        stopped.toggle()
        Feedback.messages = []
        let pendingCallbacks = HAL.procs
        stopped.unmuteForTeardown()
        check(HAL.muteQueue.work.isEmpty && HAL.levels[HAL.key(10)] == 0.65 && HAL.mute[20] == 1,
              "teardown drains a queued mute and unmute without opening a user-muted input")
        // A delivery already in flight when teardown unregistered its listener.
        var anyChange = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyVolumeScalar,
                                                   mScope: kAudioObjectPropertyScopeGlobal, mElement: 0)
        for (key, registered) in pendingCallbacks {
            for (proc, client) in registered { _ = proc(key.d, 1, &anyChange, client) }
        }
        Queue.drain()
        check(HAL.listeners.isEmpty && !stopped.isMuted && Feedback.messages.isEmpty,
              "old callbacks cannot publish, remute or reinstall listeners after teardown")

        HAL.reset()
        let removed = HAL.muteService
        HAL.levels[HAL.key(10)] = 0.6
        removed.setMuted(true)
        Queue.drain()
        HAL.devices = []
        let systemCallbacks = HAL.procs.filter { $0.key.d == AudioObjectID(kAudioObjectSystemObject) }
        removed.unmuteForTeardown()
        var lateDevicesChanged = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices,
                                                        mScope: kAudioObjectPropertyScopeGlobal, mElement: 0)
        for (_, registered) in systemCallbacks {
            for (proc, client) in registered {
                _ = proc(AudioObjectID(kAudioObjectSystemObject), 1, &lateDevicesChanged, client)
            }
        }
        Queue.drain()
        check(removed.hasOutstandingClaims && HAL.listeners.isEmpty,
              "a late HAL callback for an absent claim cannot reinstall listeners after teardown")

        // Change the device list after a manual unmute's sweep but before it
        // can publish on main, with a topology callback delivered first.
        HAL.reset()
        HAL.levels[HAL.key(10)] = 0.5
        HAL.levels[HAL.key(20)] = 0.75
        let pending = HAL.muteService
        HAL.devices = [10, 20]
        pending.setMuted(true)
        Queue.drain()
        HAL.devices = [10]
        pending.setMuted(false)
        HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
        Queue.main.run()
        check(HAL.defaults.bool(forKey: DefaultsKey.micMuteActive) && HAL.muteQueue.work.count == 1,
              "a device change during a manual request cannot queue the stale persisted state")
        HAL.muteQueue.run()
        HAL.devices = [10, 20]
        Queue.drain()
        check(!pending.isMuted
                && !HAL.defaults.bool(forKey: DefaultsKey.micMuteActive)
                && HAL.levels[HAL.key(10)] == 0.5
                && HAL.levels[HAL.key(20)] == 0.75,
              "the requested unmute reaches a device that arrives before publication")

        runCoalescedReconnectTests(suite)
        runMuteListenerTests(suite)
        runMuteRecoveryTests(suite)
        runCallAppUnmuteTests(suite)
    }

    private static func runCoalescedReconnectTests(_ suite: TestSuite) {
        let devicesChanged = HAL.key(AudioObjectID(kAudioObjectSystemObject), 0, kAudioHardwarePropertyDevices,
                                     scope: kAudioObjectPropertyScopeGlobal)
        let gain = HAL.key(10)
        for separateDisconnectNotice in [false, true] {
            HAL.reset()
            HAL.defaults.set(true, forKey: DefaultsKey.micMuteFollowCallApps)
            HAL.levels[gain] = 0.625
            let service = HAL.muteService
            service.setMuted(true)
            Queue.drain()
            let original = HAL.listeners
            let inputListeners = original.filter { $0.d == 10 }
            HAL.listenerAdds = []
            HAL.listenerRemovals = []

            HAL.devices = []
            HAL.dropListeners(forDevice: 10)
            if separateDisconnectNotice { _ = HAL.notifyIfRegistered(devicesChanged) }
            HAL.devices = [10]
            HAL.levels[gain] = 0.8
            let ownPID = ProcessInfo.processInfo.processIdentifier
            HAL.processes = [(100, ownPID == 4242 ? 4243 : 4242, true, [10])]
            _ = HAL.notifyIfRegistered(devicesChanged)
            Queue.drain()
            suite.expect(service.isMuted && HAL.levels[gain] == 0 && HAL.listeners == original,
                         "a same-ID reconnect between inventory reads is silenced even while captured")
            suite.expect(Set(HAL.listenerAdds) == inputListeners && HAL.listenerAdds.count == inputListeners.count
                         && Set(HAL.listenerRemovals) == inputListeners && HAL.listenerRemovals.count == inputListeners.count,
                         "an ambiguous device list renews each input listener once and keeps the system listeners")

            HAL.processes = []
            HAL.levels[gain] = 0.8
            _ = HAL.notifyIfRegistered(gain)
            Queue.drain()
            suite.expect(HAL.levels[gain] == 0 && HAL.listenerAdds.count == inputListeners.count
                         && HAL.listenerRemovals.count == inputListeners.count,
                         "the first gain change after reconnect is caught without replacing listeners again")
            service.setMuted(false)
            Queue.drain()
            suite.expect(!service.isMuted && HAL.levels[gain] == 0.625 && HAL.listeners.isEmpty,
                         "explicit unmute restores the level from before the headset disconnected")
        }
    }

    private static func runMuteListenerTests(_ suite: TestSuite) {
        func notify(_ key: Key) {
            suite.expect(HAL.notifyIfRegistered(key), "the HAL delivers this change to a registered listener")
            Queue.drain()
        }
        func expectCalls(_ message: String, adding: Set<Key> = [], removing: Set<Key> = []) {
            suite.expect(Set(HAL.listenerAdds) == adding && HAL.listenerAdds.count == adding.count
                         && Set(HAL.listenerRemovals) == removing && HAL.listenerRemovals.count == removing.count,
                         message)
            HAL.listenerAdds = []
            HAL.listenerRemovals = []
        }

        HAL.reset()
        let system = AudioObjectID(kAudioObjectSystemObject)
        let global = kAudioObjectPropertyScopeGlobal
        let devicesChanged = HAL.key(system, 0, kAudioHardwarePropertyDevices, scope: global)
        let restarted = HAL.key(system, 0, kAudioHardwarePropertyServiceRestarted, scope: global)
        let defaultInput = HAL.key(system, 0, kAudioHardwarePropertyDefaultInputDevice, scope: global)
        let controlsChanged = HAL.key(10, 0, kAudioObjectPropertyControlList, scope: global)
        let gain = HAL.key(10)
        let channelSwitch = HAL.key(10, 1, kAudioDevicePropertyMute)
        let thirdChannel = HAL.key(10, 3)
        let headset = HAL.key(20)
        HAL.levels[gain] = 0.5
        HAL.muteElements[channelSwitch] = 0
        HAL.muteService.setMuted(true)
        Queue.drain()
        let original = HAL.listeners
        let expected: Set<Key> = [devicesChanged, restarted, defaultInput,
                                  controlsChanged, HAL.key(10, 0, kAudioDevicePropertyStreamConfiguration),
                                  HAL.key(10, 0, kAudioDevicePropertyStreams),
                                  HAL.key(10, 0, kAudioDevicePropertyDeviceIsAlive, scope: global),
                                  HAL.key(10, 0, kAudioDevicePropertyDeviceHasChanged, scope: global),
                                  gain, channelSwitch]
        suite.expect(original == expected, "mute watches topology and only the controls present on the physical input")
        expectCalls("the first mute installs each listener once", adding: original)

        HAL.levels[gain] = 0.8
        notify(gain)
        suite.expect(HAL.levels[gain] == 0, "the next gain notification still silences a physical microphone")
        expectCalls("re-muting gain keeps existing listeners")

        HAL.muteElements[channelSwitch] = nil
        HAL.failedListenerRemovals = [channelSwitch]
        notify(gain)
        suite.expect(HAL.listeners == original && HAL.listenerAdds.isEmpty
                     && Set(HAL.listenerRemovals) == [channelSwitch],
                     "a temporary removal error leaves other registrations intact")
        HAL.listenerRemovals = []
        HAL.failedListenerRemovals = []
        notify(gain)
        suite.expect(HAL.listeners == original.subtracting([channelSwitch]),
                     "an unavailable switch is no longer watched")
        expectCalls("a failed removal is retried on the next reconciliation", removing: [channelSwitch])
        HAL.muteElements[channelSwitch] = 1
        notify(gain)
        suite.expect(HAL.listeners == original, "a switch that returns on the same channel is watched again")
        expectCalls("a gain callback registers only the returning switch", adding: [channelSwitch])

        HAL.readFails.insert(devicesChanged)
        notify(devicesChanged)
        suite.expect(HAL.listeners == original, "a failed device-list read preserves the active registrations")
        expectCalls("a failed device-list read does not detach the last known input")
        HAL.readFails.remove(devicesChanged)
        let inputListeners = original.filter { $0.d == 10 }
        HAL.devices = []
        notify(devicesChanged)
        suite.expect(HAL.listeners == original.subtracting(inputListeners),
                     "the system stays watched with no inputs present")
        expectCalls("removing the last input clears its registrations", removing: inputListeners)
        HAL.devices = [10]
        notify(devicesChanged)
        suite.expect(HAL.listeners == original, "the same UID and object ID can return after a real disconnect")
        expectCalls("the returning input regains each of its registrations", adding: inputListeners)

        HAL.devices = [10, 20]
        HAL.streamChannels[10] = [3]
        HAL.levels[thirdChannel] = 0.5
        HAL.levels[headset] = 0.75
        notify(devicesChanged)
        let expanded = HAL.listeners
        suite.expect(original.isSubset(of: expanded) && expanded.contains(thirdChannel) && expanded.contains(headset),
                     "an arriving headset and an additional input channel are watched")
        let expandedInputListeners = expanded.filter { $0.d != system }
        expectCalls("a device arrival renews existing input listeners once and registers the new controls",
                    adding: expandedInputListeners, removing: inputListeners)

        notify(controlsChanged)
        let microphoneListeners = expanded.filter { $0.d == 10 }
        expectCalls("a control-list notification renews each listener on the affected input exactly once",
                    adding: microphoneListeners, removing: microphoneListeners)
        let sweepsAfterRenewal = HAL.muteService.applyGeneration
        for _ in 0..<5 { notify(headset) }
        suite.expect(HAL.muteService.applyGeneration == sweepsAfterRenewal + 5 && HAL.listeners == expanded,
                     "each gain notification after renewal settles in one sweep")
        expectCalls("repeated gain notifications between device-list changes keep the renewed listeners")

        let uid = HAL.key(10, 0, kAudioDevicePropertyDeviceUID, scope: global)
        let streams = HAL.key(10, 0, kAudioDevicePropertyStreams)
        let layout = HAL.key(10, 0, kAudioDevicePropertyStreamConfiguration)
        let unreadable: [(label: String, data: Set<Key>, size: Set<Key>)] = [
            ("device UID", [uid], []), ("input streams", [], [streams]),
            ("channel layout size", [], [layout]), ("channel layout", [layout], []),
        ]
        for failure in unreadable {
            HAL.readFails = failure.data
            HAL.sizeReadFails = failure.size
            HAL.levels[headset] = 0.8
            notify(headset)
            suite.expect(HAL.listeners == expanded && HAL.levels[headset] == 0,
                         "unreadable \(failure.label) preserves the high channel and enforces mute on the other input")
            expectCalls("unreadable \(failure.label) keeps the last known registrations")
            HAL.readFails = []
            HAL.sizeReadFails = []
            HAL.levels[thirdChannel] = 0.8
            if HAL.listeners.contains(thirdChannel) { notify(thirdChannel) }
            suite.expect(HAL.levels[thirdChannel] == 0,
                         "the third channel is silenced on its next gain change after \(failure.label) recovers")
            expectCalls("recovered \(failure.label) needs no new registrations")
        }

        HAL.devices = [10]
        HAL.streamChannels[10] = [2]
        HAL.levels[thirdChannel] = nil
        notify(devicesChanged)
        suite.expect(HAL.listeners == original, "departed inputs and channels lose their listeners")
        expectCalls("a device departure removes old input listeners and registers the remaining controls once",
                    adding: inputListeners, removing: expandedInputListeners)

        HAL.uids[10] = "replacement input"
        HAL.levels[gain] = 0.625
        HAL.failedListenerRemovals = [gain]
        notify(devicesChanged)
        suite.expect(HAL.listeners == original && HAL.listenerRemovals.contains(gain)
                     && !HAL.listenerAdds.contains(gain),
                     "a replacement waits for the old registration at the same address to be removed")
        HAL.listenerRemovals.removeAll { $0 == gain }
        let renewed = inputListeners.subtracting([gain])
        expectCalls("a reused audio object ID renews the other registrations on that input",
                    adding: renewed, removing: renewed)
        HAL.failedListenerRemovals = []
        HAL.failedListenerKeys = [gain]
        notify(defaultInput)
        suite.expect(HAL.listenerAdds.contains(gain) && HAL.listeners == original.subtracting([gain]),
                     "a failed registration on a replacement input is kept available for retry")
        HAL.listenerAdds.removeAll { $0 == gain }
        expectCalls("the replacement removes the old registration as soon as the HAL is ready", removing: [gain])
        HAL.failedListenerKeys = []
        notify(defaultInput)
        suite.expect(HAL.listeners == original, "the replacement regains its previously unavailable listener")
        expectCalls("only the failed registration is retried", adding: [gain])

        suite.expect(HAL.restartAudioService(), "the reset reaches a registered system listener")
        Queue.drain()
        suite.expect(HAL.listeners == original && Set(HAL.listenerAdds) == original
                     && HAL.listenerAdds.count == original.count,
                     "a restarted audio service regains every listener even with unchanged IDs and UIDs")
        HAL.listenerAdds = []
        HAL.listenerRemovals = []
        HAL.levels[gain] = 0.8
        notify(gain)
        suite.expect(HAL.levels[gain] == 0, "gain is silenced on the first callback after an audio reset")
        expectCalls("a gain callback after restart keeps the rebuilt registrations")

        HAL.muteService.unmuteForTeardown()
        Queue.drain()
        suite.expect(HAL.listeners.isEmpty && HAL.levels[gain] == 0.625,
                     "teardown restores the replacement's own gain and clears all listeners")
        expectCalls("teardown removes each remaining listener once", removing: original)
    }

    private static func runMuteRecoveryTests(_ suite: TestSuite) {
        let system = AudioObjectID(kAudioObjectSystemObject)
        let global = kAudioObjectPropertyScopeGlobal
        let reset = HAL.key(system, 0, kAudioHardwarePropertyServiceRestarted, scope: global)
        let devicesChanged = HAL.key(system, 0, kAudioHardwarePropertyDevices, scope: global)
        let gain = HAL.key(10)
        let uid = HAL.key(10, 0, kAudioDevicePropertyDeviceUID, scope: global)
        let streams = HAL.key(10, 0, kAudioDevicePropertyStreams)
        let alive = HAL.key(10, 0, kAudioDevicePropertyDeviceIsAlive, scope: global)
        func notify(_ key: Key) {
            suite.expect(HAL.notifyIfRegistered(key), "recovery is triggered by a registered property listener")
            Queue.drain()
        }
        func startMute() -> MicMuteService {
            HAL.reset()
            HAL.levels[gain] = 0.625
            let service = HAL.muteService
            service.setMuted(true)
            return service
        }

        for publishFirst in [false, true] {
            let service = startMute()
            HAL.muteQueue.serial.sync {}
            if publishFirst { Queue.drain() }
            suite.expect(HAL.levels[gain] == 0 && service.isMuted == publishFirst && service.hasOutstandingClaims,
                         "the first mute has saved the input's level before the service resets")
            HAL.devices = []
            suite.expect(HAL.restartAudioService(), "a successful first mute is already subscribed to service resets")
            Queue.drain()
            suite.expect(service.isMuted && service.hasOutstandingClaims
                         && HAL.defaults.bool(forKey: DefaultsKey.micMuteActive),
                         "an empty post-reset inventory preserves a successful mute and its original claim")
            HAL.devices = [10]
            HAL.levels[gain] = 0.8
            notify(devicesChanged)
            suite.expect(service.isMuted && HAL.levels[gain] == 0, "the returning device is silenced after reset")
            service.setMuted(false)
            Queue.drain()
            suite.expect(!service.isMuted && HAL.levels[gain] == 0.625 && !service.hasOutstandingClaims,
                         "only an explicit unmute restores the level saved before the reset")
        }

        HAL.reset()
        HAL.failedListenerKeys = [reset]
        HAL.levels[gain] = 0.625
        let initial = HAL.muteService
        initial.setMuted(true)
        HAL.muteQueue.serial.sync {}
        suite.expect(!HAL.restartAudioService(), "the HAL cannot deliver a reset when its first registration fails")
        HAL.failedListenerKeys = []
        Queue.drain()
        HAL.levels[gain] = 0.8
        notify(gain)
        suite.expect(initial.isMuted && HAL.levels[gain] == 0 && HAL.listeners.contains(reset),
                     "a missed reset during the first mute cannot leave a cached but dead gain listener")

        for changed in [streams, alive] {
            let service = startMute()
            Queue.drain()
            if changed == streams { HAL.inputsWithoutStreams = [10] } else { HAL.inactiveDevices = [10] }
            notify(changed)
            HAL.inputsWithoutStreams = []
            HAL.inactiveDevices = []
            HAL.levels[gain] = 0.8
            notify(changed)
            suite.expect(service.isMuted && HAL.levels[gain] == 0 && HAL.listeners.contains(gain),
                         "a listed device that regains streams or becomes alive reopens no microphone")
        }

        let service = startMute()
        Queue.drain()
        let inputListeners = HAL.listeners.filter { $0.d == 10 }
        HAL.devices.append(20)
        HAL.levels[HAL.key(20)] = 0.75
        HAL.readFails = [uid]
        HAL.failedListenerKeys = inputListeners
        HAL.listenerRemovals = []
        notify(devicesChanged)
        suite.expect(inputListeners.isSubset(of: HAL.listeners) && inputListeners.isDisjoint(with: HAL.listenerRemovals),
                     "partial discovery preserves live listeners on an input that cannot accept new registrations")
        HAL.readFails = []
        HAL.failedListenerKeys = []
        HAL.listenerAdds = []
        HAL.levels[gain] = 0.8
        notify(gain)
        suite.expect(service.isMuted && HAL.levels[gain] == 0 && inputListeners.isSubset(of: HAL.listeners)
                     && Set(HAL.listenerRemovals) == inputListeners && Set(HAL.listenerAdds) == inputListeners,
                     "the preserved gain listener triggers mute and deferred renewal once the input is readable")

        let failures: [(label: String, data: Set<Key>, size: Set<Key>)] = [
            ("UID", [uid], []), ("input streams", [], [streams]), ("device list", [devicesChanged], []),
        ]
        for failure in failures {
            HAL.reset()
            HAL.now = 10
            let service = HAL.muteService
            HAL.levels[gain] = 0.625
            service.setMuted(true)
            Queue.drain()
            // A cancelled check here is one whose generation has moved on;
            // it is dropped from the queue the next time timers run.
            func hasTimer() -> Bool { !HAL.muteQueue.delayed.isEmpty }
            func tick() {
                HAL.now += 1
                HAL.muteQueue.runTimers()
                Queue.drain()
            }
            HAL.readFails = failure.data
            HAL.sizeReadFails = failure.size
            HAL.levels[gain] = 0.8
            suite.expect(HAL.restartAudioService(), "reset reaches the HAL client before delayed discovery")
            Queue.drain()
            suite.expect(service.isMuted && hasTimer(), "an unreadable post-reset \(failure.label) schedules recovery")
            tick()
            HAL.readFails = []
            HAL.sizeReadFails = []
            for _ in 0..<5 where hasTimer() { tick() }
            suite.expect(HAL.levels[gain] == 0 && HAL.listeners.contains(gain) && !hasTimer(),
                         "the timer alone recovers the \(failure.label), enforces mute and stops")

            HAL.readFails = failure.data
            HAL.sizeReadFails = failure.size
            suite.expect(HAL.restartAudioService(), "the recovered system listener receives a later reset")
            Queue.drain()
            var attempts = 0
            for _ in 0..<8 where hasTimer() {
                attempts += 1
                tick()
            }
            suite.expect((1...5).contains(attempts) && !hasTimer() && service.isMuted,
                         "persistently unreadable \(failure.label) cannot poll forever or cancel the mute")
        }
    }

    /// "Allow call apps to unmute the microphone": while the mute is on, a
    /// microphone that reopens while another app records from it ends the
    /// mute, and nothing else does.
    private static func runCallAppUnmuteTests(_ suite: TestSuite) {
        let text = L10n.shared.s
        let microphone = HAL.key(10)
        let secondInput = HAL.key(20)
        let devicesChanged = HAL.key(AudioObjectID(kAudioObjectSystemObject), 0, kAudioHardwarePropertyDevices,
                                     scope: kAudioObjectPropertyScopeGlobal)
        let ownPID = ProcessInfo.processInfo.processIdentifier
        let callPID: Int32 = ownPID == 4242 ? 4243 : 4242
        func prepare(_ followCalls: Bool? = true) {
            HAL.reset()
            if let followCalls {
                HAL.defaults.set(followCalls, forKey: DefaultsKey.micMuteFollowCallApps)
            }
            HAL.levels[microphone] = 0.5
        }
        func mute() {
            HAL.muteService.setMuted(true)
            Queue.drain()
            Feedback.messages = []
        }
        func record(_ device: UInt32 = 10) {
            HAL.processes = [(object: 100, pid: callPID, recording: true, devices: [device])]
        }
        func notify(_ device: UInt32 = 10, selector: AudioObjectPropertySelector = kAudioDevicePropertyVolumeScalar) {
            HAL.notify(device, selector)
            Queue.drain()
        }
        func topologyChanged() {
            HAL.notify(AudioObjectID(kAudioObjectSystemObject), kAudioHardwarePropertyDevices)
            Queue.drain()
        }
        func resetAudioService() {
            suite.expect(HAL.restartAudioService(), "the in-flight reset reaches the registered callback")
        }

        for preference: Bool? in [nil, false] {
            prepare(preference)
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            HAL.levels[microphone] = 0.7
            notify()
            suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0
                            && HAL.levels[secondInput] == 0 && HAL.processListReads == 0
                            && Feedback.messages.isEmpty,
                         "the default and disabled settings hold the global mute during another app's capture")
        }

        for handleResetOnMainFirst in [false, true] {
            prepare()
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            mute()
            let service = HAL.muteService
            HAL.notify(10, kAudioDevicePropertyVolumeScalar)
            Queue.main.run()
            suite.expect(!HAL.muteQueue.work.isEmpty,
                         "the call-following sweep is on the audio queue before the service reset")

            // The restarted service reuses the same IDs and UIDs. The old
            // sweep must not treat these new values as a call app unmuting.
            HAL.levels[microphone] = 0.7
            record()
            HAL.writes = []
            resetAudioService()
            if handleResetOnMainFirst { Queue.main.run() }
            HAL.muteQueue.run()
            Queue.drain()
            suite.expect(service.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                         && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "a queued pre-reset sweep cannot release either microphone across an audio restart")
            HAL.levels[microphone] = 0.7
            notify()
            suite.expect(!service.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[secondInput] == 0.75,
                         "a fresh unmute by the recording app still restores both inputs after reset")
        }

        prepare()
        mute()
        record()
        HAL.levels[microphone] = 0.7
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.main.run()
        HAL.muteQueue.run()
        suite.expect(HAL.levels[microphone] == 0.5 && !HAL.muteService.hasOutstandingClaims,
                     "the call's unmute restores the saved gain before publication")
        resetAudioService()
        Queue.drain()
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5,
                     "a reset after the call's committed unmute keeps the microphone open")

        prepare(false)
        mute()
        record()
        HAL.levels[microphone] = 0.7
        HAL.defaults.set(true, forKey: DefaultsKey.micMuteFollowCallApps)
        HAL.muteService.syncWithPreferences()
        Queue.drain()
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && Feedback.messages.isEmpty,
                     "enabling call following during mute establishes the quiet input before accepting changes")
        HAL.levels[microphone] = 0.7
        notify()
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                        && Feedback.messages == [text.micUnmutedHUD],
                     "the next click is followed after changing the preference during an active mute")

        for switchOnly in [false, true] {
            prepare()
            HAL.mute[10] = 0
            let priorLifetime = HAL.muteService.inputVolumeAdjustmentLifetime
            mute()
            record()
            notify()
            suite.expect(HAL.processListReads == 0 && HAL.mute[10] == 1 && HAL.levels[microphone] == 0,
                         "a microphone that is still quiet does not need a process-list lookup")
            if switchOnly {
                HAL.mute[10] = 0
                notify(selector: kAudioDevicePropertyMute)
            } else {
                HAL.levels[microphone] = 0.7
                notify()
            }
            suite.expect(!HAL.muteService.isMuted
                            && !HAL.defaults.bool(forKey: DefaultsKey.micMuteActive)
                            && HAL.levels[microphone] == 0.5 && HAL.mute[10] == 0
                            && Feedback.messages == [text.micUnmutedHUD],
                         "with call following enabled, a gain change or switch release restores the saved controls")
            var staleGainApplied = false
            var currentGainApplied = false
            if let priorLifetime {
                HAL.muteService.withUnmutedInput(lifetime: priorLifetime) { staleGainApplied = true }
            }
            if let restoredLifetime = HAL.muteService.inputVolumeAdjustmentLifetime {
                HAL.muteService.withUnmutedInput(lifetime: restoredLifetime) { currentGainApplied = true }
            }
            suite.expect(priorLifetime != nil && !staleGainApplied && currentGainApplied,
                         "following a call releases gain adjustment with a new lifetime")
            mute()
            suite.expect(HAL.muteService.isMuted && HAL.mute[10] == 1 && HAL.levels[microphone] == 0,
                         "the shortcut can mute again after following a call app")
        }

        let otherProcesses: [(String, [(object: UInt32, pid: Int32, recording: Bool, devices: [UInt32])])] = [
            ("nobody", []),
            ("this app", [(object: 100, pid: ownPID, recording: true, devices: [10])]),
            ("an idle app", [(object: 100, pid: callPID, recording: false, devices: [10])]),
            ("a different input", [(object: 100, pid: callPID, recording: true, devices: [20])]),
        ]
        for (label, processes) in otherProcesses {
            prepare()
            mute()
            HAL.processes = processes
            HAL.levels[microphone] = 0.7
            notify()
            suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0
                            && Feedback.messages.isEmpty,
                         "an external gain change leaves mute active with \(label)")
        }

        prepare()
        HAL.devices = [10, 20]
        HAL.levels[secondInput] = 0.75
        mute()
        record()
        HAL.levels[microphone] = 0.7
        HAL.writes = []
        HAL.afterProcessListRead = { HAL.levels[microphone] = 0 }
        notify()
        suite.expect(HAL.processListReads > 0 && HAL.muteService.isMuted && HAL.levels[microphone] == 0
                        && HAL.levels[secondInput] == 0 && HAL.writes.isEmpty && Feedback.messages.isEmpty,
                     "a call that silences the microphone again during the process query stays muted")

        prepare()
        HAL.uids[10] = "old input"
        mute()
        record()
        HAL.levels[microphone] = 0.7
        HAL.afterProcessListRead = {
            HAL.uids[10] = "replacement input"
            HAL.levels[microphone] = 0.8
        }
        notify()
        suite.expect(HAL.processListReads > 0 && HAL.muteService.isMuted && HAL.levels[microphone] == 0
                        && Feedback.messages.isEmpty,
                     "reusing the opened device ID during the process lookup mutes the replacement as a new input")
        HAL.muteService.setMuted(false)
        Queue.drain()
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.8
                        && HAL.defaults.stringArray(forKey: DefaultsKey.micMuteMutedDevices) == ["old input"],
                     "the replacement gets its own level back and the detached microphone keeps its restore claim")

        prepare()
        HAL.devices = [10, 20]
        HAL.levels[secondInput] = 0.75
        mute()
        record()
        HAL.levels[microphone] = 0.7
        HAL.writes = []
        HAL.afterProcessListRead = { MainActor.assumeIsolated { HAL.muteService.setMuted(true) } }
        notify()
        suite.expect(HAL.processListReads > 0 && HAL.muteService.isMuted && HAL.levels[microphone] == 0
                        && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput)
                        && Feedback.messages == [text.micMutedHUD],
                     "a new mute requested during detection prevents even a temporary restore on the other input")

        prepare()
        mute()
        record()
        HAL.levels[microphone] = 0.7
        HAL.notify(10, kAudioDevicePropertyVolumeScalar)
        Queue.main.run()
        HAL.muteQueue.run()
        HAL.muteService.setMuted(true)
        Queue.drain()
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0
                        && Feedback.messages == [text.micMutedHUD],
                     "a newer manual mute wins before the call's unmute can be announced")

        prepare()
        HAL.devices = [10, 20]
        HAL.levels[secondInput] = 0.75
        HAL.mute[10] = 0
        mute()
        record()
        HAL.readFails.insert(microphone)
        notify()
        suite.expect(HAL.muteService.isMuted && HAL.mute[10] == 1 && HAL.levels[secondInput] == 0
                        && Feedback.messages.isEmpty,
                     "an unreadable gain cannot release another muted input while the first is recording")

        for disconnectWasDelivered in [true, false] {
            prepare()
            HAL.uids[10] = "USB headset"
            mute()
            if disconnectWasDelivered {
                HAL.devices = []
                topologyChanged()
            }
            HAL.devices = [20]
            HAL.uids[20] = "USB headset"
            HAL.levels[secondInput] = 0.8
            record(20)
            topologyChanged()
            suite.expect(HAL.muteService.isMuted && HAL.levels[secondInput] == 0 && Feedback.messages.isEmpty,
                         "a returning UID on a new audio object starts muted even when a call is recording from it")
            HAL.levels[secondInput] = 0.7
            notify(20)
            suite.expect(!HAL.muteService.isMuted && HAL.levels[secondInput] == 0.5,
                         "a fresh unmute on the returning headset restores the original saved level")
        }

        let otherStreams = HAL.key(30, 0, kAudioDevicePropertyStreams)
        enum Reconnect: CaseIterable {
            case headsetOnly, withNewDevice, oldGainAfterList, oldGainDuringRemoval, oldGainDuringRegistration
        }
        func checkReconnect(_ reconnect: Reconnect, followCalls: Bool, partialInventory: Bool) {
            prepare(followCalls)
            HAL.devices = [10, 20, 30]
            // Exercise both a partial first inventory and an input that
            // becomes unreadable only when the headset reconnects.
            if partialInventory && !followCalls { HAL.sizeReadFails = [otherStreams] }
            HAL.levels[secondInput] = 0.75
            mute()
            record()

            guard let oldGain = HAL.pendingNotification(for: microphone) else {
                suite.expect(false, "the headset has a gain listener before disconnecting")
                return
            }
            HAL.dropListeners(forDevice: 10)
            if reconnect != .headsetOnly { HAL.devices.append(40) }
            if partialInventory { HAL.sizeReadFails = [otherStreams] }
            HAL.levels[microphone] = 0.8
            HAL.writes = []
            var reopenedDuringRenewal = false
            let reopen = {
                reopenedDuringRenewal = HAL.levels[microphone] == 0
                HAL.levels[microphone] = 0.9
                if reconnect != .withNewDevice { oldGain() }
            }
            switch reconnect {
            case .withNewDevice, .oldGainDuringRemoval: HAL.afterListenerRemoval[microphone] = reopen
            case .oldGainDuringRegistration: HAL.afterListenerAdd[microphone] = reopen
            case .headsetOnly, .oldGainAfterList: break
            }
            suite.expect(HAL.notifyIfRegistered(devicesChanged), "the HAL announces the headset reconnection")
            if reconnect == .oldGainAfterList { oldGain() }
            Queue.drain()
            if reconnect != .headsetOnly && reconnect != .oldGainAfterList {
                suite.expect(reopenedDuringRenewal, "the headset reopened after being silenced during listener renewal")
            }
            suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0
                            && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput)
                            && Feedback.messages.isEmpty,
                         "\(reconnect) keeps both inputs muted (partial inventory: \(partialInventory), follow calls: \(followCalls))")

            HAL.levels[microphone] = 0.7
            suite.expect(HAL.notifyIfRegistered(microphone), "the reconnected headset delivers its next gain change")
            Queue.drain()
            if followCalls {
                suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                                && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                             "a fresh unmute from the call restores both saved gains after reconnect")
            } else {
                suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0
                                && HAL.levels[secondInput] == 0 && Feedback.messages.isEmpty,
                             "with call following off, the next gain change still leaves both inputs muted")
            }
        }

        for partialInventory in [false, true] {
            for followCalls in [false, true] {
                for reconnect in Reconnect.allCases {
                    checkReconnect(reconnect, followCalls: followCalls, partialInventory: partialInventory)
                }
            }
        }

        func notifyRegistered(_ property: Key) {
            suite.expect(HAL.notifyIfRegistered(property), "the HAL delivers the change to a registered listener")
            Queue.drain()
        }
        let defaultInput = HAL.key(AudioObjectID(kAudioObjectSystemObject), 0, kAudioHardwarePropertyDefaultInputDevice,
                                   scope: kAudioObjectPropertyScopeGlobal)
        let channelGain = HAL.key(10, 3)
        enum GainDelivery: CaseIterable { case afterConfirmation, oldAtAdd, newAtAdd, pendingAtRemoval, noNotification }
        for delivery in GainDelivery.allCases {
            prepare()
            HAL.devices = [10, 20]
            HAL.streamChannels[10] = [3]
            HAL.levels[channelGain] = 0.625
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            guard let oldGain = HAL.pendingNotification(for: channelGain) else {
                suite.expect(false, "the original channel has a gain listener")
                continue
            }
            HAL.writes = []
            if delivery == .pendingAtRemoval {
                // The sweep already read the quiet channel under its original registration.
                HAL.afterGainRead[secondInput] = {
                    oldGain()
                    HAL.levels[channelGain] = nil
                }
            } else {
                HAL.levels[channelGain] = nil
            }
            // A normal sweep discovers the disappearing property without a device-list or layout callback.
            suite.expect(HAL.notifyIfRegistered(defaultInput), "the HAL requests an inventory check")
            Queue.main.run()
            HAL.muteQueue.run()
            suite.expect(!HAL.listeners.contains(channelGain) && HAL.afterGainRead[secondInput] == nil,
                         "the obsolete registration is removed even when its delivery is already queued")
            if delivery != .pendingAtRemoval { Queue.drain() }

            HAL.levels[channelGain] = 0
            if delivery != .afterConfirmation {
                HAL.afterListenerAdd[channelGain] = {
                    HAL.levels[channelGain] = 0.8
                    if delivery == .oldAtAdd { oldGain() }
                    if delivery == .newAtAdd {
                        suite.expect(HAL.notifyIfRegistered(channelGain), "the replacement reports gain during its installation")
                    }
                }
            }
            if delivery == .pendingAtRemoval {
                // Preference sync reconciles listeners while the first sweep is still awaiting publication.
                HAL.muteService.syncWithPreferences()
                HAL.muteQueue.run()
                suite.expect(HAL.listeners.contains(channelGain), "the replacement is installed before the queued notice is processed")
            }
            notifyRegistered(defaultInput)
            suite.expect(HAL.listeners.contains(channelGain) && HAL.afterListenerAdd[channelGain] == nil,
                         "the same channel address is registered again on the same input")
            if delivery == .afterConfirmation {
                suite.expect(HAL.levels[channelGain] == 0 && HAL.muteService.isMuted,
                             "the replacement channel has settled at zero before the old callback arrives")
                HAL.levels[channelGain] = 0.8
                oldGain()
                Queue.drain()
            }
            suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[channelGain] == 0
                         && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "a replaced channel cannot release mute from an unconfirmed opening or an old delivery (\(delivery))")
            HAL.levels[channelGain] = 0.7
            notifyRegistered(channelGain)
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[channelGain] == 0.625
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "a new delivery from the confirmed replacement restores the saved gains")
        }

        prepare()
        mute()
        let retiredGain = HAL.pendingNotification(for: microphone)
        let oldClient = HAL.soleListenerClient(for: microphone)
        suite.expect(AudioListenerClients.owner(of: oldClient) === HAL.muteService,
                     "the original gain listener has a registered service owner")
        HAL.failedListenerRemovals = [microphone]
        HAL.muteService.unmuteForTeardown()
        Queue.drain()
        suite.expect(oldClient != nil && HAL.soleListenerClient(for: microphone) == oldClient
                     && AudioListenerClients.owner(of: oldClient) == nil,
                     "the refused HAL removal retains the opaque client but releases its owner registration")
        suite.expect(retiredGain != nil && HAL.notifyIfRegistered(microphone) && Queue.main.work.isEmpty
                     && !HAL.muteService.isMuted && HAL.levels[microphone] == 0.5,
                     "a refused removal can still deliver after teardown without waking the main queue")
        HAL.failedListenerRemovals = []
        HAL.listenerAdds = []
        HAL.listenerRemovals = []
        mute()
        let newClient = HAL.soleListenerClient(for: microphone)
        suite.expect(newClient != oldClient && AudioListenerClients.owner(of: newClient) === HAL.muteService,
                     "reactivation registers a distinct opaque client owned by the service")
        record()
        HAL.levels[microphone] = 0.8
        retiredGain?()
        Queue.drain()
        suite.expect(HAL.listenerRemovals.contains(microphone) && HAL.listenerAdds.contains(microphone)
                     && HAL.muteService.isMuted && HAL.levels[microphone] == 0 && Feedback.messages.isEmpty,
                     "reactivation replaces the retired listener and rejects its old delivery as an unmute")
        HAL.levels[microphone] = 0.7
        notifyRegistered(microphone)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5 && Feedback.messages == [text.micUnmutedHUD],
                     "the replacement gain listener follows the next real click after reactivation")
        suite.expect(newClient != nil && !HAL.listeners.contains(microphone) && AudioListenerClients.owner(of: newClient) == nil,
                     "unmute releases the replacement's HAL registration and registry entry")

        prepare()
        HAL.devices = [10, 20]
        HAL.streamChannels[10] = [3]
        let firstChannel = HAL.key(10, 1)
        HAL.levels[firstChannel] = 0.25
        HAL.levels[channelGain] = 0.625
        HAL.levels[secondInput] = 0.75
        mute()
        record()
        HAL.writes = []
        HAL.levels[channelGain] = 0.8
        suite.expect(HAL.notifyIfRegistered(firstChannel, changes: [firstChannel, channelGain]),
                     "the first channel's registration delivers a mixed address array")
        Queue.drain()
        suite.expect(HAL.muteService.isMuted && HAL.levels[firstChannel] == 0 && HAL.levels[channelGain] == 0
                     && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                     "an extra address in another channel's delivery cannot authorize the open channel")
        HAL.levels[channelGain] = 0.7
        suite.expect(HAL.notifyIfRegistered(channelGain, changes: [firstChannel, channelGain]),
                     "the third channel's own registration reports its changed gain in a mixed delivery")
        Queue.drain()
        suite.expect(!HAL.muteService.isMuted && HAL.levels[firstChannel] == 0.25 && HAL.levels[channelGain] == 0.625
                     && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                     "the registration's own address remains valid within a mixed callback")

        for topology in [HAL.key(10, 0, kAudioDevicePropertyStreams),
                         HAL.key(10, 0, kAudioObjectPropertyControlList, scope: kAudioObjectPropertyScopeGlobal)] {
            prepare()
            HAL.devices = [10, 20]
            HAL.streamChannels[10] = [3]
            HAL.levels[channelGain] = 0.625
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            let delayedTopology = HAL.pendingNotification(for: topology)
            HAL.levels[channelGain] = 0.8
            HAL.writes = []
            suite.expect(HAL.notifyIfRegistered(channelGain, changes: [channelGain, topology]),
                         "the gain listener reports the opening and a structural change in one delivery")
            Queue.drain()
            suite.expect(delayedTopology != nil && HAL.muteService.isMuted && HAL.levels[microphone] == 0
                         && HAL.levels[channelGain] == 0 && HAL.levels[secondInput] == 0
                         && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "the mixed delivery keeps both inputs muted before the dedicated topology callback arrives")
            delayedTopology?()
            Queue.drain()
            suite.expect(HAL.muteService.isMuted && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "the delayed topology delivery cannot release the other input")
            HAL.levels[channelGain] = 0.7
            notifyRegistered(channelGain)
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[channelGain] == 0.625
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "the next confirmed gain click restores both inputs after a mixed structural delivery")
        }

        for clickInInventory in [false, true] {
            prepare()
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            HAL.writes = []
            var deliveries = 0
            var deliveriesBeforeSilence: Int?
            func changeGainDuringRead() {
                deliveries += 1
                HAL.levels[microphone] = deliveries.isMultiple(of: 2) ? 0.7 : 0.9
                suite.expect(HAL.notifyIfRegistered(microphone), "the active gain listener reports the changing level")
                if deliveries < 48 { HAL.afterGainRead[microphone] = changeGainDuringRead }
            }
            HAL.afterGainRead[microphone] = changeGainDuringRead
            var silentReads = 0
            var quietCallbacks = 0
            var clickedDuringInventory = false
            var overwroteClick = false
            func observeSilence() {
                guard HAL.levels[microphone] == 0 else { return }
                silentReads += 1
                if !clickInInventory && HAL.notifyIfRegistered(microphone) { quietCallbacks += 1 }
                if silentReads < 8 { HAL.afterGainRead[microphone] = observeSilence }
            }
            HAL.beforeControlWrite = { key, value in
                if clickedDuringInventory && key == microphone && value == 0 { overwroteClick = true }
            }
            HAL.afterWrite = {
                if HAL.levels[microphone] == 0 { deliveriesBeforeSilence = deliveries }
                HAL.afterGainRead[microphone] = observeSilence
                if clickInInventory {
                    HAL.afterUIDRead = {
                        guard silentReads >= 2 else { return }
                        HAL.afterGainRead[microphone] = nil
                        HAL.levels[microphone] = 0.8
                        clickedDuringInventory = HAL.notifyIfRegistered(microphone)
                    }
                }
            }
            HAL.levels[microphone] = 0.7
            notifyRegistered(microphone)
            suite.expect((1...16).contains(deliveriesBeforeSilence ?? 0),
                         "a continuously changing gain is silenced after bounded work while callbacks are still arriving")
            if clickInInventory {
                suite.expect(clickedDuringInventory && !overwroteClick, "a click after the storm's confirmed mute survives reconciliation")
            } else {
                suite.expect(quietCallbacks >= 2 && HAL.muteService.isMuted && HAL.levels[microphone] == 0
                             && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                             "more gain callbacks without an opening cannot release either input after the forced mute")
                HAL.levels[microphone] = 0.7
                notifyRegistered(microphone)
            }
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "the first stable click after the gain callback storm restores both inputs")
        }

        enum DuringScan: CaseIterable {
            case beforeHeadsetRead, afterHeadsetRead, defaultInputOnly, rereadQuietChannel, processLookup, quietNoticeBeforeLookup
        }
        for moment in DuringScan.allCases {
            prepare()
            HAL.devices = moment == .beforeHeadsetRead || moment == .defaultInputOnly ? [20, 10] : [10, 20]
            HAL.streamChannels[10] = [3]
            HAL.levels[firstChannel] = 0.25
            HAL.levels[channelGain] = 0.625
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            var delivered = false
            func clickThirdChannel() {
                HAL.levels[channelGain] = 0.8
                delivered = HAL.notifyIfRegistered(channelGain)
            }
            switch moment {
            case .beforeHeadsetRead, .afterHeadsetRead, .defaultInputOnly:
                HAL.afterGainRead[secondInput] = clickThirdChannel
                notifyRegistered(moment == .defaultInputOnly ? defaultInput : secondInput)
            case .rereadQuietChannel:
                HAL.afterGainRead[secondInput] = {
                    suite.expect(HAL.notifyIfRegistered(firstChannel), "the quiet first channel notifies after its initial read")
                    HAL.afterGainRead[firstChannel] = clickThirdChannel
                }
                notifyRegistered(defaultInput)
            case .processLookup, .quietNoticeBeforeLookup:
                HAL.levels[firstChannel] = 0.7
                HAL.writes = []
                if moment == .quietNoticeBeforeLookup {
                    suite.expect(HAL.levels[channelGain] == 0 && HAL.notifyIfRegistered(channelGain),
                                 "the third channel reports zero in the same batch as the first channel's opening")
                }
                HAL.afterProcessListRead = {
                    HAL.levels[firstChannel] = 0
                    if moment == .processLookup {
                        clickThirdChannel()
                    } else {
                        HAL.levels[channelGain] = 0.8
                    }
                }
                notifyRegistered(firstChannel)
                if moment == .quietNoticeBeforeLookup {
                    suite.expect(HAL.afterProcessListRead == nil && HAL.muteService.isMuted && HAL.levels[microphone] == 0
                                 && HAL.levels[firstChannel] == 0 && HAL.levels[channelGain] == 0 && HAL.levels[secondInput] == 0
                                 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                                 "a third-channel opening without a new callback cannot reuse its earlier quiet notification")
                    clickThirdChannel()
                    Queue.drain()
                }
            }
            suite.expect(delivered && !HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                         && HAL.levels[firstChannel] == 0.25 && HAL.levels[channelGain] == 0.625
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "the new third-channel click during \(moment) restores all saved gains without a second click")
        }

        enum AfterMuteWrite: CaseIterable {
            case setter, firstReadback, verifying, residualReadback, readingChannel, failedFirstReadback, inventory, installingOtherListener, topology
        }
        let headsetSwitch = HAL.key(10, 0, kAudioDevicePropertyMute)
        for control in [microphone, headsetSwitch] {
            let isSwitch = control == headsetSwitch
            let moments: [AfterMuteWrite] = isSwitch ? [.verifying, .inventory] : AfterMuteWrite.allCases
            for moment in moments {
                prepare()
                HAL.devices = [10, 20]
                HAL.levels[secondInput] = 0.75
                if isSwitch {
                    HAL.levels[microphone] = nil
                    HAL.mute[10] = 0
                }
                if moment == .readingChannel || moment == .failedFirstReadback { HAL.levels[firstChannel] = 0.25 }
                mute()
                record()
                let client = HAL.soleListenerClient(for: control)
                let newControl = HAL.key(20, 1)
                if moment == .installingOtherListener { HAL.levels[newControl] = 0 }
                if isSwitch { HAL.mute[10] = 0 } else { HAL.levels[microphone] = 0.9 } // Unreported drift.
                HAL.writes = []
                var started = false
                var delivered = false
                var closedAfterClick = false
                var silentReads = 0
                let quietGain: Float = moment == .residualReadback ? 0.005 : 0
                func click() {
                    HAL.afterGainRead[control] = nil
                    HAL.afterSwitchRead[control] = nil
                    if moment == .topology {
                        suite.expect(HAL.notifyIfRegistered(devicesChanged), "the list changes after the verified write")
                    }
                    if isSwitch { HAL.mute[10] = 0 } else { HAL.levels[microphone] = 0.8 }
                    delivered = HAL.soleListenerClient(for: control) == client && HAL.notifyIfRegistered(control)
                }
                func observeNextRead() {
                    if isSwitch { HAL.afterSwitchRead[control] = sawRead } else { HAL.afterGainRead[control] = sawRead }
                }
                func sawRead() {
                    guard isSwitch ? HAL.mute[10] == 1 : HAL.levels[control] == quietGain else { return }
                    silentReads += 1
                    if moment == .firstReadback || ((moment == .verifying || moment == .residualReadback) && silentReads == 2) {
                        click()
                    } else if moment == .readingChannel || moment == .failedFirstReadback {
                        HAL.afterGainRead[firstChannel] = click
                    } else {
                        observeNextRead()
                    }
                }
                HAL.beforeControlWrite = { key, value in
                    guard key == control, value == (isSwitch ? 1 : 0) else { return }
                    if delivered { closedAfterClick = true }
                    guard !started else { return }
                    started = true
                    observeNextRead()
                    switch moment {
                    case .setter: HAL.afterWrite = click
                    case .residualReadback: HAL.afterWrite = { HAL.levels[control] = quietGain }
                    case .failedFirstReadback: HAL.nextReadFails.insert(control)
                    case .inventory, .topology: HAL.afterUIDRead = click
                    case .installingOtherListener: HAL.afterListenerAdd[newControl] = click
                    default: break
                    }
                }
                notifyRegistered(secondInput)
                suite.expect(client != nil && delivered, "the original registration delivers the click during \(moment)")
                if moment == .inventory {
                    suite.expect(silentReads >= 2, "both post-write silence reads precede the inventory callback")
                }
                if moment == .setter || moment == .firstReadback || moment == .topology {
                    suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                                 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                                 "an unverified opening during \(moment) keeps the other mic silent")
                    HAL.levels[microphone] = 0.8
                    notifyRegistered(microphone)
                } else {
                    suite.expect(!closedAfterClick, "a click on the confirmed control during \(moment) is never overwritten")
                }
                suite.expect(!HAL.muteService.isMuted && (isSwitch ? HAL.mute[10] == 0 : HAL.levels[microphone] == 0.5)
                             && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                             "the first confirmed click during or after \(moment) restores both inputs and announces once")
            }
        }

        for readOnlyChannel in [false, true] {
            prepare()
            HAL.devices = [10, 20]
            HAL.streamChannels[10] = [3]
            HAL.levels[secondInput] = 0.75
            HAL.levels[firstChannel] = readOnlyChannel ? 0 : 0.25
            HAL.levels[channelGain] = 0.625
            if readOnlyChannel { HAL.readOnly = [firstChannel] }
            mute()
            record()
            HAL.levels[microphone] = 0.9
            HAL.levels[firstChannel] = 0.7
            var receivedClick = false
            var overwroteClick = false
            HAL.afterWrite = {
                guard HAL.writes.last == microphone, HAL.levels[microphone] == 0 else { return }
                HAL.levels[firstChannel] = 0 // The master setter also silences this channel.
                HAL.afterGainRead[firstChannel] = {
                    guard HAL.levels[firstChannel] == 0 else { return }
                    HAL.afterGainRead[channelGain] = {
                        HAL.levels[firstChannel] = 0.8
                        receivedClick = HAL.notifyIfRegistered(firstChannel)
                    }
                }
            }
            HAL.beforeControlWrite = { key, value in
                if receivedClick && key == firstChannel && value == 0 { overwroteClick = true }
            }
            notifyRegistered(secondInput)
            suite.expect(receivedClick && !overwroteClick && !HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                         && HAL.levels[firstChannel] == (readOnlyChannel ? 0.8 : 0.25) && HAL.levels[channelGain] == 0.625
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "the first click after reading an indirectly silenced channel restores both inputs (read-only: \(readOnlyChannel))")
        }

        enum DuringMuteWrite: CaseIterable {
            case preparingGains, preparingSwitch, finalSettableCheck, betweenChannels, quietReadAfterWrite, betweenInputs, followingDisabled
        }
        for moment in DuringMuteWrite.allCases {
            let follows = moment != .followingDisabled
            let headsetSwitch = HAL.key(10, 0, kAudioDevicePropertyMute)
            let otherChannel = HAL.key(20, 3)
            prepare(follows)
            HAL.devices = [10, 20]
            HAL.streamChannels = [10: [3], 20: [3]]
            HAL.levels[firstChannel] = 0.25
            HAL.levels[channelGain] = 0.625
            HAL.levels[secondInput] = 0.75
            HAL.levels[otherChannel] = 0.375
            if moment == .preparingSwitch { HAL.mute[10] = 0 }
            mute()
            record()
            if moment == .betweenInputs { HAL.processes[0].devices = [10, 20] }

            var delivered = false
            var closedAfterClick: [Key] = []
            HAL.beforeControlWrite = { key, value in
                if delivered && value == (key.s == kAudioDevicePropertyMute ? 1 : 0) { closedAfterClick.append(key) }
            }
            func click(_ control: Key) {
                if control == headsetSwitch {
                    HAL.mute[10] = 0
                } else {
                    HAL.levels[control] = 0.8
                }
                delivered = HAL.notifyIfRegistered(control)
            }
            HAL.levels[microphone] = 0.9 // Unreported drift; only the still-quiet first channel starts the sweep.
            switch moment {
            case .preparingGains, .preparingSwitch, .followingDisabled:
                HAL.afterGainRead[microphone] = {
                    HAL.afterGainRead[microphone] = { click(moment == .preparingSwitch ? headsetSwitch : channelGain) }
                }
            case .finalSettableCheck:
                // The snapshot asks whether this control is writable. The next
                // check on the same address is the driver's last query before Set.
                HAL.afterSettableCheck[microphone] = {
                    HAL.afterSettableCheck[microphone] = { click(channelGain) }
                }
            case .betweenChannels:
                HAL.afterWrite = { click(channelGain) }
            case .quietReadAfterWrite:
                // The channel read returned zero, so this control needs no Set.
                // The app opens it before the service can finish verifying silence.
                HAL.afterWrite = { HAL.afterGainRead[channelGain] = { click(channelGain) } }
            case .betweenInputs:
                HAL.levels[secondInput] = 0.9
                HAL.afterWrite = {
                    // Whichever drifting main gain was silenced first, open a
                    // confirmed, quiet channel on the other recording input.
                    click(HAL.writes.last?.d == microphone.d ? otherChannel : channelGain)
                }
            }
            notifyRegistered(firstChannel)
            suite.expect(delivered, "the recording app delivers its registered control callback during \(moment)")
            if follows {
                suite.expect(closedAfterClick.isEmpty,
                             "no control even transiently receives a mute write after the valid click during \(moment)")
                suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                             && HAL.levels[firstChannel] == 0.25 && HAL.levels[channelGain] == 0.625
                             && HAL.levels[secondInput] == 0.75 && HAL.levels[otherChannel] == 0.375
                             && (moment != .preparingSwitch || HAL.mute[10] == 0) && Feedback.messages == [text.micUnmutedHUD],
                             "a single click during \(moment) restores both inputs and announces the release once")
            } else {
                suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[channelGain] == 0
                             && HAL.levels[secondInput] == 0 && HAL.levels[otherChannel] == 0
                             && HAL.processListReads == 0 && Feedback.messages.isEmpty,
                             "with following disabled the same late click is silenced without a release")
            }
        }

        prepare()
        HAL.devices = [10, 20]
        HAL.streamChannels[10] = [3]
        HAL.levels[firstChannel] = 0.25
        HAL.levels[channelGain] = 0.625
        HAL.levels[secondInput] = 0.75
        mute()
        record()
        HAL.levels[microphone] = 0.9
        HAL.writeFails = [microphone]
        HAL.writes = []
        var quietDeliveries = 0
        var deliveriesAtAttempt: Int?
        func reportQuietChannel() {
            if HAL.notifyIfRegistered(firstChannel) { quietDeliveries += 1 }
            if quietDeliveries < 48 { HAL.afterSettableCheck[microphone] = reportQuietChannel }
        }
        HAL.afterSettableCheck[microphone] = reportQuietChannel
        HAL.beforeControlWrite = { key, value in
            if key == microphone && value == 0 && deliveriesAtAttempt == nil {
                deliveriesAtAttempt = quietDeliveries
                HAL.afterSettableCheck[microphone] = nil
            }
        }
        notifyRegistered(firstChannel)
        suite.expect((1...16).contains(deliveriesAtAttempt ?? 0) && (1...8).contains(HAL.writes.count)
                     && HAL.muteService.isMuted && HAL.levels[microphone] == 0.9 && HAL.levels[secondInput] == 0
                     && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                     "notifications during write preparation cannot postpone a refused mute indefinitely or release the other mic")
        HAL.writeFails = []
        notifyRegistered(firstChannel)
        suite.expect(HAL.levels[microphone] == 0 && HAL.muteService.isMuted && Feedback.messages.isEmpty,
                     "the drift is silenced once the driver accepts the mute write")
        HAL.levels[channelGain] = 0.8
        notifyRegistered(channelGain)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[channelGain] == 0.625
                     && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                     "a new stable click after the refusal restores both inputs")

        let newMain = HAL.key(30)
        let newChannel = HAL.key(30, 1)
        for unreadableAfterError in [false, true] {
            prepare()
            HAL.devices = [10, 20]
            HAL.streamChannels[10] = [3]
            HAL.levels[channelGain] = 0.625
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            // The sweep discovers a third mic before any device-list callback.
            HAL.devices.insert(30, at: 0)
            HAL.levels[newMain] = 0.375
            HAL.levels[newChannel] = 0.875
            HAL.writes = []
            var clickedAfterNewWrite = false
            var closedAgain = false
            var refusedRestores: Set<UInt32> = []
            func clickAfterChangingNewInput(_ changed: Key) {
                guard changed.d == 30, HAL.levels[changed] == 0 else { return }
                HAL.writeFails = Set(HAL.levels.keys)
                HAL.beforeControlWrite = { key, value in
                    if value == 0 { closedAgain = true } else { refusedRestores.insert(key.d) }
                }
                HAL.levels[channelGain] = 0.8
                clickedAfterNewWrite = HAL.notifyIfRegistered(channelGain)
            }
            if unreadableAfterError {
                HAL.beforeControlWrite = { key, value in
                    guard key.d == 30, value == 0 else { return }
                    // The setter changes the hardware before reporting an error.
                    // Its immediate readback also fails, then the control is readable again.
                    HAL.levels[key] = Float(value)
                    HAL.nextReadFails.insert(key)
                    clickAfterChangingNewInput(key)
                }
            } else {
                HAL.afterWrite = {
                    if let changed = HAL.writes.last { clickAfterChangingNewInput(changed) }
                }
            }
            suite.expect(HAL.notifyIfRegistered(secondInput), "the quiet second mic initiates discovery of the third mic")
            Queue.main.run()
            HAL.muteQueue.run()
            // Inspect before a queued reassert can discover and snapshot the half-muted mic again.
            let saved = HAL.defaults.dictionary(forKey: DefaultsKey.micMuteSavedControls) as? [String: [String: Double]]
            let claims = HAL.defaults.stringArray(forKey: DefaultsKey.micMuteMutedDevices) ?? []
            let newSnapshot = ["\(newMain.s):\(newMain.e)": 0.375, "\(newChannel.s):\(newChannel.e)": 0.875]
            suite.expect(clickedAfterNewWrite && HAL.nextReadFails.isEmpty && !closedAgain
                         && refusedRestores == [10, 20, 30] && HAL.levels[secondInput] == 0,
                         "the third mic's first real gain write is followed only by attempted restores of all three inputs")
            suite.expect(saved?["device-30"] == newSnapshot && Set(claims) == ["device-10", "device-20", "device-30"],
                         "a wholly refused automatic restore retains the third mic's full pre-write snapshot and every claim")
            HAL.beforeControlWrite = nil
            Queue.drain()
            suite.expect(HAL.muteService.isMuted && !Feedback.messages.contains(text.micUnmutedHUD),
                         "a wholly refused release keeps the active mute")
            HAL.writeFails = []
            HAL.muteService.setMuted(false)
            Queue.drain()
            suite.expect(!HAL.muteService.isMuted && !HAL.muteService.hasOutstandingClaims
                         && HAL.levels[newMain] == 0.375 && HAL.levels[newChannel] == 0.875 && HAL.levels[microphone] == 0.5
                         && HAL.levels[channelGain] == 0.625 && HAL.levels[secondInput] == 0.75,
                         "a later manual unmute restores every original gain, including the interrupted third mic")
        }

        for trigger in [secondInput, devicesChanged] {
            for duringUIDRead in [false, true] {
                prepare()
                HAL.devices = [10, 20]
                HAL.levels[secondInput] = 0.75
                mute()
                HAL.devices.insert(30, at: 0)
                HAL.uids[30] = "input-X"
                HAL.levels[newMain] = 0.375
                var replacedAtListRead: Int?
                var topologyDelivered = false
                var wroteWithOldInventory = false
                func replaceInput() {
                    HAL.uids[30] = "input-Y"
                    HAL.levels[newMain] = 0.875
                    replacedAtListRead = HAL.deviceListReads
                    topologyDelivered = HAL.notifyIfRegistered(devicesChanged)
                }
                if duringUIDRead {
                    // X is first in the inventory; the HAL has copied its UID but has yet to return it.
                    HAL.afterUIDRead = replaceInput
                } else {
                    HAL.afterSettableCheck[newMain] = { HAL.afterSettableCheck[newMain] = replaceInput }
                }
                HAL.beforeControlWrite = { key, value in
                    if key == newMain && value == 0 && replacedAtListRead == HAL.deviceListReads { wroteWithOldInventory = true }
                }
                notifyRegistered(trigger)
                suite.expect(topologyDelivered && !wroteWithOldInventory && HAL.muteService.isMuted
                             && HAL.levels[newMain] == 0 && HAL.levels[secondInput] == 0 && Feedback.messages.isEmpty,
                             "the list callback invalidates the prepared setter before it can zero the replacement UID")
                HAL.muteService.setMuted(false)
                Queue.drain()
                suite.expect(!HAL.muteService.isMuted && HAL.levels[newMain] == 0.875 && HAL.levels[microphone] == 0.5
                             && HAL.levels[secondInput] == 0.75 && !HAL.muteService.hasOutstandingClaims,
                             "manual unmute restores the replacement's own gain and leaves no claim on the unwritten UID")
            }
        }

        enum DriverEcho: CaseIterable {
            case master, openChannel, channelOpensBeforeSet, masterAfterQuietChannel, quietAlias, unchangedResidual
        }
        for echo in DriverEcho.allCases {
            let driverNotice: Key
            switch echo {
            case .master, .masterAfterQuietChannel: driverNotice = microphone
            case .quietAlias, .unchangedResidual: driverNotice = firstChannel
            case .openChannel, .channelOpensBeforeSet: driverNotice = channelGain
            }
            prepare()
            HAL.devices = [10, 20]
            HAL.streamChannels[10] = [3]
            HAL.levels[channelGain] = 0.625
            if echo == .masterAfterQuietChannel || driverNotice == firstChannel { HAL.levels[firstChannel] = 0.25 }
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            let unchangedMaster: Float = echo == .unchangedResidual ? 0.005 : 0.9
            HAL.levels[microphone] = unchangedMaster
            if echo == .openChannel || echo == .unchangedResidual {
                HAL.levels[channelGain] = 0.8
            }
            if echo == .channelOpensBeforeSet || echo == .unchangedResidual {
                HAL.afterSettableCheck[microphone] = {
                    HAL.afterSettableCheck[microphone] = { HAL.levels[driverNotice] = 0.8 }
                }
            }
            HAL.ignoredWrites = echo == .unchangedResidual ? [microphone] : [microphone, driverNotice]
            HAL.writes = []
            var reportedIgnoredWrite = false
            let isUnchangedResidual = echo == .unchangedResidual
            let isQuietAlias = echo == .quietAlias
            let isMasterAfterQuiet = echo == .masterAfterQuietChannel
            HAL.beforeControlWrite = { key, value in
                guard key == microphone, value == 0 else { return }
                HAL.beforeControlWrite = nil
                // Both levels are unchanged when the setter reports success.
                // The driver's callback arrives during the readback.
                func echoUnchangedValue() {
                    guard HAL.levels[microphone] == unchangedMaster,
                          !isUnchangedResidual || HAL.levels[firstChannel] == 0.8 else { return }
                    reportedIgnoredWrite = HAL.notifyIfRegistered(driverNotice)
                }
                HAL.afterGainRead[microphone] = {
                    if isMasterAfterQuiet || isQuietAlias {
                        HAL.afterGainRead[firstChannel] = {
                            guard HAL.levels[firstChannel] == 0 else { return }
                            HAL.afterGainRead[channelGain] = {
                                if isQuietAlias { HAL.levels[firstChannel] = 0.8 }
                                echoUnchangedValue()
                            }
                        }
                    } else {
                        echoUnchangedValue()
                    }
                }
            }
            notifyRegistered(secondInput)
            suite.expect(reportedIgnoredWrite && HAL.muteService.isMuted && HAL.levels[microphone] == unchangedMaster
                         && (echo != .quietAlias || HAL.levels[firstChannel] == 0.8)
                         && (echo != .unchangedResidual || HAL.levels[firstChannel] == 0)
                         && HAL.levels[channelGain] == (driverNotice == channelGain ? 0.8 : 0)
                         && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "a driver echo from \(echo) after an ignored Set cannot release the other mic")
        }

        for refusesSwitch in [false, true] {
            for duringInventory in [false, true] {
                prepare()
                HAL.devices = [10, 20]
                HAL.mute[10] = 0
                HAL.levels[secondInput] = 0.75
                mute()
                record()
                HAL.mute[10] = 0
                HAL.levels[microphone] = 0.9
                if refusesSwitch { HAL.ignoredWrites = [headsetSwitch] }
                HAL.writes = []
                var correctedGain = false
                var notified = false
                func reportOpening() {
                    guard correctedGain, HAL.writes.contains(headsetSwitch), HAL.levels[microphone] == 0,
                          HAL.mute[10] == (refusesSwitch ? 0 : 1) else { return }
                    HAL.levels[microphone] = 0.8
                    notified = HAL.notifyIfRegistered(microphone)
                }
                HAL.afterWrite = {
                    correctedGain = HAL.writes.last == microphone
                    if duringInventory { HAL.afterUIDRead = reportOpening }
                }
                notifyRegistered(secondInput)
                if !duringInventory {
                    notifyRegistered(secondInput) // Allow another full reconciliation with the current switch state.
                    reportOpening()
                    Queue.drain()
                }
                suite.expect(notified, "the gain listener reports an opening after the corrective switch and gain writes")
                if refusesSwitch {
                    suite.expect(HAL.muteService.isMuted && HAL.mute[10] == 0 && HAL.levels[microphone] == 0
                                 && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                                 "a verified gain cannot authorize an echo while the ignored switch remains open (inventory: \(duringInventory))")
                    HAL.ignoredWrites = []
                    if duringInventory {
                        HAL.mute[10] = 1 // The driver finally engages the switch; both controls are already quiet.
                        notifyRegistered(secondInput)
                        suite.expect(HAL.mute[10] == 1 && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0,
                                     "both the recovered mute switch and the gain reach their quiet states")
                        HAL.levels[microphone] = 0.8
                        notifyRegistered(microphone)
                    } else {
                        HAL.levels[microphone] = 0.9
                        HAL.levels[secondInput] = 0.6
                        let originalClient = HAL.soleListenerClient(for: microphone)
                        var sawQuietGain = false
                        var sawEngagedSwitch = false
                        var clickedDuringRecovery = false
                        HAL.afterWrite = {
                            guard HAL.writes.last == microphone else { return }
                            HAL.afterGainRead[microphone] = { sawQuietGain = HAL.levels[microphone] == 0 }
                            HAL.afterSwitchRead[headsetSwitch] = { sawEngagedSwitch = HAL.mute[10] == 1 }
                        }
                        HAL.afterSettableCheck[secondInput] = {
                            guard sawQuietGain, sawEngagedSwitch, originalClient != nil,
                                  HAL.soleListenerClient(for: microphone) == originalClient else { return }
                            HAL.levels[microphone] = 0.8
                            clickedDuringRecovery = HAL.notifyIfRegistered(microphone)
                        }
                        notifyRegistered(defaultInput)
                        suite.expect(clickedDuringRecovery, "the recovered headset reports its next click while the other input prepares a write")
                    }
                }
                suite.expect(!HAL.muteService.isMuted && HAL.mute[10] == 0 && HAL.levels[microphone] == 0.5
                             && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                             "one click with both controls confirmed restores the saved switch and both gains")
            }
        }

        let channelSwitch = HAL.key(10, 1, kAudioDevicePropertyMute)
        for refusedAtStart in [headsetSwitch, channelSwitch] {
            prepare()
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            HAL.mute[10] = 0
            if refusedAtStart == channelSwitch { HAL.muteElements[channelSwitch] = 0 }
            HAL.ignoredWrites = [refusedAtStart]
            mute()
            record()
            HAL.writes = []
            HAL.levels[microphone] = 0.8
            notifyRegistered(microphone)
            suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                         && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "a switch ignored since the first mute prevents the headset's gain echo from releasing another input")
            if refusedAtStart == headsetSwitch {
                record(20)
                HAL.levels[secondInput] = 0.8
                notifyRegistered(secondInput)
            } else {
                suite.expect(HAL.mute[10] == 1 && HAL.muteElements[channelSwitch] == 0,
                             "the engaged main switch hides the still-open channel from the aggregate switch reading")
                HAL.muteElements[channelSwitch] = 1
                var confirmedChannel = false
                HAL.afterSwitchRead[channelSwitch] = { confirmedChannel = HAL.muteElements[channelSwitch] == 1 }
                HAL.writes = []
                notifyRegistered(secondInput)
                suite.expect(confirmedChannel && !HAL.writes.contains(channelSwitch) && HAL.muteService.isMuted,
                             "reconciliation reads the recovered channel switch at its own address while the main switch stays engaged")
                HAL.ignoredWrites = []
                HAL.levels[microphone] = 0.8
                notifyRegistered(microphone)
            }
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[secondInput] == 0.75
                         && HAL.mute[10] == 0 && (refusedAtStart != channelSwitch || HAL.muteElements[channelSwitch] == 0)
                         && Feedback.messages == [text.micUnmutedHUD],
                         "one click on the independently confirmed or recovered input restores both gains")
        }

        prepare()
        HAL.devices = [10, 20]
        HAL.mute[10] = 0
        HAL.ignoredWrites = [headsetSwitch]
        HAL.levels[secondInput] = 0.75
        mute()
        record()
        let survivingGain = HAL.soleListenerClient(for: microphone)
        HAL.mute[10] = nil
        notifyRegistered(defaultInput) // Remove only the absent switch listener.
        notifyRegistered(defaultInput) // Check the gain again with the surviving registration.
        suite.expect(!HAL.listeners.contains(headsetSwitch) && survivingGain != nil && HAL.soleListenerClient(for: microphone) == survivingGain,
                     "dropping the refused switch property leaves its input's gain registration intact")
        HAL.writes = []
        HAL.levels[microphone] = 0.8
        notifyRegistered(microphone)
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                     && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                     "removing only the refused switch cannot turn a gain echo into a global release")

        let headsetListeners = HAL.listeners.filter { $0.d == 10 }
        HAL.listenerRemovals = []
        HAL.listenerAdds = []
        var readAfterReplacement = false
        HAL.afterListenerAdd[microphone] = {
            HAL.afterGainRead[microphone] = { readAfterReplacement = HAL.levels[microphone] == 0 }
        }
        notifyRegistered(HAL.key(10, 0, kAudioDevicePropertyStreams))
        suite.expect(headsetListeners.isSubset(of: Set(HAL.listenerRemovals)) && headsetListeners.isSubset(of: Set(HAL.listenerAdds))
                     && HAL.soleListenerClient(for: microphone) != survivingGain && readAfterReplacement,
                     "the same headset renews its listeners and confirms zero with the replacement gain registration")
        HAL.levels[microphone] = 0.8
        notifyRegistered(microphone)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[secondInput] == 0.75
                     && Feedback.messages == [text.micUnmutePartialHUD],
                     "the new gain click restores both levels and reports the unavailable saved switch")

        let deviceChanges = [
            HAL.key(10, 0, kAudioDevicePropertyDeviceIsAlive, scope: kAudioObjectPropertyScopeGlobal),
            HAL.key(10, 0, kAudioDevicePropertyDeviceHasChanged, scope: kAudioObjectPropertyScopeGlobal),
            HAL.key(10, 0, kAudioObjectPropertyControlList, scope: kAudioObjectPropertyScopeGlobal),
            HAL.key(10, 0, kAudioDevicePropertyStreams),
            HAL.key(10, 0, kAudioDevicePropertyStreamConfiguration),
        ]
        for captured in [microphone, secondInput] {
            prepare()
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            mute()
            record(captured.d)
            if captured == microphone {
                notifyRegistered(microphone) // Consume a gain notification while the headset is still quiet.
                HAL.levels[microphone] = 0.8
                HAL.writes = []
                notifyRegistered(secondInput)
                suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                             && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                             "a gain notification from the other input cannot release the captured headset")
            } else {
                // The headset's layout changes in the same batch as the call's gain adjustment on input 20.
                HAL.streamChannels[10] = [1]
                let layout = HAL.key(10, 0, kAudioDevicePropertyStreamConfiguration)
                suite.expect(HAL.notifyIfRegistered(layout), "the headset reports its independent layout change")
            }
            HAL.levels[captured] = 0.7
            notifyRegistered(captured)
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "a gain callback on the confirmed input used by the call restores both gains")
        }

        prepare()
        HAL.devices = [10, 20]
        HAL.levels[secondInput] = 0.75
        mute()
        record()
        HAL.afterUIDRead = {
            HAL.levels[microphone] = 0.7
            suite.expect(HAL.notifyIfRegistered(microphone), "the call's gain callback arrives during the UID read")
        }
        notifyRegistered(defaultInput)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                     && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                     "a default-input sweep on a confirmed connection preserves a concurrent click by the call")

        prepare()
        HAL.devices = [10, 20]
        let thirdChannel = HAL.key(10, 3)
        let headsetLayout = HAL.key(10, 0, kAudioDevicePropertyStreamConfiguration)
        HAL.streamChannels[10] = [3]
        HAL.levels[thirdChannel] = 0.8
        HAL.readOnly = [thirdChannel]
        HAL.levels[secondInput] = 0.75
        mute()
        record()
        let pendingThirdChannel = HAL.pendingNotification(for: thirdChannel)
        HAL.sizeReadFails = [headsetLayout]
        HAL.writes = []
        notifyRegistered(secondInput)
        suite.expect(pendingThirdChannel != nil && HAL.levels[microphone] == 0 && HAL.levels[thirdChannel] == 0.8
                     && HAL.levels[secondInput] == 0, "the unreadable layout hides an always-open third channel")
        HAL.sizeReadFails = []
        pendingThirdChannel?()
        Queue.drain()
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[thirdChannel] == 0.8
                     && HAL.levels[secondInput] == 0 && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                     "a delayed callback for an unread channel cannot turn its unchanged gain into a call unmute")
        HAL.levels[thirdChannel] = 0 // The device finally reports silence on its read-only channel.
        notifyRegistered(thirdChannel)
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                     && Feedback.messages.isEmpty, "the complete silent reading keeps both inputs muted")
        HAL.levels[microphone] = 0.7
        notifyRegistered(microphone)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                     && HAL.levels[secondInput] == 0.75 && HAL.levels[thirdChannel] == 0 && !HAL.writes.contains(thirdChannel)
                     && Feedback.messages == [text.micUnmutedHUD],
                     "a real click on the master gain observed at zero restores both saved input levels")

        prepare()
        HAL.devices = [10, 20]
        let quietChannel = HAL.key(20, 1)
        let inputSwitch = HAL.key(20, 0, kAudioDevicePropertyMute)
        HAL.levels[secondInput] = 0.75
        HAL.levels[quietChannel] = 0
        HAL.mute[20] = 0
        HAL.failedListenerKeys = [microphone]
        mute()
        record(20)
        suite.expect(HAL.listenerAdds.contains(microphone) && !HAL.listeners.contains(microphone),
                     "the HAL refuses the headset's individual gain registration")
        HAL.levels[secondInput] = 0.8
        notifyRegistered(quietChannel)
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                     && HAL.mute[20] == 1 && Feedback.messages.isEmpty,
                     "a quiet channel's notification cannot authorize the same input's open master gain")
        HAL.mute[20] = 0
        notifyRegistered(inputSwitch)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                     && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                     "a confirmed input's switch can release mute while the other gain registration is refused")

        prepare()
        HAL.devices = [10, 20]
        HAL.levels[secondInput] = 0.75
        let alive = HAL.key(10, 0, kAudioDevicePropertyDeviceIsAlive, scope: kAudioObjectPropertyScopeGlobal)
        HAL.failedListenerKeys = [alive]
        mute()
        record()
        let gainBeforeDisconnect = HAL.pendingNotification(for: microphone)
        suite.expect(gainBeforeDisconnect != nil && !HAL.listeners.contains(alive),
                     "the headset gain is observed while its alive listener is refused")
        HAL.dropListeners(forDevice: 10)
        HAL.levels[microphone] = 0.8
        HAL.writes = []
        HAL.failedListenerKeys = []
        HAL.afterListenerAdd[alive] = { HAL.failedListenerKeys = [alive] }
        HAL.afterListenerAdd[microphone] = {
            HAL.levels[microphone] = 0.9
            gainBeforeDisconnect?()
        }
        notifyRegistered(secondInput)
        suite.expect(HAL.listeners.contains(alive) && HAL.afterListenerAdd[microphone] == nil
                     && HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                     && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                     "repairing the alive listener renews gain lost in the unobserved reconnect and confirms silence")
        HAL.levels[microphone] = 0.7
        notifyRegistered(microphone)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                     && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                     "the renewed headset gain listener follows the next real click")

        for change in deviceChanges {
            prepare()
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            let oldGain = HAL.pendingNotification(for: microphone)
            HAL.inactiveDevices = [10]
            HAL.inputsWithoutStreams = [10]
            HAL.streamChannels[10] = []
            suite.expect(HAL.notifyIfRegistered(change), "the headset reports losing its input path")
            HAL.inactiveDevices = []
            HAL.inputsWithoutStreams = []
            HAL.streamChannels[10] = [2]
            suite.expect(HAL.notifyIfRegistered(change), "the same headset returns before the next inventory read")
            HAL.dropListeners(forDevice: 10)
            HAL.levels[microphone] = 0.8
            HAL.writes = []
            HAL.afterListenerAdd[microphone] = {
                HAL.levels[microphone] = 0.9
                oldGain?()
            }
            Queue.drain()
            suite.expect(oldGain != nil && HAL.afterListenerAdd[microphone] == nil && HAL.muteService.isMuted
                         && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                         && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "coalesced changes to property \(change.s) renew the gain listener and silence the returning headset")
            HAL.levels[microphone] = 0.7
            notifyRegistered(microphone)
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "the next gain change follows the call after the headset's input path stabilizes")
        }
        enum RegistrationRecovery: CaseIterable { case automatic, manualRestore, persistentFailure }
        for recovery in RegistrationRecovery.allCases {
            prepare()
            let service = HAL.muteService
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            let loopback = HAL.key(30)
            if recovery == .manualRestore {
                HAL.devices.append(30)
                HAL.uids[30] = "MSLoopbackDriverDevice_UID"
                HAL.levels[loopback] = 0.625
                HAL.ignoredWrites = [loopback]
            }
            HAL.failedListenerKeys = [devicesChanged]
            mute()
            if recovery == .manualRestore {
                notifyRegistered(loopback)
                notifyRegistered(loopback)
                suite.expect(!HAL.muteQueue.delayed.isEmpty, "the refusing loopback has its own gain retry")
            }
            record()
            let oldGain = HAL.pendingNotification(for: microphone)
            suite.expect(oldGain != nil && !HAL.notifyIfRegistered(devicesChanged),
                         "the headset was observed but the HAL cannot announce its reconnection")
            HAL.dropListeners(forDevice: 10)
            HAL.writes = []
            func expectMuted(_ message: String) {
                suite.expect(service.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                             && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty, message)
            }
            func tick() {
                HAL.now += 60
                HAL.muteQueue.runTimers()
                Queue.drain()
            }
            for property in [secondInput, defaultInput] {
                HAL.levels[microphone] = 0.8
                notifyRegistered(property)
                expectMuted("an unrelated callback enforces mute while the device-list listener is unavailable")
            }
            if recovery == .persistentFailure {
                let firstSweep = service.applyGeneration
                var attempts = 0
                while attempts < 12 {
                    let waiting = HAL.muteQueue.delayed.count
                    if waiting == 0 { break }
                    suite.expect(waiting == 1, "only one registration retry is waiting")
                    attempts += 1
                    tick()
                }
                let finalSweep = service.applyGeneration
                let finalAdds = HAL.listenerAdds.count
                tick()
                suite.expect((1..<12).contains(attempts) && finalSweep > firstSweep && service.applyGeneration == finalSweep
                             && HAL.listenerAdds.count == finalAdds && !HAL.listeners.contains(devicesChanged),
                             "persistent refusal exhausts the timed retries without polling or registering again")
                expectMuted("exhausting the timer leaves the active mute and both gains intact")

                suite.expect(HAL.restartAudioService(), "the registered listener delivers a new audio service generation")
                Queue.drain()
                tick()
                suite.expect(!HAL.listeners.contains(devicesChanged) && !HAL.muteQueue.delayed.isEmpty,
                             "the new generation keeps retrying even when its first timed registration fails")
            }
            if recovery == .manualRestore {
                HAL.levels[microphone] = 0.9
                tick()
                expectMuted("a timer also enforces mute while reconnections cannot be observed")
                HAL.ignoredWrites = []
                service.setMuted(false)
                Queue.drain()
                HAL.failedListenerKeys = []
                HAL.writes = []
                let finalSweep = service.applyGeneration
                let finalAdds = HAL.listenerAdds.count
                tick()
                suite.expect(!service.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[secondInput] == 0.75
                             && service.applyGeneration == finalSweep && HAL.listenerAdds.count == finalAdds
                             && HAL.listeners.isEmpty && HAL.writes.isEmpty,
                             "manual unmute restores both inputs and cancels recovery from the listener failure")
            } else {
                // The missing system registration becomes available without a HAL callback.
                HAL.failedListenerKeys = []
                HAL.afterListenerAdd[microphone] = {
                    HAL.levels[microphone] = 0.9
                    oldGain?()
                }
                tick()
                suite.expect(HAL.listeners.contains(devicesChanged) && HAL.listeners.contains(microphone)
                             && HAL.afterListenerAdd[microphone] == nil,
                             "a retry alone recovers the device list and renews the returning headset's gain listener")
                expectMuted("recovery confirms both microphones silent after renewing the headset listener")
                HAL.levels[microphone] = 0.7
                notifyRegistered(microphone)
                suite.expect(!service.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[secondInput] == 0.75
                             && Feedback.messages == [text.micUnmutedHUD],
                             "only a fresh click after recovery releases both saved gains")
            }
        }
        for removalFails in [false, true] {
            prepare()
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            mute()
            record()
            if removalFails { HAL.failedListenerRemovals = [microphone] } else { HAL.failedListenerKeys = [microphone] }
            HAL.devices.append(40)
            notifyRegistered(devicesChanged)
            suite.expect(HAL.listeners.contains(microphone) == removalFails && HAL.listenerRemovals.contains(microphone),
                         "failed removal leaves the old gain listener, while failed registration leaves none")

            HAL.writes = []
            HAL.levels[microphone] = 0.8
            notifyRegistered(secondInput)
            suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                         && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "a notification from the other input cannot release mute while renewal is still failing")

            HAL.failedListenerRemovals = []
            HAL.failedListenerKeys = []
            HAL.afterListenerAdd[microphone] = { HAL.levels[microphone] = 0.9 }
            notifyRegistered(secondInput)
            suite.expect(HAL.afterListenerAdd[microphone] == nil && HAL.muteService.isMuted
                         && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                         && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "the newly registered gain listener gets a quiet baseline after a failed renewal")
            HAL.levels[microphone] = 0.7
            notifyRegistered(microphone)
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                         && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micUnmutedHUD],
                         "the next gain change on the recovered headset follows the call and restores both inputs")
        }

        let arrivingInput = HAL.key(40)
        for captured in [microphone, arrivingInput] {
            prepare()
            HAL.devices = [10, 20]
            HAL.levels[secondInput] = 0.75
            mute()
            let pendingGain = HAL.pendingNotification(for: microphone)
            suite.expect(pendingGain != nil, "the old headset has a pending gain notification")
            HAL.dropListeners(forDevice: 10)
            HAL.devices.append(40)
            HAL.levels[microphone] = 0.8
            HAL.levels[arrivingInput] = 0.625
            record(captured.d)
            HAL.writes = []
            // The mute sweep sees all three inputs. Only its listener reconciliation fails to read the list.
            HAL.afterWrite = { HAL.readFails = [devicesChanged] }
            suite.expect(HAL.notifyIfRegistered(devicesChanged), "the HAL announces the device change")
            Queue.main.run()
            HAL.muteQueue.run()
            suite.expect(HAL.readFails.contains(devicesChanged) && HAL.levels[microphone] == 0
                         && HAL.levels[secondInput] == 0 && HAL.levels[arrivingInput] == 0
                         && !HAL.listeners.contains(microphone) && !HAL.listeners.contains(arrivingInput),
                         "the first sweep silences all inputs before the unreadable list prevents registration")
            HAL.readFails = []
            HAL.afterListenerAdd[captured] = {
                HAL.levels[captured] = 0.9
                pendingGain?()
            }
            Queue.drain()
            suite.expect(HAL.afterListenerAdd[captured] == nil && HAL.muteService.isMuted
                         && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0 && HAL.levels[arrivingInput] == 0
                         && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                         "an old headset callback cannot release any input while device \(captured.d) gains a listener")
            HAL.levels[captured] = 0.7
            notifyRegistered(captured)
            suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                         && HAL.levels[secondInput] == 0.75 && HAL.levels[arrivingInput] == 0.625
                         && Feedback.messages == [text.micUnmutedHUD],
                         "the next gain change on device \(captured.d) restores all three saved gains")
        }

        prepare()
        HAL.mute[10] = 0
        mute()
        HAL.ignoredWrites = [HAL.key(10, 0, kAudioDevicePropertyMute)]
        HAL.mute[10] = 0
        notify(selector: kAudioDevicePropertyMute)
        record()
        notify()
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0 && Feedback.messages.isEmpty,
                     "a switch cleared before capture cannot release mute when recording starts later")

        prepare()
        HAL.now = 60
        HAL.devices = [10, 20]
        HAL.uids[20] = "MSLoopbackDriverDevice_UID"
        HAL.levels[secondInput] = 0.75
        mute()
        // The loopback takes each mute and springs back, the way a virtual
        // driver that resets itself does, until it is put in backoff.
        for _ in 0..<3 {
            HAL.levels[secondInput] = 0.75
            notify(20)
        }
        suite.expect(HAL.muteService.retryDeadline != nil, "the loopback has a retry waiting")
        record()
        HAL.levels[microphone] = 0.7
        HAL.now += 0.25
        HAL.muteQueue.runTimers()
        notify()
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                        && Feedback.messages == [text.micUnmutedHUD],
                     "a loopback retry ahead of the microphone listener still follows the call's unmute")

        // The second input's write runs after the first input has been verified silent.
        prepare()
        HAL.devices = [10, 20]
        HAL.levels[secondInput] = 0.75
        record()
        HAL.afterWrite = { HAL.afterWrite = { HAL.levels[microphone] = 0.7 } }
        Feedback.messages = []
        HAL.muteService.setMuted(true)
        Queue.drain()
        suite.expect(HAL.muteService.isMuted && HAL.levels[microphone] == 0
                     && HAL.levels[secondInput] == 0 && Feedback.messages == [text.micMutedHUD],
                     "an opening before the first listeners are installed must be silenced before following the call")
        HAL.levels[microphone] = 0.7
        notifyRegistered(microphone)
        suite.expect(!HAL.muteService.isMuted && HAL.levels[microphone] == 0.5
                        && HAL.levels[secondInput] == 0.75 && Feedback.messages == [text.micMutedHUD, text.micUnmutedHUD],
                     "the next gain callback after the first confirmed mute follows the call")

        for reconnect in [false, true] {
            prepare()
            mute()
            HAL.devices.append(20)
            HAL.levels[secondInput] = 0.75
            notifyRegistered(devicesChanged)
            let service = HAL.muteService
            HAL.writeFails = [microphone, secondInput]
            service.setMuted(false)
            Queue.drain()
            suite.expect(service.isMuted && service.hasOutstandingClaims && HAL.levels[microphone] == 0
                         && HAL.levels[secondInput] == 0 && Feedback.messages == [text.micUnmutePartialHUD],
                         "a wholly rejected manual restore leaves both inputs muted")
            HAL.writeFails = []
            HAL.writes = []
            Feedback.messages = []
            record()
            if reconnect {
                let oldGain = HAL.pendingNotification(for: microphone)
                suite.expect(oldGain != nil, "the headset still has its original listener after the rejected restore")
                HAL.dropListeners(forDevice: 10)
                HAL.devices.append(40)
                HAL.levels[microphone] = 0.8
                suite.expect(HAL.notifyIfRegistered(devicesChanged), "one device-list event announces the arrival")
                oldGain?()
                Queue.drain()
                suite.expect(service.isMuted && HAL.levels[microphone] == 0 && HAL.levels[secondInput] == 0
                             && !HAL.writes.contains(secondInput) && Feedback.messages.isEmpty,
                             "the old headset callback after a rejected restore cannot release either input")
            }
            HAL.levels[microphone] = 0.7
            notifyRegistered(microphone)
            suite.expect(!service.isMuted && HAL.levels[microphone] == 0.5 && HAL.levels[secondInput] == 0.75
                         && Feedback.messages == [text.micUnmutedHUD],
                         "a call's next unmute restores both inputs after a failed manual restoration")
        }
    }
}
