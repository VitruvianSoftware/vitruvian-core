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

import ColabGPU
#if canImport(EventKit)
@preconcurrency import EventKit
#endif
import Foundation

// MARK: Calls in browser tabs

/// A call open in a browser tab.
public struct WebCall: Equatable, Sendable {
    /// What it is, for titles: "Google Meet", "Microsoft Teams", "Zoom", …
    public var service: String
    public var url: String

    public init(service: String, url: String) {
        self.service = service
        self.url = url
    }
}

/// Web addresses of calls, and the browsers whose tabs Scribe can read.
public enum WebCallCatalog {
    /// Browsers that answer AppleScript with their tabs' addresses. Firefox does not.
    public static let chromium: Set<String> = [
        "com.google.Chrome", "com.microsoft.edgemac", "com.brave.Browser", "company.thebrowser.Browser",
        "com.vivaldi.Vivaldi", "com.operasoftware.Opera",
    ]
    public static let safari = "com.apple.Safari"

    public static func canReadTabs(of browser: String) -> Bool {
        chromium.contains(browser) || browser == safari
    }

    /// The call service an address opens, or nil when it is not a call (a meeting's landing
    /// page, a chat, anything else).
    public static func service(for address: String) -> String? {
        guard let url = URL(string: address.trimmingCharacters(in: .whitespacesAndNewlines)),
              let host = url.host?.lowercased() else { return nil }
        let path = url.path.lowercased()
        func on(_ domain: String) -> Bool { host == domain || host.hasSuffix("." + domain) }
        if host == "meet.google.com" {
            // A call is /abc-defg-hij; /, /landing and /new are not.
            let code = path.split(separator: "/").first.map(String.init) ?? ""
            return code.range(of: #"^[a-z]{3,4}-[a-z]{4}-[a-z]{3,4}$"#, options: .regularExpression) != nil
                ? "Google Meet" : nil
        }
        if on("teams.microsoft.com") || on("teams.live.com") || on("teams.cloud.microsoft") {
            return "Microsoft Teams"
        }
        if on("zoom.us") || on("zoom.com") {
            return path.hasPrefix("/wc/") || path.hasPrefix("/j/") || path.contains("/join") ? "Zoom" : nil
        }
        if on("webex.com") { return path.hasPrefix("/meet/") || path.contains("/wbxmjs/") ? "Webex" : nil }
        if on("whereby.com") { return path.count > 1 ? "Whereby" : nil }
        if host == "meet.jit.si" { return path.count > 1 ? "Jitsi Meet" : nil }
        if host == "app.slack.com" { return path.contains("/huddle") ? "Slack huddle" : nil }
        if host == "discord.com" || host == "discordapp.com" { return path.hasPrefix("/channels/") ? "Discord" : nil }
        if host == "facetime.apple.com" { return path.hasPrefix("/join") ? "FaceTime" : nil }
        if host == "app.gather.town" { return "Gather" }
        if on("around.co") { return path.count > 1 ? "Around" : nil }
        return nil
    }

    /// The call service of the first meeting link in some text: an event's link, place or
    /// notes.
    public static func service(inText texts: [String]) -> String? {
        for text in texts {
            for word in text.split(whereSeparator: { $0.isWhitespace || $0 == "<" || $0 == ">" || $0 == "\"" }) {
                if word.hasPrefix("http"), let service = service(for: String(word)) { return service }
            }
        }
        return nil
    }

    /// The first call among some tab addresses.
    public static func call(in addresses: [String]) -> WebCall? {
        for address in addresses {
            if let service = service(for: address) { return WebCall(service: service, url: address) }
        }
        return nil
    }
}

/// What reading a browser's tabs gave.
public enum WebCallProbeResult: Equatable, Sendable {
    /// The tabs were read: the call among them, if any.
    case read(WebCall?)
    /// macOS says Atrium may not control that browser (System Settings › Privacy & Security ›
    /// Automation).
    case notAllowed
    /// This browser's tabs cannot be read (Firefox), or reading them failed.
    case unavailable
}

/// Finds a call among a browser's tabs.
public protocol WebCallProbing: Sendable {
    func probe(browser bundleID: String) async -> WebCallProbeResult
}

/// Reads tab addresses with AppleScript, through `osascript`. Only browsers already using the
/// microphone are asked, so the Automation prompt for a browser comes up only then.
public struct AppleScriptWebCallProbe: WebCallProbing {
    public let runner: any ColabCommandRunning
    public var timeout: TimeInterval = 30

    public init(runner: any ColabCommandRunning) {
        self.runner = runner
    }

    public func probe(browser bundleID: String) async -> WebCallProbeResult {
        guard let script = Self.script(for: bundleID) else { return .unavailable }
        do {
            let result = try await runner.run(executable: "/usr/bin/osascript", arguments: ["-e", script],
                                              environment: [:], workingDirectory: nil, stdinData: nil,
                                              timeout: timeout, onOutputLine: nil)
            return Self.read(result)
        } catch {
            return .unavailable
        }
    }

