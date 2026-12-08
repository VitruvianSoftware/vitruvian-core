// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Vorssaint

import Foundation
import VitruvianAtriumServices

/// Runs the production low-disk alert gate over hand-built disk readings. No
/// disks are read and no notifications are posted.
enum DiskAlertGateTests {
    private static func volume(_ name: String,
                               path: String,
                               uuid: String?,
                               free: UInt64,
                               total: UInt64 = 1_000_000_000_000) -> DiskDeviceReading {
        DiskDeviceReading(id: path, name: name, mountPath: path, volumeUUID: uuid,
                          totalBytes: total, freeBytes: free, usedBytes: total - free,
                          isInternal: path == "/", isRemovable: path != "/", isEjectable: path != "/")
    }

    private static func date(_ seconds: TimeInterval) -> Date { Date(timeIntervalSince1970: seconds) }

    static func run(_ suite: TestSuite) {
        timing(suite)
        volumes(suite)
        refusals(suite)
    }

    private static func timing(_ suite: TestSuite) {
        func reading(free: UInt64) -> DiskReading {
            DiskReading(devices: [volume("External", path: "/Volumes/External", uuid: "external-volume", free: free)])
        }
        let healthy = reading(free: 900_000_000_000)
        let low = reading(free: 90_000_000_000)
        let half = reading(free: 50_000_000_000)
        let critical = reading(free: 49_000_000_000)
        var gate = DiskAlertGate()
        func next(_ reading: DiskReading?, at seconds: TimeInterval) -> DiskAlertGate.Alert? {
            gate.next(from: reading, threshold: 10, now: date(seconds))
        }

        suite.expect(next(nil, at: 0) == nil, "a missing disk snapshot does not alert")
        suite.expect(next(healthy, at: 0) == nil, "a healthy volume does not spend the first alert")
        let first = next(low, at: 1)
        suite.expect(first?.name == "External" && first?.isCritical == false,
                     "the first low reading alerts immediately")
        if let first { gate.finish(first, accepted: true, now: date(2)) }
        let sixHours: TimeInterval = 6 * 60 * 60
        suite.expect(next(low, at: sixHours + 1) == nil,
                     "an unchanged low disk stays quiet until six hours after acceptance")
        let reminder = next(low, at: sixHours + 2)
        suite.expect(reminder?.name == "External", "the unchanged disk gets its reminder at the six-hour boundary")
        if let reminder { gate.finish(reminder, accepted: true, now: date(sixHours + 2)) }
        suite.expect(next(half, at: sixHours + 3) == nil, "exactly half the threshold does not escalate")
        let escalation = next(critical, at: sixHours + 4)
        suite.expect(escalation?.isCritical == true && escalation?.limitPercent == 5,
                     "crossing below half the threshold escalates early with the lower limit")
        if let escalation { gate.finish(escalation, accepted: true, now: date(sixHours + 4)) }
        suite.expect(next(nil, at: sixHours + 5) == nil && next(healthy, at: sixHours + 6) == nil
                     && next(critical, at: sixHours + 7) == nil,
                     "temporary absence or recovery does not rearm escalation")

        var oddLimit = DiskAlertGate()
        let atHalf = oddLimit.next(from: reading(free: 25_000_000_000), threshold: 5, now: date(0))
        suite.expect(atHalf?.limitPercent == 5, "exactly 2.5 percent remains an ordinary alert with a 5 percent limit")
        if let atHalf { oddLimit.finish(atHalf, accepted: true, now: date(0)) }
        let belowHalf = oddLimit.next(from: reading(free: 24_000_000_000), threshold: 5, now: date(1))
        suite.expect(belowHalf?.isCritical == true && belowHalf?.limitPercent == 2.5,
                     "crossing half of an odd limit retains the fraction in the critical notification")

        var small = DiskAlertGate()
        let tiny = DiskReading(devices: [volume("Stick", path: "/Volumes/Stick", uuid: "stick",
                                                free: 100_000_000, total: 9_000_000_000)])
        suite.expect(small.next(from: tiny, threshold: 10, now: date(0)) == nil,
                     "volumes under the 10 GB minimum size never alert")
    }

