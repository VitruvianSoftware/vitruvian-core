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
import CoreAudio
#endif
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#endif
import Foundation

/// One process the audio system says is capturing or playing.
public struct AudioProcessActivity: Equatable, Sendable {
    public let pid: pid_t
    public let bundleID: String
    public let capturingInput: Bool
    public let playingOutput: Bool

    public init(pid: pid_t, bundleID: String, capturingInput: Bool, playingOutput: Bool) {
        self.pid = pid
        self.bundleID = bundleID
        self.capturingInput = capturingInput
        self.playingOutput = playingOutput
    }
}

/// Which processes use the microphone and speakers right now.
public protocol AudioActivityProbing: Sendable {
    func activity() -> [AudioProcessActivity]
}

#if canImport(CoreAudio)
/// Core Audio's process objects (macOS 14.4 and later here): the same list a process tap uses.
///
/// Backed by Core Audio property listeners (`kAudioHardwarePropertyProcessObjectList` and per-call-app
/// `IsRunningInput`/`IsRunningOutput`) plus a 30 s safety resync, so steady idle ticks make
/// zero synchronous Mach IPC calls to `coreaudiod`.
public struct CoreAudioActivityProbe: AudioActivityProbing {
    private let impl: (any AudioActivityProbing)?

    public init(resyncInterval: TimeInterval = 30.0) {
        if #available(macOS 14.4, *) {
            self.impl = Cache(resyncInterval: resyncInterval)
        } else {
            self.impl = nil
        }
    }

    public func activity() -> [AudioProcessActivity] {
        impl?.activity() ?? []
    }

    @available(macOS 14.4, *)
    static func read() -> [AudioProcessActivity] {
        CoreAudioActivityProbe().activity()
    }

    @available(macOS 14.4, *)
    private final class Cache: AudioActivityProbing, @unchecked Sendable {
        private struct TrackedProcess {
            let pid: pid_t
            let bundleID: String
            let isCallApp: Bool
            var capturingInput: Bool
            var playingOutput: Bool
            var inputListener: AudioObjectPropertyListenerBlock?
            var outputListener: AudioObjectPropertyListenerBlock?
        }

        private let resyncInterval: TimeInterval
        private let lock = NSLock()
        private let listenerQueue = DispatchQueue(label: "dev.vitruvian.scribe.coreaudio.activity", qos: .utility)
        private var installedSystemListener = false
        private var systemListener: AudioObjectPropertyListenerBlock?
        private var tracked: [AudioObjectID: TrackedProcess] = [:]
        private var dirtyProcessList = true
        private var dirtyObjects: Set<AudioObjectID> = []
        private var lastFullSyncUptime: TimeInterval = -.infinity
        private var snapshot: [AudioProcessActivity] = []

        init(resyncInterval: TimeInterval) {
            self.resyncInterval = resyncInterval
        }

        deinit {
            let (sysBlock, toDetach) = lock.withLock {
                let s = systemListener
                systemListener = nil
                installedSystemListener = false
                let t = tracked
                tracked.removeAll()
                return (s, t)
            }
            if let sysBlock {
                var address = AudioObjectPropertyAddress(
                    mSelector: kAudioHardwarePropertyProcessObjectList,
                    mScope: kAudioObjectPropertyScopeGlobal,
                    mElement: kAudioObjectPropertyElementMain
                )
                AudioObjectRemovePropertyListenerBlock(
                    AudioObjectID(kAudioObjectSystemObject), &address, listenerQueue, sysBlock
                )
            }
            for (object, entry) in toDetach {
                Self.detachRunningListeners(from: object, input: entry.inputListener, output: entry.outputListener,
                                            queue: listenerQueue)
            }
        }

        func activity() -> [AudioProcessActivity] {
            let now = ProcessInfo.processInfo.systemUptime
            let (needListener, needFullSync, dirtyIDs, cachedSnapshot) = lock.withLock {
                let full = dirtyProcessList || (now - lastFullSyncUptime >= resyncInterval)
                return (!installedSystemListener, full, dirtyObjects, snapshot)
            }
            if !needListener && !needFullSync && dirtyIDs.isEmpty {
                return cachedSnapshot
            }
            if needListener {
                installSystemListenerIfNeeded()
            }
            if needFullSync {
                return fullSync(now: now)
            }
            return refreshDirtyObjects(dirtyIDs)
        }

        private func installSystemListenerIfNeeded() {
            let alreadyInstalled = lock.withLock {
                if installedSystemListener { return true }
                installedSystemListener = true
                return false
            }
            guard !alreadyInstalled else { return }

            var address = AudioObjectPropertyAddress(
                mSelector: kAudioHardwarePropertyProcessObjectList,
                mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            let block: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
                guard let self else { return }
                self.lock.withLock {
                    self.dirtyProcessList = true
                }
            }
            if AudioObjectAddPropertyListenerBlock(
                AudioObjectID(kAudioObjectSystemObject), &address, listenerQueue, block
            ) == noErr {
                lock.withLock { systemListener = block }
            } else {
                lock.withLock { installedSystemListener = false }
            }
        }

        private func fullSync(now: TimeInterval) -> [AudioProcessActivity] {
            let currentObjects = Self.readProcessObjectList()
            let currentSet = Set(currentObjects)
            let existing = lock.withLock { tracked }

            // Evict departed AudioObjectIDs and unregister their CoreAudio listener blocks.
            var removedEntries: [(AudioObjectID, TrackedProcess)] = []
            for (object, entry) in existing where !currentSet.contains(object) {
                removedEntries.append((object, entry))
            }
            for (object, entry) in removedEntries {
                Self.detachRunningListeners(from: object, input: entry.inputListener, output: entry.outputListener,
                                            queue: listenerQueue)
            }

            let own = getpid()
            let host = getppid()
            var nextTracked: [AudioObjectID: TrackedProcess] = [:]
            for object in currentObjects {
                if var entry = existing[object], !entry.bundleID.isEmpty {
                    if entry.isCallApp {
                        let (input, output) = Self.readRunningState(object)
                        entry.capturingInput = input
                        entry.playingOutput = output
                    }
                    nextTracked[object] = entry
                    continue
                }
                var pid: pid_t = 0
                guard ProcessTapAudioCapture.read(object, kAudioProcessPropertyPID, into: &pid),
                      pid > 0, pid != own, pid != host else {
                    if let stale = existing[object] {
                        Self.detachRunningListeners(from: object, input: stale.inputListener,
                                                    output: stale.outputListener, queue: listenerQueue)
                    }
                    continue
                }
                let bundleID = Self.readBundleID(object)
                let isCallApp = !bundleID.isEmpty && CallAppCatalog.app(forBundleID: bundleID) != nil
                var entry = TrackedProcess(
                    pid: pid,
                    bundleID: bundleID,
                    isCallApp: isCallApp,
                    capturingInput: false,
                    playingOutput: false,
                    inputListener: nil,
                    outputListener: nil
                )
                if isCallApp {
                    let (inBlock, outBlock) = attachRunningListeners(to: object)
                    entry.inputListener = inBlock
                    entry.outputListener = outBlock
                    let (input, output) = Self.readRunningState(object)
                    entry.capturingInput = input
                    entry.playingOutput = output
                }
                nextTracked[object] = entry
            }

            let nextSnapshot = Self.buildSnapshot(from: nextTracked)
            lock.withLock {
                tracked = nextTracked
                dirtyProcessList = false
                dirtyObjects.removeAll()
                lastFullSyncUptime = now
                snapshot = nextSnapshot
            }
            return nextSnapshot
        }

        private func refreshDirtyObjects(_ dirtyIDs: Set<AudioObjectID>) -> [AudioProcessActivity] {
            var currentTracked = lock.withLock { tracked }
            for object in dirtyIDs {
                guard var entry = currentTracked[object], entry.isCallApp else { continue }
                let (input, output) = Self.readRunningState(object)
                entry.capturingInput = input
                entry.playingOutput = output
                currentTracked[object] = entry
            }
            let nextSnapshot = Self.buildSnapshot(from: currentTracked)
            lock.withLock {
                for object in dirtyIDs {
                    if let updated = currentTracked[object] {
                        tracked[object] = updated
                    }
                    dirtyObjects.remove(object)
                }
                snapshot = nextSnapshot
            }
            return nextSnapshot
        }

        private func attachRunningListeners(
            to object: AudioObjectID
        ) -> (AudioObjectPropertyListenerBlock?, AudioObjectPropertyListenerBlock?) {
            let inputBlock: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
                self?.lock.withLock { _ = self?.dirtyObjects.insert(object) }
            }
            let outputBlock: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
                self?.lock.withLock { _ = self?.dirtyObjects.insert(object) }
            }
            var inAddr = AudioObjectPropertyAddress(
                mSelector: kAudioProcessPropertyIsRunningInput,
                mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            var outAddr = AudioObjectPropertyAddress(
                mSelector: kAudioProcessPropertyIsRunningOutput,
                mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            let attachedIn = AudioObjectAddPropertyListenerBlock(object, &inAddr, listenerQueue, inputBlock) == noErr
            let attachedOut = AudioObjectAddPropertyListenerBlock(object, &outAddr, listenerQueue, outputBlock) == noErr
            return (attachedIn ? inputBlock : nil, attachedOut ? outputBlock : nil)
        }

        private static func detachRunningListeners(
            from object: AudioObjectID,
            input: AudioObjectPropertyListenerBlock?,
            output: AudioObjectPropertyListenerBlock?,
            queue: DispatchQueue
        ) {
            if let input {
                var inAddr = AudioObjectPropertyAddress(
                    mSelector: kAudioProcessPropertyIsRunningInput,
                    mScope: kAudioObjectPropertyScopeGlobal,
                    mElement: kAudioObjectPropertyElementMain
                )
                AudioObjectRemovePropertyListenerBlock(object, &inAddr, queue, input)
            }
            if let output {
                var outAddr = AudioObjectPropertyAddress(
                    mSelector: kAudioProcessPropertyIsRunningOutput,
                    mScope: kAudioObjectPropertyScopeGlobal,
                    mElement: kAudioObjectPropertyElementMain
                )
                AudioObjectRemovePropertyListenerBlock(object, &outAddr, queue, output)
            }
        }

        private static func readProcessObjectList() -> [AudioObjectID] {
            let system = AudioObjectID(kAudioObjectSystemObject)
            var address = AudioObjectPropertyAddress(
                mSelector: kAudioHardwarePropertyProcessObjectList,
                mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            var size: UInt32 = 0
            guard AudioObjectGetPropertyDataSize(system, &address, 0, nil, &size) == noErr,
                  size > 0 else { return [] }
            var objects = [AudioObjectID](repeating: 0, count: Int(size) / MemoryLayout<AudioObjectID>.size)
            guard AudioObjectGetPropertyData(system, &address, 0, nil, &size, &objects) == noErr else { return [] }
            return objects
        }

        private static func readBundleID(_ object: AudioObjectID) -> String {
            var propertyAddress = AudioObjectPropertyAddress(
                mSelector: kAudioProcessPropertyBundleID,
                mScope: kAudioObjectPropertyScopeGlobal,
                mElement: kAudioObjectPropertyElementMain
            )
            var bundle: Unmanaged<CFString>?
            var bundleSize = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
            guard AudioObjectGetPropertyData(object, &propertyAddress, 0, nil, &bundleSize, &bundle) == noErr,
                  let value = bundle?.takeRetainedValue() else { return "" }
            return value as String
        }

        private static func readRunningState(_ object: AudioObjectID) -> (Bool, Bool) {
            var input: UInt32 = 0
            var output: UInt32 = 0
            ProcessTapAudioCapture.read(object, kAudioProcessPropertyIsRunningInput, into: &input)
            ProcessTapAudioCapture.read(object, kAudioProcessPropertyIsRunningOutput, into: &output)
            return (input != 0, output != 0)
        }

        private static func buildSnapshot(from tracked: [AudioObjectID: TrackedProcess]) -> [AudioProcessActivity] {
            tracked.keys.sorted().compactMap { object in
                guard let entry = tracked[object], entry.isCallApp,
                      entry.capturingInput || entry.playingOutput else { return nil }
                return AudioProcessActivity(
                    pid: entry.pid,
                    bundleID: entry.bundleID,
                    capturingInput: entry.capturingInput,
                    playingOutput: entry.playingOutput
                )
            }
        }
    }
}
#endif

