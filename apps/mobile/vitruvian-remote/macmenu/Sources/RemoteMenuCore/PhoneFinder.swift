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

import Foundation

/// What `dns-sd` and `adb connect` print, read without running anything, so
/// the tests pin them against real output.
extension PhoneMirrorPlan {
    /// The Bonjour type a phone advertises while Wireless debugging is on.
    public static let wirelessDebuggingService = "_adb-tls-connect._tcp"

    /// The instance names in `dns-sd -B _adb-tls-connect._tcp local.` output,
    /// in the order they appeared, without the ones it later says went away.
    public static func parseBrowse(_ output: String) -> [String] {
        let marker = wirelessDebuggingService + "."
        var names: [String] = []
        for raw in output.split(whereSeparator: \.isNewline) {
            let line = String(raw)
            guard let range = line.range(of: marker) else { continue }
            let fields = line.split(whereSeparator: { $0 == " " || $0 == "\t" })
            guard fields.count > 1 else { continue }
            let action = fields[1]
            let name = line[range.upperBound...].trimmingCharacters(in: .whitespaces)
            guard !name.isEmpty else { continue }
            if action == "Add" {
                if !names.contains(name) { names.append(name) }
            } else if action == "Rmv" {
                names.removeAll { $0 == name }
            }
        }
        return names
    }

    /// The host and port in `dns-sd -L` output
    /// ("… can be reached at Android_9H21ZHBP.local.:43865 (interface 13)").
    public static func parseLookup(_ output: String) -> (host: String, port: Int)? {
        for raw in output.split(whereSeparator: \.isNewline) {
            guard let range = raw.range(of: "can be reached at ") else { continue }
            let target = raw[range.upperBound...].split(separator: " ").first.map(String.init) ?? ""
            guard let colon = target.lastIndex(of: ":"), let port = Int(target[target.index(after: colon)...]),
                  colon > target.startIndex
            else { continue }
            return (String(target[..<colon]), port)
        }
        return nil
    }

    /// The first IPv4 address in `dns-sd -G v4` output.
    public static func parseAddress(_ output: String) -> String? {
        for raw in output.split(whereSeparator: \.isNewline) where raw.contains(" Add ") {
            for field in raw.split(whereSeparator: { $0 == " " || $0 == "\t" }) where isIPv4(field) {
                return String(field)
            }
        }
        return nil
    }

    static func isIPv4(_ text: Substring) -> Bool {
        let parts = text.split(separator: ".", omittingEmptySubsequences: false)
        return parts.count == 4 && parts.allSatisfy { part in
            !part.isEmpty && part.count <= 3 && part.allSatisfy(\.isNumber) && (Int(part) ?? 256) <= 255
        }
    }

    /// Whether `adb connect` was refused the way macOS refuses an app that
    /// may not use the local network ("No route to host"), not the way a
    /// phone that is off or unpaired answers.
    public static func connectRefusedByNetwork(_ output: String) -> Bool {
        let text = output.lowercased()
        return text.contains("no route to host") || text.contains("network is unreachable")
    }

    public static let noPhoneMessage =
        "No phone found. On the phone, turn on Settings → System → Developer options → Wireless debugging. The first time on this Mac, use Pair Phone for Mirroring."

    /// What to say when the phone is on the network but this Mac may not reach it.
    public static func blockedMessage(app: String) -> String {
        "Your phone is on this network, but macOS won't let \(app) reach it. Turn on \(app) in System Settings → Privacy & Security → Local Network, then try again."
    }
}

/// Finds the phone to mirror. ADB's own list comes first; when it has no
/// ready device, the phones advertising Wireless debugging are found through
/// ADB's discovery and, because that can see nothing while macOS's own does,
/// through macOS's (`dns-sd`), and ADB connects to each. When ADB is refused
/// the network, its server is restarted once: a server that macOS cut off
/// from the local network stays cut off until it is restarted (seen
/// 2026-12-21 with one Vitruvian Atrium started six days before).
public struct PhoneFinder: Sendable {
    public enum Result: Equatable {
        case device(AdbDevice)
        case none
        case ambiguous([String])
        /// The phone was seen on the network and ADB was refused it, even after a restart.
        case blocked
    }

