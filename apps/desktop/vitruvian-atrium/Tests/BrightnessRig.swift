// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

import CoreAudio
import CoreGraphics
import Foundation
import VitruvianAtriumCore
import VitruvianAtriumServices

/// A desk of scripted displays for the production `BrightnessService`: what
/// the system reports about each display, a DDC monitor behind each external
/// one, their gamma curves, the reconfiguration call and the lid. The work
/// queue and the main queue wait until drained, and every clock is the
/// rig's, so nothing reaches a real screen or waits on time.
///
/// Everything here runs on the test's own thread; the `@unchecked Sendable`
/// classes only let the service's work-queue closures reach the fakes.
enum BrightnessRig {
    /// Work waits here until drained, in the order it was queued.
    nonisolated final class Queue: @unchecked Sendable {
        var pending: [() -> Void] = []
        func drain() {
            var count = 0
            while !pending.isEmpty {
                count += 1
                precondition(count < 500, "the display work must settle")
                pending.removeFirst()()
            }
        }
    }

    /// An external monitor that speaks DDC/CI: it answers a luminance read
    /// with the real reply format and takes Set VCP writes. One with
    /// speakers answers their volume and, when it has one, their mute.
    nonisolated final class Monitor: @unchecked Sendable {
        var current: UInt16
        var maximum: UInt16
        var answersReads = true
        var acceptsWrites = true
        /// Reached through the MCDP29XX converter behind a built-in HDMI
        /// port: its DDC service reports that provider class, and the
        /// converter accepts packets at the standard address and drops them.
        var behindConverter = false
        /// The I2C address the monitor's commands reach it on.
        var listeningAddress: UInt32 {
            BrightnessSupport.ddcChipAddress(
                epicProviderClass: behindConverter ? BrightnessSupport.hdmiConverterProviderClass : nil)
        }
        /// Commands sent to an address the monitor does not hear.
        private(set) var misaddressed = 0
        /// The speakers' raw level; nil for a monitor without speakers,
        /// which never answers their controls.
        var speakerLevel: UInt16?
        var speakerMaximum: UInt16 = 100
        /// The MCCS mute; nil when the monitor has no such control.
        var speakerMuted: Bool?
        /// What an unmuted speaker reports on the mute control (2 by MCCS, 0 on zero-latched monitors).
        var speakerUnmutedReads = BrightnessSupport.audioUnmutedValue
        /// Takes speaker volume writes and then keeps its old level.
        var ignoresSpeakerLevel = false
        var rejectsSpeakerVolume = false
        var rejectsSpeakerUnmute = false
        var rejectsSpeakerMute = false
        var answersSpeakerVolumeRead = true
        /// What the MCCS version control (`0xDF`) answers, if any.
        var mccsVersion: UInt16?
        var speakerMuteImageByte: UInt8 = 0
        var speakerMuteMaximum: UInt16 = 2
        private(set) var versionReadAttempts = 0
        /// The level some firmware puts back when it is unmuted.
        var levelOnUnmute: UInt16?
        /// Takes the command that mutes and stays audible.
        var ignoresMute = false
        /// Runs once an unmute has landed, before the monitor answers again.
        var afterUnmute: (() -> Void)?
        /// Runs at each speaker write, before it lands.
        var onSpeakerWrite: (() -> Void)?
        /// Runs on each speaker DDC read request.
        var onSpeakerRead: ((UInt8) -> Void)?
        /// Every speaker write that reached the monitor, once per command:
        /// "volume:<raw>" or "mute:on" / "mute:off".
        private(set) var speakerWrites: [String] = []
        /// Every physical speaker write call before retry deduplication.
        private(set) var speakerSendAttempts: [String] = []
        private(set) var lastSpeakerPacket: [UInt8] = []
        /// The speaker control the last read request asked about.
        private var speakerRequest: UInt8?
        /// Every luminance value written, once per command: the service
        /// sends each packet more than once inside one command.
        private(set) var written: [UInt16] = []
        /// How many times the level was asked for.
        private(set) var reads = 0
        private var requested = false
        private var lastPacket: [UInt8]?

        init(current: UInt16, maximum: UInt16 = 100) {
            self.current = current
            self.maximum = maximum
        }

        func misaddress() -> Int32 {
            misaddressed += 1
            return 0
        }

        func forgetWrites() {
            written = []
            speakerWrites = []
            speakerSendAttempts = []
            lastSpeakerPacket = []
            lastPacket = nil
        }

        /// One DDC command ended or began: the next packet is a new write.
        func commandBoundary() {
            lastPacket = nil
        }

        func write(_ bytes: UnsafeMutableRawPointer, count: UInt32) -> Int32 {
            guard acceptsWrites else { return 1 }
            let packet = Array(UnsafeBufferPointer(start: bytes.assumingMemoryBound(to: UInt8.self),
                                                   count: Int(count)))
            if packet == BrightnessSupport.readRequestPacket(code: BrightnessSupport.luminanceCode) {
                if !requested { reads += 1 }
                requested = true
                speakerRequest = nil
                lastPacket = nil
                return 0
            }
            for code in [BrightnessSupport.audioVolumeCode, BrightnessSupport.audioMuteCode,
                         BrightnessSupport.mccsVersionCode]
                where packet == BrightnessSupport.readRequestPacket(code: code) {
                if code == BrightnessSupport.mccsVersionCode, speakerRequest != code {
                    versionReadAttempts += 1
                }
                speakerRequest = code
                requested = false
                lastPacket = nil
                return 0
            }
            if packet.count == 6, speakerLevel != nil,
               packet[2] == BrightnessSupport.audioVolumeCode || packet[2] == BrightnessSupport.audioMuteCode {
                let value = UInt16(packet[3]) << 8 | UInt16(packet[4])
                lastSpeakerPacket = packet
                speakerSendAttempts.append(packet[2] == BrightnessSupport.audioVolumeCode ? "volume:\(value)"
                                           : (value == BrightnessSupport.audioMutedValue ? "mute:on" : "mute:off"))
                if packet != lastPacket {
                    if packet[2] == BrightnessSupport.audioVolumeCode {
                        if rejectsSpeakerVolume { return 1 }
                        onSpeakerWrite?()
                        speakerWrites.append("volume:\(value)")
                        if !ignoresSpeakerLevel { speakerLevel = value }
                    } else if speakerMuted != nil {
                        if value == BrightnessSupport.audioUnmutedValue && rejectsSpeakerUnmute { return 1 }
                        if value == BrightnessSupport.audioMutedValue && rejectsSpeakerMute { return 1 }
                        onSpeakerWrite?()
                        speakerWrites.append(value == BrightnessSupport.audioMutedValue ? "mute:on" : "mute:off")
                        let mutes = value == BrightnessSupport.audioMutedValue
                        if !mutes || !ignoresMute { speakerMuted = mutes }
                        if value == BrightnessSupport.audioUnmutedValue {
                            if let levelOnUnmute { speakerLevel = levelOnUnmute }
                            afterUnmute?()
                        }
                    }
                }
                lastPacket = packet
                return 0
            }
            if packet.count == 6, packet[2] == BrightnessSupport.luminanceCode {
                let value = UInt16(packet[3]) << 8 | UInt16(packet[4])
                if packet != lastPacket { written.append(value) }
                lastPacket = packet
                current = value
            }
            return 0
        }

        func read(_ bytes: UnsafeMutableRawPointer, count: UInt32) -> Int32 {
            if let code = speakerRequest {
                speakerRequest = nil
                onSpeakerRead?(code)
                if code == BrightnessSupport.mccsVersionCode {
                    guard answersReads, let mccsVersion else { return 1 }
                    return reply(code: code, current: mccsVersion, maximum: 0, into: bytes, count: count)
                }
                guard answersReads, let level = speakerLevel else { return 1 }
                if code == BrightnessSupport.audioVolumeCode {
                    guard answersSpeakerVolumeRead else { return 1 }
                    return reply(code: code, current: level, maximum: speakerMaximum, into: bytes, count: count)
                }
                guard let muted = speakerMuted else { return 1 }
                let audio = muted ? BrightnessSupport.audioMutedValue : speakerUnmutedReads
                return reply(code: code, current: UInt16(speakerMuteImageByte) << 8 | audio,
                             maximum: speakerMuteMaximum, into: bytes, count: count)
            }
            guard answersReads, requested else { return 1 }
            requested = false
            return reply(code: BrightnessSupport.luminanceCode, current: current, maximum: maximum,
                         into: bytes, count: count)
        }

        private func reply(code: UInt8, current: UInt16, maximum: UInt16,
                           into bytes: UnsafeMutableRawPointer, count: UInt32) -> Int32 {
            var reply: [UInt8] = [0x6E, 0x88, 0x02, 0x00, code, 0x00,
                                  UInt8(maximum >> 8), UInt8(maximum & 0xFF),
                                  UInt8(current >> 8), UInt8(current & 0xFF)]
            reply.append(reply.reduce(UInt8(0x50)) { $0 ^ $1 })
            let target = bytes.assumingMemoryBound(to: UInt8.self)
            for (index, byte) in reply.prefix(Int(count)).enumerated() { target[index] = byte }
            return 0
        }
    }

