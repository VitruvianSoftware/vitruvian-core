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

    /// An identifier that is an email with a query, a fragment and a path stuck on must not carry them into the
    /// FaceTime address.
    func testAnEmailThatIsNotAPlainAddressIsRefused() {
        let hostile = [
            "a@b.com?video=1&x=y#z/../q", "mailto:a@b.com?subject=x", "a@b.com#frag", "a@b.com/path", "a@b.com&x=y",
            "a b@c.com", "a@b@c.com", "a%40b.com@c.com", "a@b", "a@.com", "@b.com", "a@-b.com", "a@b..com",
            "a@b.com\nx", "a@b.c\u{0}om",
        ]
        for identifier in hostile {
            let links = PersonCallLinks(name: "Ana", identifiers: [identifier])
            XCTAssertNil(links.email, identifier)
            XCTAssertNil(links.faceTimeURL, identifier)
            XCTAssertNil(links.faceTimeAudioURL, identifier)
            XCTAssertFalse(links.canCall, identifier)
        }
        // A hostile one beside a good one: the good one is used, and nothing of the other leaks in.
        let links = PersonCallLinks(name: "Ana", identifiers: ["a@b.com?video=1&x=y#z/../q", "ana@example.com"])
        for url in [links.faceTimeURL, links.faceTimeAudioURL].compactMap({ $0?.absoluteString }) {
            let address = url.components(separatedBy: "://").last
            XCTAssertEqual(address, "ana@example.com", url)
        }
    }

    func testPlainAddressesAreKept() {
        for address in ["ana@example.com", "ana.lee+work@example.co.uk", "a_b-c@sub.example.org"] {
            XCTAssertEqual(PersonCallLinks(name: "A", identifiers: [address]).faceTimeURL?.absoluteString,
                           "facetime://\(address)", address)
        }
    }
}
