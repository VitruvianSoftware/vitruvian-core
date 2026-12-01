// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// A flight number in a message ("UA 123", "DL1234"): the airline's two-character code and the number, where it
/// stands in the text, and where to follow the flight.
public struct FlightNumber: Equatable, Hashable, Sendable {
    /// The airline's code, upper case ("UA").
    public let airline: String
    /// The digits ("123").
    public let digits: String
    /// Where it stands in the text, in UTF-16 units.
    public let range: NSRange

    public init(airline: String, digits: String, range: NSRange) {
        self.airline = airline
        self.digits = digits
        self.range = range
    }

    /// The code FlightAware takes: "UA123".
    public var code: String { airline + digits }

    /// As it reads in a menu: "UA 123".
    public var title: String { "\(airline) \(digits)" }

    /// The flight's live page.
    public var trackURL: URL {
        URL(string: "https://www.flightaware.com/live/flight/\(code)") ?? URL(fileURLWithPath: "/")
    }
}

/// Finds flight numbers in message text. macOS's own detector (`NSDataDetector`, transit information) goes first: it
/// knows which two-character codes are airlines. A conservative pattern then reads what it missed, for the airlines
/// that are never anything else. A flight number is never an hour ("AM 9", "PM 5"), a product ("MS 365") or a time of
/// the year ("Q3 2024").
public enum FlightNumbers {
    /// Longer text is not searched: a flight number is a word in a message, and the scan is for messages.
    public static let maximumLength = 10_000

    /// Codes that read as the time of day, which the detector takes as Aeroméxico's and a pattern would take as an airline.
    private static let notAirlines: Set<String> = ["AM", "PM"]

    /// Airlines the pattern may read without the detector's help: two upper-case characters, then two to four digits.
    /// Codes that are also an abbreviation people write next to a number (MS 365, CA 1234, AS 2, AI 2024, LA 101,
    /// SA 2022, TV 55) are left to the detector, which weighs them.
    static let patternAirlines: Set<String> = [
        "AA", "AC", "AF", "AK", "AV", "AY", "AZ", "B6", "BA", "BR", "CI", "CX", "CZ", "DL", "DY", "EI", "EK", "ET",
        "EW", "EY", "F9", "FI", "FR", "G4", "GA", "HA", "HU", "IB", "JL", "KE", "KL", "KQ", "LH", "LO", "LX", "LY",
        "MH", "MU", "NH", "NK", "NZ", "OS", "OZ", "PR", "QF", "QR", "QX", "RJ", "SK", "SN", "SQ", "SU", "SV", "SY",
        "TG", "TK", "TP", "UA", "UL", "VA", "VN", "VS", "VY", "WN", "WS", "W6", "XL", "ZH",
    ]

    /// One detector, one reader at a time: `NSDataDetector` is not documented as safe across threads (as
    /// `SharedLinkDetector` does for links).
    private static let lock = NSLock()
    private static let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.transitInformation.rawValue)

    private static func detected(in text: String, range: NSRange) -> [NSTextCheckingResult] {
        lock.lock()
        defer { lock.unlock() }
        return detector?.matches(in: text, options: [], range: range) ?? []
    }

    /// A code and a number, as the detector's match reads: "UA 123", "dl1234".
    private static let shape = try? NSRegularExpression(pattern: #"^([A-Za-z0-9]{2})\s?([0-9]{1,4})$"#)

    /// The pattern's reading of the text: a code, an optional space, two to four digits, standing alone.
    private static let pattern = try? NSRegularExpression(
        pattern: #"(?<![A-Za-z0-9])([A-Z][A-Z0-9]|[0-9][A-Z])[  ]?([0-9]{2,4})(?![A-Za-z0-9])"#
    )

    /// The flight numbers in `text`, in order, none inside an `excluded` range.
    public static func find(in text: String, excluding excluded: [NSRange] = []) -> [FlightNumber] {
        let ns = text as NSString
        guard ns.length >= 3, ns.length <= maximumLength, text.contains(where: \.isNumber) else { return [] }
        let whole = NSRange(location: 0, length: ns.length)
        var found: [FlightNumber] = []

        func free(_ range: NSRange) -> Bool {
            !excluded.contains { NSIntersectionRange($0, range).length > 0 }
                && !found.contains { NSIntersectionRange($0.range, range).length > 0 }
        }

        for match in detected(in: text, range: whole)
        where match.resultType == .transitInformation && free(match.range) {
            let matched = ns.substring(with: match.range)
            guard let parts = shape?.firstMatch(in: matched, range: NSRange(location: 0, length: (matched as NSString).length)),
                  parts.numberOfRanges == 3 else { continue }
            let airline = (matched as NSString).substring(with: parts.range(at: 1)).uppercased()
            guard !notAirlines.contains(airline) else { continue }
            found.append(FlightNumber(airline: airline, digits: (matched as NSString).substring(with: parts.range(at: 2)),
                                      range: match.range))
        }
        for match in pattern?.matches(in: text, options: [], range: whole) ?? [] where free(match.range) {
            let airline = ns.substring(with: match.range(at: 1))
            guard patternAirlines.contains(airline) else { continue }
            found.append(FlightNumber(airline: airline, digits: ns.substring(with: match.range(at: 2)), range: match.range))
        }
        return found.sorted { $0.range.location < $1.range.location }
    }

    /// The flight numbers in a message: not in its code, links, mentions or spoilers, and not in an address.
    public static func find(in rich: RichText) -> [FlightNumber] {
        let ns = rich.text as NSString
        var excluded: [NSRange] = rich.entities.filter {
            switch $0.kind {
            case .code, .pre, .link, .mention, .spoiler: true
            default: false
            }
        }.map(\.range)
        if ns.length > 0, ns.length <= maximumLength {
            excluded += SharedLinkDetector.matches(in: rich.text, range: NSRange(location: 0, length: ns.length)).map(\.range)
        }
        return find(in: rich.text, excluding: excluded)
    }

    /// The same flight once each, first appearance first.
    public static func distinct(_ flights: [FlightNumber]) -> [FlightNumber] {
        var seen: Set<String> = []
        return flights.filter { seen.insert($0.code).inserted }
    }
}
