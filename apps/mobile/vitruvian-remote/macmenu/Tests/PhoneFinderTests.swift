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
import RemoteMenuCore
import XCTest

/// Pins how the mirror finds the phone, against output captured on
/// 2026-12-21 from macOS 27.3's dns-sd and adb 37.0.3 with a Pixel 11 Pro
/// Fold on the same network. That day adb's own discovery listed nothing,
/// and adb, started six days earlier by Vitruvian Atrium, was refused the
/// network ("No route to host") until its server was restarted.
final class PhoneFinderTests: XCTestCase {
    static let browse = """
    Browsing for _adb-tls-connect._tcp.local.
    DATE: ---Mon 21 Dec 2026---
    11:37:15.859  ...STARTING...
    Timestamp     A/R    Flags  if Domain               Service Type         Instance Name
    11:37:15.859  Add        2  13 local.               _adb-tls-connect._tcp. adb-66211FDDJ000XR-DYsKrZ
    """
    static let lookup = """
    Lookup adb-66211FDDJ000XR-DYsKrZ._adb-tls-connect._tcp.local.
    DATE: ---Mon 21 Dec 2026---
    11:37:18.370  ...STARTING...
    11:37:18.370  adb-66211FDDJ000XR-DYsKrZ._adb-tls-connect._tcp.local. can be reached at Android_9H21ZHBP.local.:43865 (interface 13)
     given_name=James\\ Pixel\\ 11\\ Pro\\ Fold serial=66211FDDJ000XR v=2.2 api=37.2 name=Pixel\\ 11\\ Pro\\ Fold
    """
    static let address = """
    DATE: ---Mon 21 Dec 2026---
    11:37:20.404  ...STARTING...
    Timestamp     A/R  Flags         IF  Hostname                               Address                                      TTL
    11:37:20.404  Add  40000002      13  Android_9H21ZHBP.local.                192.168.86.36                                120
    """
    static let noDevices = "List of devices attached\n"
    static let fold = """
    List of devices attached
    192.168.86.36:43865    device product:yogi model:Pixel_11_Pro_Fold device:yogi transport_id:1
    """
    static let emptyMdns = "List of discovered mdns services\n"
    static let refused = "failed to connect to '192.168.86.36:43865': No route to host"
    static let connected = "connected to 192.168.86.36:43865"

    func testParsesDnsSdOutput() {
        XCTAssertEqual(PhoneMirrorPlan.parseBrowse(Self.browse), ["adb-66211FDDJ000XR-DYsKrZ"])
        let found = PhoneMirrorPlan.parseLookup(Self.lookup)
        XCTAssertEqual(found?.host, "Android_9H21ZHBP.local.")
        XCTAssertEqual(found?.port, 43865)
        XCTAssertEqual(PhoneMirrorPlan.parseAddress(Self.address), "192.168.86.36")
    }

    func testBrowseDropsAPhoneThatWentAway() {
        let gone = Self.browse + "\n11:37:19.000  Rmv        0  13 local.               _adb-tls-connect._tcp. adb-66211FDDJ000XR-DYsKrZ"
        XCTAssertEqual(PhoneMirrorPlan.parseBrowse(gone), [])
        XCTAssertEqual(PhoneMirrorPlan.parseBrowse("Browsing for _adb-tls-connect._tcp.local.\n"), [])
        XCTAssertNil(PhoneMirrorPlan.parseLookup("Lookup x._adb-tls-connect._tcp.local.\n"))
        XCTAssertNil(PhoneMirrorPlan.parseAddress("DATE: ---Mon 21 Dec 2026---\n"))
    }

    func testTellsANetworkRefusalFromAPhoneThatSaysNo() {
        XCTAssertTrue(PhoneMirrorPlan.connectRefusedByNetwork(Self.refused))
        XCTAssertFalse(PhoneMirrorPlan.connectRefusedByNetwork("failed to connect to '192.168.86.36:43865': Connection refused"))
        XCTAssertFalse(PhoneMirrorPlan.connectRefusedByNetwork(Self.connected))
    }

    /// The case seen on 2026-12-21: adb lists nothing, macOS sees the phone,
    /// adb is refused, and a restarted adb server connects.
    func testRestartsAdbOnceWhenItIsRefusedTheNetwork() {
        let fake = FakeTools(restartFixes: true)
        let result = fake.finder().find(pairedModel: "Pixel 11 Pro Fold")
        XCTAssertEqual(result, .device(AdbDevice(serial: "192.168.86.36:43865", state: "device", model: "Pixel_11_Pro_Fold")))
        XCTAssertEqual(fake.count(["kill-server"]), 1)
        XCTAssertEqual(fake.count(["connect", "192.168.86.36:43865"]), 2)
    }

    func testSaysTheNetworkIsBlockedWhenARestartDoesNotHelp() {
        let fake = FakeTools(restartFixes: false)
        XCTAssertEqual(fake.finder().find(pairedModel: nil), .blocked)
        XCTAssertEqual(fake.count(["kill-server"]), 1)
        XCTAssertTrue(PhoneMirrorPlan.blockedMessage(app: "Vitruvian Atrium")
            .contains("Turn on Vitruvian Atrium in System Settings → Privacy & Security → Local Network"))
    }

