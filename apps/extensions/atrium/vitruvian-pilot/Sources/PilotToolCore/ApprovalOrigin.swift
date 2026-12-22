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

import AppKit
import CoreGraphics
import Foundation
import FreefallClient
import FreefallCore
import Security

/// Allow counts only when a person gives it. Another program can press the
/// pill or the panel's button too: a second screen agent, a clicker or a
/// script. macOS stamps every click and key with the process that posted it
/// (0: a real mouse, trackpad or keyboard; a poster that writes 0 itself is
/// stamped again, measured on macOS 27.3 on 2026-12-22) and with
/// the app it goes to, so while a confirmation waits Pilot listens for the
/// ones that go to an app offering Allow, and a yes needs one of those from a
/// person just before it.
///
/// Not covered: a program that presses the button through accessibility
/// within `window` of a person's own click in one of those apps, or at any
/// time while VoiceOver or Switch Control is on.
public final class ApprovalOrigin {
    /// One press that could have pressed Allow.
    public struct Press: Equatable, Sendable {
        /// The process that posted it; 0 is hardware.
        public var pid: pid_t
        /// Freefall's own tag was on it.
        public var ours: Bool
        /// System uptime, seconds.
        public var time: Double
        public init(pid: pid_t, ours: Bool = false, time: Double) {
            self.pid = pid
            self.ours = ours
            self.time = time
        }
    }

    /// Seconds between letting go of the button or key and the answer it
    /// caused: the panel's way through Atrium.
    public static let window = 1.5

    public static let notAPerson = "no click or key press of yours came with it"
    public static let cannotTell = "macOS does not let Pilot see where the click came from"

    /// Why a yes does not count, or nil. `trusted` says whether a program may
    /// answer for the person (`carriesAPerson`); `assistive`: VoiceOver or
    /// Switch Control is on, which press buttons without any event.
    public static func refusal(last: Press?, now: Double, listening: Bool, assistive: Bool,
                               viaAccessibility: Bool = false, trusted: (pid_t) -> Bool) -> String? {
        // The pill's own accessibility action: no click or key does that.
        if viaAccessibility { return assistive ? nil : notAPerson }
        if let last, now - last.time <= window {
            if last.ours { return "Pilot posted that click itself" }
            if last.pid == 0 || trusted(last.pid) { return nil }
            return "another program (\(name(of: last.pid))) pressed it"
        }
        if assistive { return nil }
        return listening ? notAPerson : cannotTell
    }

    static func name(of pid: pid_t) -> String {
        NSRunningApplication(processIdentifier: pid)?.localizedName ?? "process \(pid)"
    }

    /// Programs that carry a person's own hand from another device or for an
    /// assistive one, by who signed them.
    public static let remoteControl = [
        "com.apple.screensharing.agent", "com.apple.screensharing.daemon", "com.apple.AppleVNCServer",
        "com.apple.RemoteDesktopAgent", "com.apple.universalcontrol", "com.apple.inputmethod.AssistiveControl",
    ].map { "anchor apple and identifier \"\($0)\"" } + [
        "com.vitruviansoftware.wand", "com.vitruviansoftware.remote.agent",
    ].map { "anchor apple generic and certificate leaf[subject.OU] = \"Q5MH753M3F\" and identifier \"\($0)\"" }

    /// Vitruvian Remote's helper on this Mac: Atrium's tool, or its own app.
    /// Both are built or signed ad hoc, so no signature tells them apart from
    /// a copy: where they are installed does. This stops an agent that clicks
    /// Allow, not malware that replaces the helper.
    public static func remoteHelpers(home: String = NSHomeDirectory()) -> [String] {
        ["com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.remote/bin/vitruvian-remote-agent",
         "com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app/Contents/MacOS/vitruvian-remote-agent"]
            .map { "\(home)/Library/Application Support/\($0)" }
    }

    /// Whether `pid` passes on what a person does on another device.
    public static func carriesAPerson(_ pid: pid_t) -> Bool {
        remoteHelpers().contains(path(of: pid) ?? "") || meets(pid, remoteControl)
    }

    /// The program file `pid` runs.
    public static func path(of pid: pid_t) -> String? {
        var buffer = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
        return proc_pidpath(pid, &buffer, UInt32(buffer.count)) > 0 ? String(cString: buffer) : nil
    }