    /// One display as the system describes it.
    nonisolated final class Display: @unchecked Sendable {
        let id: CGDirectDisplayID
        var online = true
        var active = true
        var builtIn = false
        var asleep = false
        var virtual = false
        /// The display whose picture it shows, while it mirrors one.
        var mirrorSource: CGDirectDisplayID?
        var fingerprint: String
        /// Where it hangs off the IORegistry, which keys its DDC path.
        var location: String
        /// The registry entry of its DDC endpoint; another one once the
        /// monitor left and came back, nil when it has none.
        var registryEntryID: UInt64?
        /// The level the system pipeline reports; nil when it does not answer.
        var systemLevel: Float?
        var monitor: Monitor?
        /// The display's own curve; nil when it cannot be read.
        var curve: BrightnessService.GammaCurve? = Display.identityCurve
        /// What is on screen now, and every curve written.
        var shown: BrightnessService.GammaCurve?
        var gammaWrites: [BrightnessService.GammaCurve] = []

        static let identityCurve = BrightnessService.GammaCurve(red: [0, 0.5, 1], green: [0, 0.5, 1],
                                                              blue: [0, 0.5, 1])

        init(id: CGDirectDisplayID, monitor: Monitor? = nil, systemLevel: Float? = nil) {
            self.id = id
            self.monitor = monitor
            self.systemLevel = systemLevel
            fingerprint = "monitor-\(id)"
            registryEntryID = UInt64(id)
            location = "port-\(id)"
        }

        /// The DDC path the service keys this display's choices by.
        var pathKey: String { "\(fingerprint)|\(location)" }
        /// The picture's scale: 1 for its own curve, lower while dimmed.
        var pictureScale: Float? {
            guard let shown, let curve, let peak = curve.red.last, peak > 0 else { return nil }
            return (shown.red.last ?? 0) / peak
        }
    }