    func testNoPhoneOnTheNetworkLeavesAdbAlone() {
        let fake = FakeTools(restartFixes: true, browse: "Browsing for _adb-tls-connect._tcp.local.\n")
        XCTAssertEqual(fake.finder().find(pairedModel: nil), .none)
        XCTAssertEqual(fake.count(["kill-server"]), 0)
        XCTAssertFalse(fake.calls.contains { $0.first == "connect" })
    }

    func testAPhoneThatSaysNoIsNotTheNetwork() {
        let fake = FakeTools(restartFixes: true, connect: "failed to connect to '192.168.86.36:43865': Connection refused")
        XCTAssertEqual(fake.finder().find(pairedModel: nil), .none)
        XCTAssertEqual(fake.count(["kill-server"]), 0)
    }

    func testAConnectedPhoneNeedsNoSearch() {
        let fake = FakeTools(restartFixes: true, devices: PhoneFinderTests.fold)
        XCTAssertEqual(fake.finder().find(pairedModel: nil),
                       .device(AdbDevice(serial: "192.168.86.36:43865", state: "device", model: "Pixel_11_Pro_Fold")))
        XCTAssertEqual(fake.calls, [["devices", "-l"]])
    }

    func testAdbsOwnDiscoveryIsUsedFirst() {
        let fake = FakeTools(restartFixes: true, mdns: "List of discovered mdns services\nadb-x\t_adb-tls-connect._tcp\t192.168.86.36:43865\n",
                             connect: PhoneFinderTests.connected)
        XCTAssertEqual(fake.finder().find(pairedModel: nil),
                       .device(AdbDevice(serial: "192.168.86.36:43865", state: "device", model: "Pixel_11_Pro_Fold")))
        XCTAssertFalse(fake.calls.contains { $0.first == "-B" })
    }

    /// `dns-sd -B` never ends by itself: a bounded run stops it and keeps what it printed.
    func testABoundedRunKeepsWhatANeverEndingCommandPrinted() {
        let began = Date()
        let result = Runner.runSync(URL(fileURLWithPath: "/bin/sh"), ["-c", "echo found; exec sleep 30"],
                                    timeout: 1, keepOutputOnTimeout: true)
        XCTAssertEqual(result.output, "found")
        XCTAssertEqual(result.exitStatus, -1)
        XCTAssertLessThan(Date().timeIntervalSince(began), 6)
        let dropped = Runner.runSync(URL(fileURLWithPath: "/bin/sh"), ["-c", "echo found; exec sleep 30"],
                                     timeout: 1, keepOutputOnTimeout: false)
        XCTAssertEqual(dropped.output, "timed out after 1s")
    }
}

/// adb and dns-sd as they answered on 2026-12-21, with the adb server
/// either recovering after a restart or not.
private final class FakeTools: @unchecked Sendable {
    private let lock = NSLock()
    private var log: [[String]] = []
    private var restarted = false
    private var connectedNow = false
    let restartFixes: Bool
    let browse: String
    let mdns: String
    let connect: String?
    let devices: String?

    init(restartFixes: Bool, browse: String = PhoneFinderTests.browse, mdns: String = PhoneFinderTests.emptyMdns,
         connect: String? = nil, devices: String? = nil) {
        self.restartFixes = restartFixes
        self.browse = browse
        self.mdns = mdns
        self.connect = connect
        self.devices = devices
    }

    var calls: [[String]] { lock.lock(); defer { lock.unlock() }; return log }

    func count(_ call: [String]) -> Int { calls.filter { $0 == call }.count }

    func finder() -> PhoneFinder {
        PhoneFinder(adb: URL(fileURLWithPath: "/fake/adb"), dnsSD: URL(fileURLWithPath: "/fake/dns-sd"),
                    run: { [self] program, arguments, _ in answer(program.lastPathComponent, arguments) })
    }

    private func answer(_ program: String, _ arguments: [String]) -> CommandResult {
        lock.lock(); defer { lock.unlock() }
        log.append(arguments)
        func ok(_ text: String) -> CommandResult { CommandResult(exitStatus: 0, output: text) }
        if program == "dns-sd" {
            switch arguments.first {
            case "-B": return CommandResult(exitStatus: -1, output: browse)
            case "-L": return CommandResult(exitStatus: -1, output: PhoneFinderTests.lookup)
            default: return CommandResult(exitStatus: -1, output: PhoneFinderTests.address)
            }
        }
        switch arguments.first {
        case "devices":
            if let devices { return ok(devices) }
            return ok(connectedNow ? PhoneFinderTests.fold : PhoneFinderTests.noDevices)
        case "mdns": return ok(mdns)
        case "kill-server": restarted = true; return ok("")
        case "start-server": return ok("* daemon started successfully")
        case "connect":
            if let connect {
                if connect.hasPrefix("connected") { connectedNow = true }
                return CommandResult(exitStatus: 1, output: connect)
            }
            if restarted && restartFixes {
                connectedNow = true
                return ok(PhoneFinderTests.connected)
            }
            return CommandResult(exitStatus: 1, output: PhoneFinderTests.refused)
        default: return ok("")
        }
    }
}
