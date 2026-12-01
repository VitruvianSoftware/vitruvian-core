// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Flight numbers in a message: found, never mistaken, and offered as "Track Flight UA 123".
final class FlightNumbersTests: XCTestCase {
    private func codes(_ text: String) -> [String] {
        FlightNumbers.find(in: text).map(\.code)
    }

    func testFindsFlightNumbersWithAndWithoutASpace() {
        XCTAssertEqual(codes("My flight is UA 123 tomorrow"), ["UA123"])
        XCTAssertEqual(codes("DL1234 lands at 5"), ["DL1234"])
        XCTAssertEqual(codes("Take BA 286 from SFO, then LH454."), ["BA286", "LH454"])
        XCTAssertEqual(codes("My flight DL 4567, then AA 89!"), ["DL4567", "AA89"])
    }

    func testAFlightKnowsItsPartsAndWhereItIs() throws {
        let text = "see UA 123 soon"
        let flight = try XCTUnwrap(FlightNumbers.find(in: text).first)
        XCTAssertEqual(flight.airline, "UA")
        XCTAssertEqual(flight.digits, "123")
        XCTAssertEqual(flight.title, "UA 123")
        XCTAssertEqual((text as NSString).substring(with: flight.range), "UA 123")
        XCTAssertEqual(flight.trackURL.absoluteString, "https://www.flightaware.com/live/flight/UA123")
    }

    /// The detector misses airlines it has no name for; the pattern reads those whose code is only ever an airline.
    func testThePatternReadsWhatTheDetectorMisses() {
        XCTAssertEqual(codes("I take B6 1234 daily"), ["B61234"])
        XCTAssertEqual(codes("B6 7"), [], "the pattern needs two digits at least")
        XCTAssertEqual(codes("ship lands TK 1984 at noon"), ["TK1984"])
    }

    /// An hour, a product, a quarter, a plain number: none is a flight.
    func testNothingElseIsAFlight() {
        for text in [
            "AM 9", "PM 5", "see you at 9 AM 9", "meet PM 5", "in AM 10 mins", "AM 100",
            "MS 365 and GP 100", "Q3 2024 results", "I am 9", "TV 55 and US 101", "PS 5 costs 500", "HD 1080",
            "iOS 17", "COVID 19", "flight number is 123", "room 123", "ua", "12345", "",
        ] {
            XCTAssertEqual(codes(text), [], text)
        }
    }

    func testAnAddressIsNotSearched() {
        let text = "read https://example.com/UA123 and UA 456"
        let excluded = SharedLinkDetector.matches(in: text, range: NSRange(location: 0, length: (text as NSString).length)).map(\.range)
        XCTAssertEqual(FlightNumbers.find(in: text, excluding: excluded).map(\.code), ["UA456"])
    }

    func testCodeLinksAndMentionsAreNotSearched() {
        let text = "UA 123 and UA 456 and UA 789 and @UA 321"
        let rich = RichText(text: text, entities: [
            TextEntity(kind: .code, offset: 11, length: 6),
            TextEntity(kind: .spoiler, offset: 22, length: 6),
        ])
        XCTAssertEqual(FlightNumbers.find(in: rich).map(\.code), ["UA123", "UA321"])
    }

    func testTheSameFlightIsOneLine() {
        let flights = FlightNumbers.find(in: "UA 123, then UA123, then DL 99 and DL 55")
        XCTAssertEqual(flights.count, 4)
        XCTAssertEqual(FlightNumbers.distinct(flights).map(\.code), ["UA123", "DL99", "DL55"])
    }

    func testAVeryLongTextIsNotSearched() {
        XCTAssertEqual(codes(String(repeating: "word UA 123 ", count: 2_000)), [])
    }

    // MARK: The message menu

    private func message(_ text: String) -> TimelineMessage {
        TimelineMessage(
            id: "$f", roomID: "!room:courier.local", sender: "@alice:courier.local", senderName: "Alice",
            senderAvatarPath: "", mine: false, ts: 1_760_600_000_000, kind: .text, body: text,
            rich: RichText(text: text), isEdited: false, editCount: 0, editFailed: nil, failedEditID: nil,
            fileName: "", mimeType: "", byteSize: nil, width: nil, height: nil, mediaPath: "",
            isGIF: false, viewOnce: false, statusLine: .sent, countsAsUnread: true, poll: nil, thread: nil,
            bookmarked: false, expiresAt: nil, timerChange: nil, call: nil, reply: nil, reactions: [],
            startsGroup: true, mediaRemoved: false)
    }

    private func moreItems(_ text: String) -> [MessageMenuItem] {
        let message = message(text)
        return MessageMenu.sections(
            for: message, available: (actions: [.reply, .copy], unavailable: []),
            features: ChatFeatures(source: .stored), disappearsIn: nil, time: { _ in "12:00" },
            flights: FlightNumbers.find(in: message.rich)
        ).flatMap { $0 }.first { $0.command == .more }?.children ?? []
    }

    func testTheMenuOffersTrackFlightForEachFlightInTheMessage() throws {
        let items = moreItems("I land on UA 123, my sister on DL 4567.")
        let tracks = items.filter { if case .trackFlight = $0.command { true } else { false } }
        XCTAssertEqual(tracks.map(\.title), ["Track Flight UA 123", "Track Flight DL 4567"])
        XCTAssertTrue(tracks.allSatisfy(\.isEnabled))
        XCTAssertEqual(tracks.first?.command, .trackFlight(try XCTUnwrap(URL(string: "https://www.flightaware.com/live/flight/UA123"))))
    }

    func testTheMenuHasNoTrackFlightWithoutOne() {
        for text in ["lunch at 9 AM 9?", "see you at 5 PM 5", "hello"] {
            XCTAssertFalse(moreItems(text).contains { if case .trackFlight = $0.command { true } else { false } }, text)
        }
        // Nor when the caller is not asked (the default).
        let message = message("UA 123")
        let sections = MessageMenu.sections(
            for: message, available: (actions: [.reply], unavailable: []), features: ChatFeatures(source: .stored),
            disappearsIn: nil, time: { _ in "12:00" })
        XCTAssertFalse(sections.flatMap { $0 }.flatMap { [$0] + $0.children }.contains {
            if case .trackFlight = $0.command { true } else { false }
        })
    }

    func testTheMenuLimitsTheLines() {
        let items = moreItems("UA 111 UA 222 UA 333 UA 444 UA 555")
        XCTAssertEqual(items.filter { if case .trackFlight = $0.command { true } else { false } }.count,
                       MessageMenu.maximumFlightItems)
    }
}
