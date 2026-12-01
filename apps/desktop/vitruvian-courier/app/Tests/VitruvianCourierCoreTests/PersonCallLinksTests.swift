// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Calling a person from their card: tel://, facetime:// and facetime-audio:// addresses, only for what is known.
final class PersonCallLinksTests: XCTestCase {
    func testAPhoneNumberOffersAllThreeCalls() {
        let links = PersonCallLinks(name: "Ana Example", identifiers: ["tel:+1 555-010-0101"])
        XCTAssertTrue(links.canCall)
        XCTAssertEqual(links.callURL?.absoluteString, "tel://+15550100101")
        XCTAssertEqual(links.faceTimeURL?.absoluteString, "facetime://+15550100101")
        XCTAssertEqual(links.faceTimeAudioURL?.absoluteString, "facetime-audio://+15550100101")
        XCTAssertEqual(links.callTitle, "Call Ana Example")
    }

    func testAnEmailOffersFaceTimeButNoPhoneCall() {
        let links = PersonCallLinks(name: "Ana", identifiers: ["mailto:ana@example.com"])
        XCTAssertTrue(links.canCall)
        XCTAssertNil(links.callURL, "tel needs a phone number")
        XCTAssertEqual(links.faceTimeURL?.absoluteString, "facetime://ana@example.com")
        XCTAssertEqual(links.faceTimeAudioURL?.absoluteString, "facetime-audio://ana@example.com")
    }

    func testAPhoneNumberWinsOverAnEmailForFaceTime() {
        let links = PersonCallLinks(name: "Ana", identifiers: ["mailto:ana@example.com", "tel:+15550100101"])
        XCTAssertEqual(links.faceTimeURL?.absoluteString, "facetime://+15550100101")
        XCTAssertEqual(links.callURL?.absoluteString, "tel://+15550100101")
    }

    func testNothingKnownOffersNoCall() {
        // A username, a number with no country code, and nothing at all: there is no one to ring.
        for identifiers in [[String](), ["telegram:ana"], ["@ana"], ["555-010-0101"]] {
            let links = PersonCallLinks(name: "Ana", identifiers: identifiers)
            XCTAssertFalse(links.canCall, "\(identifiers)")
            XCTAssertNil(links.callURL)
            XCTAssertNil(links.faceTimeURL)
            XCTAssertNil(links.faceTimeAudioURL)
        }
    }

    func testTheMenuTitleWithNoName() {
        XCTAssertEqual(PersonCallLinks(name: "  ", identifiers: ["tel:+15550100101"]).callTitle, "Call")
    }
}