/// Call apps Scribe recognises, from Hex's list.
public enum CallAppCatalog {
    public static let apps: [String: String] = [
        "us.zoom.xos": "Zoom",
        "com.microsoft.teams2": "Microsoft Teams",
        "com.microsoft.teams": "Microsoft Teams",
        "com.tinyspeck.slackmacgap": "Slack",
        "com.apple.FaceTime": "FaceTime",
        "com.cisco.webexmeetingsapp": "Webex",
        "com.webex.meetingmanager": "Webex",
        "Cisco-Systems.Spark": "Webex",
        "com.gather.GatherV2": "Gather",
        "app.tuple.app": "Tuple",
        "com.ringcentral.glip": "RingCentral",
        "com.electron.dialpad": "Dialpad",
        "com.logmein.goto": "GoTo",
        "com.electron.8x8---virtual-office": "8x8",
        "com.tencent.meeting": "Tencent Meeting",
        "com.tencent.tencentmeeting": "Tencent Meeting",
        "com.electron.lark": "Lark",
        "com.larksuite.larkApp": "Lark",
        "com.alibaba.DingTalkMac": "DingTalk",
        "com.tencent.WeWorkMac": "WeCom",
        "io.aircall.workspace": "Aircall",
        "ca.illusive.openphone": "OpenPhone",
        "Mattermost.Desktop": "Mattermost",
        "com.nextcloud.talk.mac": "Nextcloud Talk",
        "inc.wonder.roam": "Roam",
        "com.apple.mobilephone": "Phone",
        // Chat apps that also call: they hold the microphone for voice notes too.
        "net.whatsapp.WhatsApp": "WhatsApp",
        "com.hnc.Discord": "Discord",
        "org.whispersystems.signal-desktop": "Signal",
        "ru.keepcoder.Telegram": "Telegram",
        "com.tencent.xinWeChat": "WeChat",
        "jp.naver.line.mac": "LINE",
        "im.riot.app": "Element",
        "com.viber.osx": "Viber",
        "com.kakao.KakaoTalkMac": "KakaoTalk",
        "com.vng.zalo": "Zalo",
        // Browsers: Google Meet, Teams and Zoom on the web, and the rest.
        "com.google.Chrome": "Google Chrome",
        "com.apple.Safari": "Safari",
        "org.mozilla.firefox": "Firefox",
        "com.microsoft.edgemac": "Microsoft Edge",
        "com.brave.Browser": "Brave",
        "company.thebrowser.Browser": "Arc",
        "com.vivaldi.Vivaldi": "Vivaldi",
        "com.operasoftware.Opera": "Opera",
    ]