    /// Whether the running process `pid` meets one of the code `requirements`.
    public static func meets(_ pid: pid_t, _ requirements: [String]) -> Bool {
        var code: SecCode?
        guard SecCodeCopyGuestWithAttributes(nil, [kSecGuestAttributePid: pid] as CFDictionary, [], &code) == errSecSuccess,
              let code else { return false }
        return requirements.contains { text in
            var requirement: SecRequirement?
            guard SecRequirementCreateWithString(text as CFString, [], &requirement) == errSecSuccess else { return false }
            return SecCodeCheckValidity(code, [], requirement) == errSecSuccess
        }
    }

    /// The press an event is, or nil when it cannot press Allow: a left click,
    /// Return, Enter or Space that goes to an app offering it. Letting go
    /// counts as well: that is when a button acts.
    public static func press(_ type: CGEventType, _ event: CGEvent, time: Double, offersAllow: (pid_t) -> Bool) -> Press? {
        switch type {
        case .leftMouseDown, .leftMouseUp: break
        case .keyDown, .keyUp: guard [36, 49, 76].contains(event.getIntegerValueField(.keyboardEventKeycode)) else { return nil }
        default: return nil
        }
        guard offersAllow(pid_t(truncatingIfNeeded: event.getIntegerValueField(.eventTargetUnixProcessID))) else { return nil }
        return Press(pid: pid_t(truncatingIfNeeded: event.getIntegerValueField(.eventSourceUnixProcessID)),
                     ours: InjectedInput.isOurs(event), time: time)
    }

    /// The apps that offer Allow: Pilot (the companion's pill), Atrium (the
    /// panel) and macOS's notifications.
    public static func offersAllow(_ pid: pid_t) -> Bool {
        pid == getpid() || ["com.vitruviansoftware.vitruvian", "com.apple.notificationcenterui"]
            .contains(NSRunningApplication(processIdentifier: pid)?.bundleIdentifier)
    }

    private var tap: CFMachPort?
    private var source: CFRunLoopSource?
    private var last: Press?

    public init() {}
    deinit { stop() }

    /// Listens while a confirmation waits (main thread). Nothing it sees is
    /// kept but the last press, and it never holds an event up. Only this tap,
    /// after macOS has picked the receiver, says which app an event goes to.
    public func listen(_ on: Bool) {
        guard on else { stop(); return }
        last = nil
        guard tap == nil else { return }
        let types: [CGEventType] = [.leftMouseDown, .leftMouseUp, .keyDown, .keyUp]
        let mask = types.reduce(CGEventMask(0)) { $0 | CGEventMask(1) << $1.rawValue }
        let callback: CGEventTapCallBack = { _, type, event, me in
            guard let me else { return Unmanaged.passUnretained(event) }
            let origin = Unmanaged<ApprovalOrigin>.fromOpaque(me).takeUnretainedValue()
            if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
                if let tap = origin.tap { CGEvent.tapEnable(tap: tap, enable: true) }
            } else if let press = ApprovalOrigin.press(type, event, time: ProcessInfo.processInfo.systemUptime,
                                                       offersAllow: ApprovalOrigin.offersAllow) {
                origin.last = press
            }
            return Unmanaged.passUnretained(event)
        }
        guard let made = CGEvent.tapCreate(tap: .cgAnnotatedSessionEventTap, place: .headInsertEventTap, options: .listenOnly,
                                           eventsOfInterest: mask, callback: callback,
                                           userInfo: Unmanaged.passUnretained(self).toOpaque()) else { return }
        tap = made
        source = CFMachPortCreateRunLoopSource(nil, made, 0)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        CGEvent.tapEnable(tap: made, enable: true)
    }

    private func stop() {
        if let tap { CGEvent.tapEnable(tap: tap, enable: false); CFMachPortInvalidate(tap) }
        if let source { CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes) }
        tap = nil
        source = nil
        last = nil
    }

    /// Why the yes being given now does not count, or nil (main thread). A
    /// press answers once.
    public func refusal(viaAccessibility: Bool = false) -> String? {
        defer { last = nil }
        let space = NSWorkspace.shared
        return Self.refusal(last: last, now: ProcessInfo.processInfo.systemUptime, listening: tap != nil,
                            assistive: space.isVoiceOverEnabled || space.isSwitchControlEnabled,
                            viaAccessibility: viaAccessibility, trusted: Self.carriesAPerson)
    }
}
