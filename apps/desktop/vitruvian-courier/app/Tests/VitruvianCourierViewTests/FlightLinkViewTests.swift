// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation
import XCTest

@testable import VitruvianCourier

/// Track Flight in a message's text: a flight number is a link to its FlightAware page, and nothing else is.
final class FlightLinkViewTests: XCTestCase {
    private func links(_ text: String, detectDates: Bool = true) -> [URL] {
        LinkedText.attributed(text, now: Date(timeIntervalSince1970: 1_760_600_000), detectDates: detectDates)
            .runs.compactMap(\.link)
    }

    func testAFlightNumberLinksToItsLivePage() {
        XCTAssertEqual(links("I land on UA 123 soon").map(\.absoluteString), ["https://www.flightaware.com/live/flight/UA123"])
        XCTAssertEqual(links("DL1234").map(\.absoluteString), ["https://www.flightaware.com/live/flight/DL1234"])
    }

    func testAnHourOrAHelloIsNotALink() {
        XCTAssertEqual(links("see you at AM 9 or PM 5").filter { $0.host == "www.flightaware.com" }, [])
        XCTAssertEqual(links("hello there"), [])
    }

    func testTextThatIsNotSearchedForDatesIsNotSearchedForFlights() {
        XCTAssertEqual(links("UA 123", detectDates: false), [])
    }
}
