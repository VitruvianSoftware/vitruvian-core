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

    /// Nil unless `airline` is two upper-case letters or digits and `digits` is one to four digits (ASCII): what goes
    /// into the address, so nothing else ever does.
    public init?(airline: String, digits: String, range: NSRange) {
        func ascii(_ s: String, _ allowed: (UInt8) -> Bool) -> Bool { s.utf8.allSatisfy(allowed) }
        guard airline.utf8.count == 2, ascii(airline, { ($0 >= 0x41 && $0 <= 0x5A) || ($0 >= 0x30 && $0 <= 0x39) }),
              (1 ... 4).contains(digits.utf8.count), ascii(digits, { $0 >= 0x30 && $0 <= 0x39 }) else { return nil }
        self.airline = airline
        self.digits = digits
        self.range = range
    }

    /// FlightAware's front page: where a link goes if an address could not be made (it always can, from a valid code).
    static let flightAwareHome = URL(string: "https://www.flightaware.com")! // a literal that is a valid address

    /// The code FlightAware takes: "UA123".
    public var code: String { airline + digits }

    /// As it reads in a menu: "UA 123".
    public var title: String { "\(airline) \(digits)" }

    /// The flight's live page.
    public var trackURL: URL {
        URL(string: "https://www.flightaware.com/live/flight/\(code)") ?? Self.flightAwareHome
    }
}

/// Finds flight numbers in message text. macOS's own detector (`NSDataDetector`, transit information) goes first: it
/// knows which two-character codes are airlines. A conservative pattern then reads what it missed. Both are held to the
/// same rules, because two letters and a number are written for many things that are not flights ("PR 5666", "VS 2022",
/// "AC 220 volts", "UL 94", "CX 2024"):
///
/// - A number that reads as a year (four digits, 1900 to 2099) is never a flight, even beside a flight word: "flight
///   UA 2024" is skipped, a real UA 2024 being rarer than a year written after a code. (UA 2100 and UA 1899 are flights.)
/// - A code that is also an everyday or technical abbreviation (`ambiguousCodes`) is a flight only with a flight word
///   within a few words of it ("flight", "boarding", "gate", "lands").
/// - The pattern reads a code that is not one of the carriers in `patternAirlines` only with a flight word near it.
/// - Never an hour ("AM 9", "PM 5").
public enum FlightNumbers {
    /// Longer text is not searched: a flight number is a word in a message, and the scan is for messages.
    public static let maximumLength = 10_000

    /// Codes that read as the time of day, which the detector takes as Aeroméxico's and a pattern would take as an airline.
    private static let notAirlines: Set<String> = ["AM", "PM"]

    /// Airlines the pattern may read with no flight word near: major carriers whose code is not also an abbreviation
    /// people write next to a number.
    static let patternAirlines: Set<String> = [
        "AA", "AF", "AY", "AZ", "B6", "BA", "CX", "CZ", "DL", "EI", "EK", "F9", "FR", "G4", "IB", "JL", "KE", "KQ", "LH",
        "LX", "MH", "MU", "NH", "NK", "NZ", "OZ", "QF", "QR", "QX", "RJ", "SK", "SQ", "TK", "TP", "UA", "VA", "VN", "VY",
        "WN", "WS", "W6", "KL", "BR", "SU",
    ]

    /// Codes that are also words, abbreviations, standards or products (PR 5666, VS 2022, AC 220 volts, UL 94, Mac OS
    /// 14, IT 2, EU 5, CI 3). The detector knows some of them as airlines, but a person writing one next to a number
    /// rarely means a flight, so one needs a flight word near it.
    static let ambiguousCodes: Set<String> = [
        "PR", "OS", "AC", "VS", "UL", "MS", "IT", "TV", "US", "EU", "UK", "CA", "AS", "AI", "LA", "SA", "EW", "HA", "ET",
        "TG", "LO", "SN", "FI", "CI", "GA", "SY", "SV", "XL", "ZH", "HU", "EY", "DY", "AV", "AK", "ID",
        "IP", "PC", "PS", "HD", "UX", "UI", "QA", "GB", "MB", "KB", "TB", "PO", "PM", "AM",
    ]

    /// Words that say a flight is meant.
    static let flightWords: Set<String> = [
        "flight", "flights", "flying", "fly", "flew", "boarding", "board", "gate", "departs", "departing", "departure",
        "lands", "landing", "landed", "arrives", "arriving", "arrival", "layover", "airline", "airport", "plane", "terminal",
        "takeoff", "connecting",
    ]

    /// How many words either side of a number a flight word may sit.
    static let flightWordReach = 4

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
            let digits = (matched as NSString).substring(with: parts.range(at: 2))
            guard !notAirlines.contains(airline), !isYear(digits) else { continue }
            if ambiguousCodes.contains(airline), !hasFlightWord(near: match.range, in: ns) { continue }
            if let flight = FlightNumber(airline: airline, digits: digits, range: match.range) { found.append(flight) }
        }
        for match in pattern?.matches(in: text, options: [], range: whole) ?? [] where free(match.range) {
            let airline = ns.substring(with: match.range(at: 1))
            let digits = ns.substring(with: match.range(at: 2))
            guard !notAirlines.contains(airline), !isYear(digits) else { continue }
            guard patternAirlines.contains(airline) || hasFlightWord(near: match.range, in: ns) else { continue }
            if let flight = FlightNumber(airline: airline, digits: digits, range: match.range) { found.append(flight) }
        }
        return found.sorted { $0.range.location < $1.range.location }
    }

    /// Four digits that read as a year, 1900 to 2099.
    static func isYear(_ digits: String) -> Bool {
        guard digits.count == 4, let value = Int(digits) else { return false }
        return (1900 ... 2099).contains(value)
    }

    /// Whether a flight word stands within `flightWordReach` words of `range`.
    static func hasFlightWord(near range: NSRange, in text: NSString) -> Bool {
        func words(_ s: String) -> [String] {
            s.lowercased().split(whereSeparator: { !$0.isLetter }).map(String.init)
        }
        let before = text.substring(to: range.location)
        let after = text.substring(from: range.location + range.length)
        // A bounded slice either side: a word is far from a number the reach away, and the text may be long.
        let slice = 80
        let near = words(String(before.suffix(slice))).suffix(flightWordReach)
            + words(String(after.prefix(slice))).prefix(flightWordReach)
        return near.contains { flightWords.contains($0) }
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
