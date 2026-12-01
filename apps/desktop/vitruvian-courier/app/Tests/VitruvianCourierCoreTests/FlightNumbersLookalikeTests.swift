// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Things people write in chat that look like an airline code and a number but are not a flight: a version, a year, a
/// quarter, a phone number.
final class FlightNumbersLookalikeTests: XCTestCase {
    private func codes(_ text: String) -> [String] {
        FlightNumbers.find(in: text).map(\.code)
    }

    func testEverydayWritingIsNotAFlight() {
        for text in [
            "v2 2024 roadmap", "BA 1 is the base case", "call 555 1234", "call +1 415 555 1234", "Python 3.12 and Node 22",
            "version 1.2.3", "Windows 11 22H2", "see RFC 2616", "Q3 2024", "FY 2025 plan", "Section 5 of the lease",
        ] {
            XCTAssertEqual(codes(text), [], text)
        }
    }
}