    /// The system brightness pipeline, and what its easing call does.
    enum Easing { case lands, refused, ignored }

    nonisolated final class Desk: @unchecked Sendable {
        let work = Queue()
        let main = Queue()
        var displays: [Display] = []
        let defaults: UserDefaults
        private let suiteName: String
        var clock = Date(timeIntervalSince1970: 1_000_000)
        private var uptime: UInt64 = 0

        // System pipeline
        var easing = Easing.lands
        var easingAvailable = true
        var systemCalls: [String] = []

        // Display power
        var configureAvailable = true
        var configureSucceeds = true
        var configurations: [String] = []
        /// What the lid reads. Scripted reads are taken first.
        var lidClosed: Bool? = false
        var lidReads: [Bool?] = []
        var lidSubscriptions = 0
        var lidStops = 0
        /// Runs while subscribing, before the service rechecks the lid.
        var onLidSubscribe: (() -> Void)?
        /// Runs inside each reconfiguration, before it takes effect: what the
        /// service has saved by then is what a crash at that moment leaves.
        var onConfigure: ((CGDirectDisplayID, Bool) -> Void)?
        private var lidChanged: (@MainActor () -> Void)?
        var isWatchingLid: Bool { lidChanged != nil }

        /// DDC writes and picture changes in the order they reached a screen.
        var events: [String] = []
        var gammaSucceeds = true

        // Island and overlay
        var islandShowsBrightness = false
        /// Whether the island is open, where its slider shows a key's move.
        var islandOpen = false
        var overlays: [String] = []

        /// The names the main thread reads from the screens.
        var screenNames: [CGDirectDisplayID: String] = [:]
        /// How many times the display list or a display's description was
        /// asked for: each one is a question for the display server.
        private(set) var displayQueries = 0
        /// What the service's main-thread check answers.
        var onMainThread = true
        /// Runs at each DDC pause, just before a write reaches the bus.
        var beforePause: (() -> Void)?

        let screens = NotificationCenter()
        let workspace = NotificationCenter()
        /// Where the screen-unlocked notification is posted.
        let unlocks = NotificationCenter()
        /// Whether the lock screen is up; nil when the session cannot be read.
        var screenLocked: Bool? = false
        /// Delayed main-thread work, run with `runDelayed()`.
        var delayed: [DispatchWorkItem] = []

        // Sound output
        /// The device the Mac plays through; nil when there is none.
        var soundOutput: BrightnessService.SoundOutput.Device?
        /// Whether macOS can set that device's volume itself.
        var soundOutputSettable = false
        /// How many times the service said which monitor carries the sound
        /// may have changed, and whether the volume keys may have.
        var soundRouteChanges = 0
        var volumeKeyChanges = 0
        var speakerFeedbackClicks = 0
        var endpointLookups = 0
        private var soundOutputChanged: (@MainActor () -> Void)?
        var isWatchingSoundOutput: Bool { soundOutputChanged != nil }

        /// The Mac starts playing through another device: the service hears
        /// about it on the main queue, as from CoreAudio.
        func playThrough(_ device: BrightnessService.SoundOutput.Device?) {
            soundOutput = device
            if let soundOutputChanged {
                main.pending.append { MainActor.assumeIsolated { soundOutputChanged() } }
            }
        }

        /// `custom` stands in for the rig's own scratch suite; its owner
        /// clears it.
        init(defaults custom: UserDefaults? = nil) {
            let suiteName = "vitru.tests.brightness-rig-\(UUID().uuidString)"
            self.suiteName = suiteName
            defaults = custom ?? ScratchDefaults.suite(named: suiteName)!
        }

        func tearDown() {
            defaults.removePersistentDomain(forName: suiteName)
        }

        func display(_ id: CGDirectDisplayID) -> Display {
            displays.first { $0.id == id }!
        }

        func drain() {
            while !work.pending.isEmpty || !main.pending.isEmpty {
                work.drain()
                main.drain()
            }
        }

        func runDelayed() {
            let items = delayed
            delayed = []
            for item in items where !item.isCancelled { item.perform() }
            drain()
        }

        func advance(seconds: TimeInterval) {
            clock = clock.addingTimeInterval(seconds)
        }

        /// The lid moves: the service hears about it on the main queue.
        func lidMoved(closed: Bool?) {
            lidClosed = closed
            if let lidChanged { main.pending.append { MainActor.assumeIsolated { lidChanged() } } }
        }

        private func readLid() -> Bool? {
            lidReads.isEmpty ? lidClosed : lidReads.removeFirst()
        }

        var environment: BrightnessService.Environment {
            BrightnessService.Environment(
                work: { [work] job in work.pending.append(job) },
                workSync: { job in job() },
                main: { [main] job in main.pending.append { MainActor.assumeIsolated { job() } } },
                defaults: defaults,
                now: { [unowned self] in self.clock },
                hardware: hardware,
                power: power,
                screenNotifications: screens,
                wakeNotifications: workspace,
                schedule: { [unowned self] _, item in self.delayed.append(item) },
                showInIsland: { [unowned self] _ in self.islandShowsBrightness },
                showOverlay: { [unowned self] id, level in
                    self.overlays.append("\(id):\(String(format: "%.3f", level))")
                },
                tearDownOverlay: {},
                followsKeys: false,
                islandIsOpen: { [unowned self] in self.islandOpen },
                isMainThread: { [unowned self] in self.onMainThread },
                unlockNotifications: unlocks,
                soundOutput: sound)
        }

        private var sound: BrightnessService.SoundOutput {
            BrightnessService.SoundOutput(
                current: { [unowned self] in self.soundOutput },
                hasSettableVolume: { [unowned self] _ in self.soundOutputSettable },
                read: { [work] job in work.pending.append(job) },
                observe: { [unowned self] changed in
                    self.soundOutputChanged = changed
                    return { [unowned self] in self.soundOutputChanged = nil }
                },
                routeChanged: { [unowned self] in self.soundRouteChanges += 1 },
                keysChanged: { [unowned self] in self.volumeKeyChanges += 1 },
                playVolumeFeedback: { [unowned self] in self.speakerFeedbackClicks += 1 })
        }

        private var hardware: BrightnessService.Hardware {
            var ease: ((CGDirectDisplayID, Float) -> Int32)?
            if easingAvailable {
                ease = { [unowned self] id, change in
                    self.systemCalls.append("ease \(change)")
                    switch self.easing {
                    case .lands:
                        let display = self.displays.first { $0.id == id }
                        display?.systemLevel = (display?.systemLevel ?? 0) + change
                        return 0
                    case .refused: return 1000
                    case .ignored: return 0
                    }
                }
            }
            return BrightnessService.Hardware(
                onlineDisplays: { [unowned self] in
                    self.displayQueries += 1
                    return self.displays.filter(\.online).map(\.id)
                },
                activeDisplays: { [unowned self] in
                    self.displayQueries += 1
                    return Set(self.displays.filter { $0.online && $0.active }.map(\.id))
                },
                info: { [unowned self] id in
                    self.displayQueries += 1
                    guard let display = self.displays.first(where: { $0.id == id }) else { return nil }
                    // The IOKit key that names a display's registry location.
                    return ["IODisplayLocation": display.location,
                            "kCGDisplayIsVirtualDevice": display.virtual] as NSDictionary
                },
                mirrorSource: { [unowned self] id in self.displays.first { $0.id == id }?.mirrorSource },
                isBuiltIn: { [unowned self] id in self.displays.first { $0.id == id }?.builtIn ?? false },
                isAsleep: { [unowned self] id in self.displays.first { $0.id == id }?.asleep ?? false },
                fingerprint: { [unowned self] id in self.displays.first { $0.id == id }?.fingerprint ?? "" },
                screenNames: { [unowned self] in self.screenNames },
                getBrightness: { [unowned self] id, level in
                    guard let reported = self.displays.first(where: { $0.id == id })?.systemLevel else { return 1 }
                    level.pointee = reported
                    return 0
                },
                setBrightness: { [unowned self] id, value in
                    self.systemCalls.append("set \(value)")
                    self.displays.first { $0.id == id }?.systemLevel = value
                    return 0
                },
                setBrightnessSmooth: ease,
                externalServices: { [unowned self] in
                    self.displays.enumerated().compactMap { index, display in
                        guard display.online, let monitor = display.monitor else { return nil }
                        return BrightnessService.ExternalService(
                            identity: BrightnessSupport.ServiceIdentity(ioDisplayLocation: display.location,
                                                                        ordinal: index + 1),
                            service: monitor, registryEntryID: display.registryEntryID,
                            chipAddress: BrightnessSupport.ddcChipAddress(
                                epicProviderClass: monitor.behindConverter
                                    ? BrightnessSupport.hdmiConverterProviderClass : nil))
                    }
                },
                endpointIsConnected: { [unowned self] entry in
                    self.endpointLookups += 1
                    return entry != nil && self.displays.contains { $0.online && $0.registryEntryID == entry }
                },
                writeI2C: { [unowned self] service, chip, _, bytes, count in
                    let monitor = service as! Monitor
                    // The converter takes a packet for the wrong address and
                    // passes nothing on.
                    guard chip == monitor.listeningAddress else { return monitor.misaddress() }
                    let before = monitor.written.count
                    let result = monitor.write(bytes, count: count)
                    if monitor.written.count > before, let value = monitor.written.last {
                        self.events.append("ddc:\(value)")
                    }
                    return result
                },
                readI2C: { service, chip, _, bytes, count in
                    let monitor = service as! Monitor
                    guard chip == monitor.listeningAddress else { _ = monitor.misaddress(); return 1 }
                    return monitor.read(bytes, count: count)
                },
                pause: { [unowned self] _ in self.beforePause?() },
                uptimeMicroseconds: { [unowned self] in
                    // Read at the start and end of every DDC command.
                    for display in self.displays { display.monitor?.commandBoundary() }
                    self.uptime += 100_000
                    return self.uptime
                },
                readGamma: { [unowned self] id, _ in self.displays.first { $0.id == id }?.curve },
                writeGamma: { [unowned self] id, curve in
                    guard let display = self.displays.first(where: { $0.id == id }) else { return false }
                    let peak = display.curve?.red.last ?? 1
                    self.events.append("picture:\((curve.red.last ?? 0) / (peak > 0 ? peak : 1))")
                    guard self.gammaSucceeds else { return false }
                    display.gammaWrites.append(curve)
                    display.shown = curve
                    return true
                })
        }

        private var power: BrightnessService.Power {
            var configure: (@MainActor (CGDirectDisplayID, Bool) -> Bool)?
            if configureAvailable {
                configure = { [unowned self] id, enabled in
                    self.onConfigure?(id, enabled)
                    self.configurations.append("\(enabled ? "on" : "off"):\(id)")
                    self.events.append("\(enabled ? "on" : "off"):\(id)")
                    guard self.configureSucceeds else { return false }
                    // A disabled display leaves even the online list.
                    if let display = self.displays.first(where: { $0.id == id }) {
                        display.online = enabled
                        display.active = enabled
                    }
                    return true
                }
            }
            return BrightnessService.Power(
                configure: configure,
                lidClosed: { [unowned self] in self.readLid() },
                observeLid: { [unowned self] changed in
                    self.lidSubscriptions += 1
                    self.lidChanged = changed
                    self.onLidSubscribe?()
                    return { [unowned self] in
                        self.lidStops += 1
                        self.lidChanged = nil
                    }
                },
                screenIsLocked: { [unowned self] in self.screenLocked ?? true })
        }
    }
}
