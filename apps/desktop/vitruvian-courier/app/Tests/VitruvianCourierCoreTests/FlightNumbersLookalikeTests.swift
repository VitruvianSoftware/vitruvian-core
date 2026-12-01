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

    /// Two letters and a number that are a standard, a product, a ticket or a year, not a flight.
    func testAbbreviationsAndYearsNextToNumbersAreNotFlights() {
        for text in [
            "PR 123", "see PR 5666", "VS 2022", "Mac OS 14", "AC 220 volts", "UL 94", "CX 2024", "SK 2024",
            "UA 2024 plan", "fixed in PR 5666 and VS 2022", "wire it for AC 220 volts", "a UL 94 rated case",
            // The codes QA flagged as words or abbreviations: only a flight word makes them flights.
            "EW 100", "HA 200", "ET 300", "TG 400", "LO 500", "SN 600", "FI 700", "KL 800", "CI 900", "GA 100",
        ] {
            XCTAssertEqual(codes(text), [], text)
        }
    }

    func testAYearIsNeverAFlightEvenNextToAFlightWord() {
        XCTAssertEqual(codes("flight UA 2024"), [])
        XCTAssertEqual(codes("boarding CX 1999"), [])
        XCTAssertEqual(codes("flight UA 2100"), ["UA2100"], "four digits past 2099 are not a year")
        XCTAssertEqual(codes("flight UA 1899"), ["UA1899"])
    }

    func testAFlightWordNearMakesAnAmbiguousCodeAFlight() {
        XCTAssertEqual(codes("flight CX 880"), ["CX880"])
        XCTAssertEqual(codes("my flight AC 220 lands at 5"), ["AC220"])
        XCTAssertEqual(codes("boarding PR 105 at gate 4"), ["PR105"])
        XCTAssertEqual(codes("VS 41 departs at noon"), ["VS41"])
        XCTAssertEqual(codes("we are flying ET 500 tomorrow"), ["ET500"])
        // Far from the number, a flight word says nothing about it.
        XCTAssertEqual(codes("my flight was fine and then we all went home and later I read about PR 5666"), [])
    }

    func testMajorCarriersAreFlightsOnTheirOwn() {
        XCTAssertEqual(codes("on UA 123 tomorrow"), ["UA123"])
        XCTAssertEqual(codes("I take BA 286 or DL 4567"), ["BA286", "DL4567"])
        XCTAssertEqual(codes("B6 1234 daily"), ["B61234"])
    }
}