    /// Apps that also take the microphone for things that are not calls: wait 20 s, not 2 s.
    public static let slowToTrust: Set<String> = [
        "net.whatsapp.WhatsApp", "com.hnc.Discord", "org.whispersystems.signal-desktop", "ru.keepcoder.Telegram",
        "com.tencent.xinWeChat", "jp.naver.line.mac", "im.riot.app", "com.viber.osx", "com.kakao.KakaoTalkMac",
        "com.vng.zalo", "com.google.Chrome", "com.apple.Safari", "org.mozilla.firefox", "com.microsoft.edgemac",
        "com.brave.Browser", "company.thebrowser.Browser", "com.vivaldi.Vivaldi", "com.operasoftware.Opera",
    ]

    /// Helpers that do an app's audio, mapped to the app.
    static let helpers: [String: String] = [
        "com.apple.WebKit.GPU": "com.apple.Safari",
        "com.apple.WebKit.WebContent": "com.apple.Safari",
        "com.apple.avconferenced": "com.apple.FaceTime",
        "us.zoom.caphost": "us.zoom.xos",
        "us.zoom.CptHost": "us.zoom.xos",
    ]

    /// The call app a process belongs to, or nil when it is not one.
    public static func app(forBundleID bundleID: String) -> String? {
        if apps[bundleID] != nil { return bundleID }
        if let parent = helpers[bundleID] { return parent }
        // `com.google.Chrome.helper`, `com.microsoft.teams2.helper.Renderer`, …
        var candidate = bundleID
        while let dot = candidate.lastIndex(of: ".") {
            candidate = String(candidate[..<dot])
            if apps[candidate] != nil { return candidate }
        }
        return nil
    }