    public typealias Run = @Sendable (_ program: URL, _ arguments: [String], _ timeout: TimeInterval?) -> CommandResult

    let adb: URL
    let dnsSD: URL
    let run: Run
    let log: @Sendable (String) -> Void

    /// How long one `dns-sd` call may look before it is stopped.
    public static let browseSeconds: TimeInterval = 2.5
    public static let resolveSeconds: TimeInterval = 2

    public init(adb: URL, dnsSD: URL = URL(fileURLWithPath: "/usr/bin/dns-sd"), run: @escaping Run = PhoneFinder.runner,
                log: @escaping @Sendable (String) -> Void = { _ in }) {
        self.adb = adb
        self.dnsSD = dnsSD
        self.run = run
        self.log = log
    }

    /// `Runner.runSync`, bounded by `timeout` and keeping what was printed when one is given.
    public static let runner: Run = { program, arguments, timeout in
        if let timeout {
            return Runner.runSync(program, arguments, timeout: timeout, keepOutputOnTimeout: true)
        }
        return Runner.runSync(program, arguments)
    }

    public func find(pairedModel: String?) -> Result {
        let first = pick(pairedModel: pairedModel)
        guard case .none = first else { return first }

        var targets = PhoneMirrorPlan.parseConnectTargets(adbRun(["mdns", "services"]).output)
        if targets.isEmpty {
            targets = bonjourTargets()
        }
        guard !targets.isEmpty else {
            log("[mirror] no phone advertises Wireless debugging")
            return .none
        }
        let refused = connect(targets)
        let second = pick(pairedModel: pairedModel)
        guard case .none = second, refused else { return second }

        log("[mirror] adb was refused the local network; restarting the adb server")
        _ = adbRun(["kill-server"])
        _ = adbRun(["start-server"])
        let stillRefused = connect(targets)
        let third = pick(pairedModel: pairedModel)
        if case .none = third, stillRefused { return .blocked }
        return third
    }

    private func pick(pairedModel: String?) -> Result {
        switch PhoneMirrorPlan.pick(PhoneMirrorPlan.parseDevices(adbRun(["devices", "-l"]).output), pairedModel: pairedModel) {
        case .device(let d): return .device(d)
        case .none: return .none
        case .ambiguous(let models): return .ambiguous(models)
        }
    }

    /// Connects ADB to each target; whether any was refused the network.
    private func connect(_ targets: [String]) -> Bool {
        var refused = false
        for target in targets {
            let out = adbRun(["connect", target]).output
            log("[mirror] adb connect \(target): \(out.split(whereSeparator: \.isNewline).last ?? "")")
            if PhoneMirrorPlan.connectRefusedByNetwork(out) { refused = true }
        }
        return refused
    }

    /// "address:port" of each phone macOS's own discovery sees.
    private func bonjourTargets() -> [String] {
        let service = PhoneMirrorPlan.wirelessDebuggingService
        let names = PhoneMirrorPlan.parseBrowse(
            run(dnsSD, ["-B", service, "local."], PhoneFinder.browseSeconds).output)
        var out: [String] = []
        for name in names {
            guard let found = PhoneMirrorPlan.parseLookup(
                run(dnsSD, ["-L", name, service, "local."], PhoneFinder.resolveSeconds).output)
            else { continue }
            let address = PhoneMirrorPlan.parseAddress(
                run(dnsSD, ["-G", "v4", found.host], PhoneFinder.resolveSeconds).output) ?? found.host
            let target = "\(address):\(found.port)"
            log("[mirror] Bonjour: \(name) at \(target)")
            if !out.contains(target) { out.append(target) }
        }
        return out
    }

    private func adbRun(_ arguments: [String]) -> CommandResult {
        run(adb, arguments, nil)
    }
}