    private static func volumes(_ suite: TestSuite) {
        let internalLow = volume("Internal", path: "/", uuid: "internal-volume", free: 90_000_000_000)
        var first = volume("External", path: "/Volumes/External", uuid: "external-volume", free: 40_000_000_000)
        let second = volume("Other", path: "/Volumes/Other", uuid: "other-volume", free: 40_000_000_000)
        let all = DiskReading(devices: [internalLow, first, second])
        var gate = DiskAlertGate()
        let now = date(0)
        func next(_ reading: DiskReading) -> DiskAlertGate.Alert? {
            gate.next(from: reading, threshold: 10, now: now)
        }

        let critical = next(all)
        suite.expect(critical?.isCritical == true, "an eligible critical disk has priority over an earlier low disk")
        let otherCritical = next(all)
        suite.expect(otherCritical?.isCritical == true && otherCritical?.name != critical?.name,
                     "another critical volume can alert while the first request is pending")
        if let critical { gate.finish(critical, accepted: true, now: now) }
        if let otherCritical { gate.finish(otherCritical, accepted: true, now: now) }
        suite.expect(next(all)?.name == "Internal", "cooling critical volumes do not hide another low disk")

        first.mountPath = "/Volumes/Renamed"
        first.name = "Renamed"
        suite.expect(next(DiskReading(devices: [first])) == nil,
                     "the same UUID retains its cooldown across a rename and remount")
        first.volumeUUID = "replacement-volume"
        suite.expect(next(DiskReading(devices: [first]))?.name == "Renamed",
                     "a new UUID at the same mount path gets its own alert")

        var byPath = DiskAlertGate()
        let pathA = volume("Same", path: "/Volumes/First", uuid: "", free: 40_000_000_000)
        let pathB = volume("Same", path: "/Volumes/Second", uuid: "", free: 40_000_000_000)
        let withoutUUIDs = DiskReading(devices: [pathA, pathB])
        let firstByPath = byPath.next(from: withoutUUIDs, threshold: 10, now: now)
        if let firstByPath { byPath.finish(firstByPath, accepted: true, now: now) }
        suite.expect(firstByPath != nil && byPath.next(from: withoutUUIDs, threshold: 10, now: now) != nil
                     && byPath.next(from: withoutUUIDs, threshold: 10, now: now) == nil,
                     "volumes without UUIDs use distinct mount paths even when their names match")
        var missingUUID = pathA
        missingUUID.volumeUUID = nil
        suite.expect(byPath.next(from: DiskReading(devices: [missingUUID]), threshold: 10, now: now) == nil,
                     "a missing UUID uses the same path fallback as an empty UUID")
    }

    /// Upstream checks this through MonitorAlertService with a stand-in
    /// Notifier; here the gate's own accept and refuse results are driven.
    private static func refusals(_ suite: TestSuite) {
        let low = DiskReading(devices: [volume("External", path: "/Volumes/External",
                                               uuid: "external-volume", free: 90_000_000_000)])
        let critical = DiskReading(devices: [volume("External", path: "/Volumes/External",
                                                    uuid: "external-volume", free: 40_000_000_000)])
        var gate = DiskAlertGate()
        func next(_ reading: DiskReading, at seconds: TimeInterval) -> DiskAlertGate.Alert? {
            gate.next(from: reading, threshold: 10, now: date(seconds))
        }

        let first = next(low, at: 0)
        suite.expect(first != nil && next(low, at: 1) == nil,
                     "a pending notification is not requested a second time")
        if let first { gate.finish(first, accepted: false, now: date(1)) }
        suite.expect(next(low, at: 60) == nil, "a refusal does not immediately request another notification")
        let retry = next(low, at: 61)
        suite.expect(retry != nil, "the refused notification is retried a minute later")
        if let retry { gate.finish(retry, accepted: true, now: date(61)) }
        let escalation = next(critical, at: 62)
        suite.expect(escalation?.isCritical == true, "an escalation follows an accepted low alert")
        if let escalation { gate.finish(escalation, accepted: false, now: date(62)) }
        suite.expect(next(low, at: 122) == nil, "a refused escalation preserves the accepted low alert's cooldown")
        let again = next(critical, at: 122)
        suite.expect(again?.isCritical == true, "an escalation can retry after a refusal")
        if let again { gate.finish(again, accepted: true, now: date(122)) }
        suite.expect(next(critical, at: 122 + 6 * 3_600 - 1) == nil,
                     "an accepted critical notification suppresses repeats")
        suite.expect(next(critical, at: 122 + 6 * 3_600) != nil, "persistent critical space repeats after six hours")
    }
}