    public static func name(of bundleID: String) -> String {
        apps[bundleID] ?? bundleID
    }
}

/// When a call app has held the microphone long enough to offer recording, and when a call
/// has ended. Hex's timing: 2 s for call apps, 20 s for browsers and chat apps; a dropout
/// under 2 s is ignored; an app dismissed is not offered again until it has been off the
/// microphone for 60 s.
public struct MeetingDetectionTracker: Sendable {
    public enum Event: Equatable, Sendable {
        case callStarted(bundleID: String)
        case callEnded(bundleID: String)
    }

    public var stableFor: TimeInterval = 2
    public var slowStableFor: TimeInterval = 20
    public var dropoutTolerance: TimeInterval = 2
    public var endedAfter: TimeInterval = 3
    public var snoozeUntilOffFor: TimeInterval = 60

    private var firstSeen: [String: Date] = [:]
    private var lastSeen: [String: Date] = [:]
    private var active: Set<String> = []
    private var snoozed: Set<String> = []

    public init() {}

    /// The calls under way.
    public var activeCalls: Set<String> { active }

    /// Feeds which call apps use the microphone (and, for apps already in a call, the
    /// speakers: some drop the microphone while muted) and answers what changed. `trusted`
    /// apps get the call apps' short wait even if they are browsers or chat apps: a browser
    /// with a call open in a tab, any app during a calendar meeting.
    public mutating func update(_ activity: [AudioProcessActivity], now: Date, trusted: Set<String> = []) -> [Event] {
        var present = Set<String>()
        for process in activity {
            guard let app = CallAppCatalog.app(forBundleID: process.bundleID) else { continue }
            if process.capturingInput || (active.contains(app) && process.playingOutput) {
                present.insert(app)
            }
        }
        var events: [Event] = []
        for app in present {
            if let last = lastSeen[app], now.timeIntervalSince(last) > dropoutTolerance + 8 {
                firstSeen[app] = now
            }
            if firstSeen[app] == nil { firstSeen[app] = now }
            lastSeen[app] = now
            let wait = CallAppCatalog.slowToTrust.contains(app) && !trusted.contains(app) ? slowStableFor : stableFor
            if !active.contains(app), !snoozed.contains(app),
               let first = firstSeen[app], now.timeIntervalSince(first) >= wait {
                active.insert(app)
                events.append(.callStarted(bundleID: app))
            }
        }
        for app in Array(lastSeen.keys) where !present.contains(app) {
            guard let last = lastSeen[app] else { continue }
            let gone = now.timeIntervalSince(last)
            if active.contains(app), gone >= endedAfter {
                active.remove(app)
                events.append(.callEnded(bundleID: app))
            }
            if snoozed.contains(app), gone >= snoozeUntilOffFor {
                snoozed.remove(app)
            }
            if !active.contains(app), !snoozed.contains(app), gone > snoozeUntilOffFor {
                lastSeen[app] = nil
                firstSeen[app] = nil
            }
        }
        return events.sorted { "\($0)" < "\($1)" }
    }

    /// The person answered or dismissed the offer: stay quiet until this app's call is over.
    public mutating func snooze(_ bundleID: String) {
        snoozed.insert(bundleID)
    }

    /// Seconds since `bundleID` last used the microphone (or speakers, in a call).
    public func secondsSinceSeen(_ bundleID: String, now: Date) -> TimeInterval? {
        lastSeen[bundleID].map { now.timeIntervalSince($0) }
    }
}