    /// One Apple Event for every tab's address, so a browser with hundreds of tabs answers
    /// quickly. Addresses come back one per line.
    static func script(for bundleID: String) -> String? {
        guard WebCallCatalog.canReadTabs(of: bundleID), !bundleID.contains("\"") else { return nil }
        return """
        tell application id "\(bundleID)" to set addresses to URL of every tab of every window
        set out to ""
        repeat with windowTabs in addresses
          repeat with address in windowTabs
            set out to out & (address as text) & linefeed
          end repeat
        end repeat
        return out
        """
    }

    static func read(_ result: ColabCommandResult) -> WebCallProbeResult {
        if result.exitCode == 0 {
            let addresses = result.stdout.split(whereSeparator: \.isNewline).map(String.init)
            return .read(WebCallCatalog.call(in: addresses))
        }
        // -1743: not authorized to send Apple events; -1744: the person must be asked first.
        if result.stderr.contains("-1743") || result.stderr.contains("-1744") || result.stderr.contains("Not authorized") {
            return .notAllowed
        }
        return .unavailable
    }
}

// MARK: Calendar

/// A calendar event, as much of it as naming a meeting needs.
public struct CalendarMeeting: Equatable, Sendable {
    public var id: String
    public var title: String
    public var start: Date
    public var end: Date
    public var isAllDay: Bool
    /// Who else was invited, by name (or address when there is no name).
    public var attendees: [String]
    /// The call service its link opens, when it has one.
    public var service: String?

    public init(id: String, title: String, start: Date, end: Date, isAllDay: Bool = false, attendees: [String] = [],
                service: String? = nil) {
        self.id = id
        self.title = title
        self.start = start
        self.end = end
        self.isAllDay = isAllDay
        self.attendees = attendees
        self.service = service
    }

    /// Something to join or someone to meet, not a reminder or a block of focus time.
    public var looksLikeAMeeting: Bool { service != nil || !attendees.isEmpty }
}

public enum CalendarAccess: String, Equatable, Sendable {
    case granted, notAsked, denied, unavailable
}

/// The person's calendar events.
public protocol CalendarProbing: Sendable {
    var access: CalendarAccess { get }
    func requestAccess(_ done: @escaping @Sendable (Bool) -> Void)
    func meetings(from: Date, to: Date) -> [CalendarMeeting]
}

/// Which event a call that starts now belongs to.
public enum CalendarMeetingPicker {
    /// Events that may have started up to this early count as under way.
    public static let earlyStart: TimeInterval = 10 * 60

    /// The meeting-like event under way at `now` (or about to start), the one that starts
    /// nearest to `now` when several are.
    public static func current(_ meetings: [CalendarMeeting], at now: Date) -> CalendarMeeting? {
        meetings
            .filter { !$0.isAllDay && $0.looksLikeAMeeting && $0.start.addingTimeInterval(-earlyStart) <= now && now < $0.end }
            .min { abs($0.start.timeIntervalSince(now)) < abs($1.start.timeIntervalSince(now)) }
    }
}

/// No calendar: off macOS, and in the command line.
public struct NoCalendar: CalendarProbing {
    public init() {}
    public var access: CalendarAccess { .unavailable }
    public func requestAccess(_ done: @escaping @Sendable (Bool) -> Void) { done(false) }
    public func meetings(from: Date, to: Date) -> [CalendarMeeting] { [] }
}

#if canImport(EventKit)
/// The person's calendars through EventKit. macOS asks with Atrium's calendar prompt, as it
/// runs the tool; access Atrium already has for its notch calendar counts here too.
public final class EventKitCalendar: CalendarProbing, @unchecked Sendable {
    private let store = EKEventStore()

    public init() {}

    public var access: CalendarAccess {
        switch EKEventStore.authorizationStatus(for: .event) {
        case .fullAccess: return .granted
        case .notDetermined: return .notAsked
        // Denied, restricted, write-only (which cannot read events), and anything newer.
        default: return .denied
        }
    }

    public func requestAccess(_ done: @escaping @Sendable (Bool) -> Void) {
        store.requestFullAccessToEvents { granted, _ in done(granted) }
    }

    public func meetings(from: Date, to: Date) -> [CalendarMeeting] {
        guard access == .granted else { return [] }
        let predicate = store.predicateForEvents(withStart: from, end: to, calendars: nil)
        return store.events(matching: predicate).compactMap { event -> CalendarMeeting? in
            guard event.status != .canceled, let start = event.startDate, let end = event.endDate else { return nil }
            let attendees = (event.attendees ?? []).filter { !$0.isCurrentUser }.compactMap { person -> String? in
                if let name = person.name?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty { return name }
                let address = person.url.absoluteString
                return address.hasPrefix("mailto:") ? String(address.dropFirst(7)) : nil
            }
            let places = [event.url?.absoluteString, event.location, event.notes].compactMap { $0 }
            return CalendarMeeting(id: event.calendarItemIdentifier, title: event.title ?? "", start: start, end: end,
                                   isAllDay: event.isAllDay, attendees: attendees,
                                   service: WebCallCatalog.service(inText: places))
        }
    }
}
#endif
