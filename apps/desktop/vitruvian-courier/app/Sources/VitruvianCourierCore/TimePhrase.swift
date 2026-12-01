// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import Foundation

/// A time typed in words, as Remind Me, Send Later and Snooze take it: "tomorrow at 9", "monday morning", "in 2 hours",
/// "next friday 5pm", "december 25 at 3pm".
///
/// Two readers work in turn. The first is small and ours: it knows today, tomorrow, the days of the week ("next
/// friday" is the Friday of next week), "next week", a clock time ("9", "9am", "5:30 pm", "17:00", "noon",
/// "midnight"), the parts of a day (morning 09:00, afternoon 13:00, evening 18:00, tonight 20:00) and "in N minutes,
/// hours, days or weeks". It works from `now`, so it gives the same answer on any day a test runs. What it can't read
/// goes to `NSDataDetector`, which knows dates written out ("Dec 25", "12/25/2026 3pm").
///
/// Without a meaning for the hour ("at 5"), 1 to 6 is the afternoon and 7 to 11 the morning, as people say it; a part
/// of the day ("tomorrow evening at 6") settles it. Only a bare time of day, with no date or part of the day in it ("9",
/// "at 3", "noon"), rolls on to tomorrow when today's has gone: "9am" at 3pm is tomorrow's. Anything with a date ("today
/// at 9", "monday", "tonight", "dec 25") is never moved: a past one is read as the past, and the sheets say "That time has
/// passed" (`status`). "yesterday" and "last friday" are read too, so they say that rather than "couldn't understand".
/// A clock time that can't be one ("9:60", "13pm", "0am") is not read at all, whatever `NSDataDetector` makes of it.
public enum TimePhrase {
    /// The field's placeholder, as Beeper words it.
    public static var placeholder: String {
        String(localized: "When? (try typing something like “tomorrow at 9”)")
    }

    /// What the preview line says when a phrase can't be read.
    public static var notUnderstood: String { String(localized: "Couldn’t understand that") }

    /// The hours the parts of a day stand for.
    public enum DayPart: String, CaseIterable, Sendable {
        case morning, afternoon, evening, tonight

        public var hour: Int {
            switch self {
            case .morning: 9
            case .afternoon: 13
            case .evening: 18
            case .tonight: 20
            }
        }

        /// An hour said without am or pm ("tomorrow evening at 6") is in the afternoon from this part of the day on.
        fileprivate var isAfternoonOrLater: Bool { self != .morning }
    }

    /// What the preview line shows for what was typed.
    public enum Status: Equatable, Sendable {
        /// Nothing typed: no line.
        case empty
        /// The time it means, and how it is said ("Mon, Dec 1, 9:00 AM").
        case ready(Date, String)
        /// A reason to show in red: it couldn't be read, or it is too soon or too far.
        case invalid(String)
    }

    /// What a sheet does with the words typed in its field.
    public enum Choice: Equatable, Sendable {
        /// Nothing typed: the picker's time stands.
        case picker
        /// A time that was understood: it wins over the picker.
        case typed(Date)
        /// Something that wasn't understood (or is too soon or too far): there is nothing to confirm yet.
        case blocked
    }

    /// Which time a sheet's button confirms, given what was typed.
    public static func choice(of typed: String, now: Date = Date(), calendar: Calendar = .current) -> Choice {
        switch status(of: typed, now: now, calendar: calendar) {
        case .empty: .picker
        case let .ready(date, _): .typed(date)
        case .invalid: .blocked
        }
    }

    // MARK: - What the field shows

    /// Reads `text` and says what the preview line shows: the resolved time, or why there is none. The time must be a
    /// minute or more away and within 5 years, as Send Later and reminders take it (`ScheduleTime`).
    public static func status(of text: String, now: Date = Date(), calendar: Calendar = .current,
                              locale: Locale = .current,
                              detect: (String) -> Date? = { TimePhrase.detectDate(in: $0) }) -> Status {
        guard !normalized(text).isEmpty else { return .empty }
        guard let date = resolve(text, now: now, calendar: calendar, detect: detect) else { return .invalid(notUnderstood) }
        if let problem = ScheduleTime.problem(with: date, now: now, calendar: calendar) { return .invalid(problem) }
        return .ready(date, describe(date, now: now, calendar: calendar, locale: locale))
    }

    /// "Mon, Dec 1, 9:00 AM" (as the locale writes it), in `calendar`'s time zone; the year is added when it isn't this one.
    public static func describe(_ date: Date, now: Date = Date(), calendar: Calendar = .current,
                                locale: Locale = .current) -> String {
        let showsYear = calendar.component(.year, from: date) != calendar.component(.year, from: now)
        // One localized template: the locale puts the pieces in its own order and joins them its own way.
        let format = DateFormatter()
        format.locale = locale
        format.calendar = calendar
        format.timeZone = calendar.timeZone
        format.setLocalizedDateFormatFromTemplate(showsYear ? "EEE MMM d y jmm" : "EEE MMM d jmm")
        return format.string(from: date)
    }

    // MARK: - Reading

    /// The time `text` means, or nil when it isn't one. The time may be in the past (a phrase with a date that has
    /// gone): `status` says so. `detect` reads what the first reader doesn't (tests give their own; the default is
    /// `NSDataDetector`).
    public static func resolve(_ text: String, now: Date = Date(), calendar: Calendar = .current,
                               detect: (String) -> Date? = { TimePhrase.detectDate(in: $0) }) -> Date? {
        let text = normalized(text)
        guard !text.isEmpty else { return nil }
        if let date = offset(text, now: now, calendar: calendar) { return date }
        if let candidate = grammar(text, now: now, calendar: calendar) {
            return settle(candidate, now: now, calendar: calendar)
        }
        // A clock time that is out of range is none: the detector must not make something of it.
        guard !hasImpossibleClock(text) else { return nil }
        return written(text, now: now, calendar: calendar, detect: detect)
    }

    private struct Candidate {
        var date: Date
        /// A bare time of day ("9", "noon"): if today's has gone, it is tomorrow's.
        var rollsToTomorrow: Bool
    }

    /// A bare time of day that has gone is tomorrow's; anything else is what it says, even when that is past.
    private static func settle(_ candidate: Candidate, now: Date, calendar: Calendar) -> Date? {
        guard candidate.rollsToTomorrow, candidate.date <= now else { return candidate.date }
        return calendar.date(byAdding: .day, value: 1, to: candidate.date)
    }

    private static let clockLikePattern = try! NSRegularExpression(pattern: #"^(\d{1,3}):(\d{1,3})(am|pm)?$|^(\d{1,3})(am|pm)$"#)

    /// A word that is plainly a clock time ("9:60", "13pm", "0am", "25:00") whose numbers can't be one; also "13 pm".
    private static func hasImpossibleClock(_ text: String) -> Bool {
        let words = text.split(separator: " ").map(String.init)
        for (index, word) in words.enumerated() {
            var candidate = word
            if index + 1 < words.count, words[index + 1] == "am" || words[index + 1] == "pm",
               word.allSatisfy({ $0.isNumber || $0 == ":" }) {
                candidate = word + words[index + 1]
            }
            let range = NSRange(candidate.startIndex..., in: candidate)
            guard clockLikePattern.firstMatch(in: candidate, range: range) != nil else { continue }
            var unused = 0
            if clock(candidate, following: nil, consumed: &unused) == nil { return true }
        }
        return false
    }

    /// Lowercase, one space between words, "a.m." as "am", "@" as "at", and no commas or a full stop at the end.
    private static func normalized(_ text: String) -> String {
        var text = text.lowercased()
        for (from, to) in [("a.m.", "am"), ("p.m.", "pm"), ("@", " at "), (",", " "), (";", " "), ("!", " "), ("?", " ")] {
            text = text.replacingOccurrences(of: from, with: to)
        }
        // "9 o'clock" is "9".
        if let regex = try? NSRegularExpression(pattern: #"(\d{1,2})\s*o['’]?clock"#) {
            text = regex.stringByReplacingMatches(in: text, range: NSRange(text.startIndex..., in: text), withTemplate: "$1")
        }
        var words = text.split(whereSeparator: \.isWhitespace).map(String.init)
        if let last = words.last, last.hasSuffix("."), last.count > 1 { words[words.count - 1] = String(last.dropLast()) }
        return words.joined(separator: " ")
    }

    // MARK: "in 2 hours"

    private static let numberWords: [String: Double] = [
        "a": 1, "an": 1, "one": 1, "two": 2, "three": 3, "four": 4, "five": 5, "six": 6, "seven": 7, "eight": 8,
        "nine": 9, "ten": 10, "fifteen": 15, "twenty": 20, "thirty": 30, "forty": 40, "fifty": 50, "sixty": 60,
        "half": 0.5, "couple": 2,
    ]

    private static let offsetPattern: NSRegularExpression = {
        let words = numberWords.keys.sorted { $0.count > $1.count }.joined(separator: "|")
        return try! NSRegularExpression(
            pattern: #"^(?:in\s+)?(\d+(?:\.\d+)?|(?:"# + words + #")(?:\s+an?)?)\s*(m|mins?|minutes?|h|hrs?|hours?|d|days?|w|wks?|weeks?)(?:\s+from\s+now)?$"#)
    }()

    /// "in 30 minutes", "in an hour", "in 2 hours", "in half an hour", "in 3 days", "in 2 weeks": from now. Days and
    /// weeks keep the time of day.
    private static func offset(_ text: String, now: Date, calendar: Calendar) -> Date? {
        let range = NSRange(text.startIndex..., in: text)
        guard let match = offsetPattern.firstMatch(in: text, range: range),
              let amountRange = Range(match.range(at: 1), in: text),
              let unitRange = Range(match.range(at: 2), in: text)
        else { return nil }
        let amountText = String(text[amountRange])
        let unit = String(text[unitRange])
        let amount: Double
        if let number = Double(amountText) {
            amount = number
        } else {
            // "an" and "a" read as one, and "half an" as a half.
            let first = amountText.split(separator: " ").first.map(String.init) ?? amountText
            guard let word = numberWords[first] else { return nil }
            amount = word
        }
        guard amount > 0, amount <= 100_000 else { return nil }
        // A bare "9 m" or "5 d" with no "in" is no offset a person means; a unit spelled out is.
        let spelledOut = unit.count > 1
        if !spelledOut, !text.hasPrefix("in "), !text.hasSuffix("from now") { return nil }
        switch unit.first ?? " " {
        case "m": return now.addingTimeInterval(amount * 60)
        case "h": return now.addingTimeInterval(amount * 3600)
        case "d":
            return amount.rounded() == amount
                ? calendar.date(byAdding: .day, value: Int(amount), to: now)
                : now.addingTimeInterval(amount * 86_400)
        default:
            return amount.rounded() == amount
                ? calendar.date(byAdding: .day, value: Int(amount) * 7, to: now)
                : now.addingTimeInterval(amount * 7 * 86_400)
        }
    }

    // MARK: "tomorrow at 9", "monday morning"

    private enum Day {
        case today, tomorrow, yesterday, nextWeek
        /// A day of the week as `Calendar` numbers them (1 is Sunday); `next` is "next friday".
        case weekday(Int, next: Bool)
        /// "last friday": the one before today.
        case lastWeekday(Int)
    }

    private static let weekdays: [String: Int] = [
        "sunday": 1, "sun": 1, "monday": 2, "mon": 2, "tuesday": 3, "tue": 3, "tues": 3, "wednesday": 4, "wed": 4,
        "thursday": 5, "thu": 5, "thur": 5, "thurs": 5, "friday": 6, "fri": 6, "saturday": 7, "sat": 7,
    ]

    /// Words that carry no meaning of their own in "at 9 on the morning of friday".
    private static let fillers: Set<String> = ["at", "on", "the", "in", "this", "around", "about", "by", "for", "of", "from", "after"]

    private static let clockPattern = try! NSRegularExpression(pattern: #"^(\d{1,2})(?::(\d{2}))?(am|pm)?$"#)

    private struct Clock {
        var hour: Int
        var minute: Int
    }

    /// The first reader. Nil when a word is none it knows, or there is nothing to go on.
    private static func grammar(_ text: String, now: Date, calendar: Calendar) -> Candidate? {
        let words = text.split(separator: " ").map(String.init)
        var day: Day?
        var part: DayPart?
        var time: (hour: Int, minute: Int, meridiem: String?)?
        var nextIsPending = false
        var lastIsPending = false
        var index = 0
        while index < words.count {
            let word = words[index]
            index += 1
            if fillers.contains(word) { continue }
            if word == "next" { nextIsPending = true; continue }
            if word == "last" { lastIsPending = true; continue }
            if word == "yesterday" { day = .yesterday; continue }
            if word == "today" { day = .today; continue }
            if word == "tomorrow" || word == "tmrw" || word == "tmr" { day = .tomorrow; continue }
            if word == "tonight" { if day == nil { day = .today }; part = .tonight; continue }
            if word == "night" { part = .tonight; continue }
            if word == "week", nextIsPending { day = .nextWeek; nextIsPending = false; continue }
            if word == "weekend" { day = .weekday(7, next: nextIsPending); nextIsPending = false; continue }
            if let weekday = weekdays[word] {
                day = lastIsPending ? .lastWeekday(weekday) : .weekday(weekday, next: nextIsPending)
                nextIsPending = false
                lastIsPending = false
                continue
            }
            if let found = DayPart(rawValue: word) { part = found; continue }
            if word == "noon" || word == "midday" { time = (12, 0, nil); continue }
            if word == "midnight" { time = (0, 0, nil); continue }
            if let clock = clock(word, following: index < words.count ? words[index] : nil, consumed: &index) {
                time = clock
                continue
            }
            return nil
        }
        // "next" with nothing to be next of.
        guard !nextIsPending, !lastIsPending, day != nil || part != nil || time != nil else { return nil }

        let hourMinute = resolvedClock(time, part: part, hasDay: day != nil)
        guard let hourMinute else { return nil }
        let start = calendar.startOfDay(for: now)
        let base: Date?
        switch day {
        case .tomorrow?:
            base = calendar.date(byAdding: .day, value: 1, to: start)
        case .yesterday?:
            base = calendar.date(byAdding: .day, value: -1, to: start)
        case .nextWeek?:
            base = daysAhead(untilWeekday: 2, from: now, calendar: calendar, strictlyAfterToday: true)
                .flatMap { calendar.date(byAdding: .day, value: $0, to: start) }
        case let .weekday(weekday, next)?:
            let ahead = next
                ? daysAheadToNextWeek(weekday: weekday, from: now, calendar: calendar)
                : daysAhead(untilWeekday: weekday, from: now, calendar: calendar, strictlyAfterToday: false)
            base = ahead.flatMap { calendar.date(byAdding: .day, value: $0, to: start) }
        case let .lastWeekday(weekday)?:
            // The last one before today: a week back when today is that day.
            let today = calendar.component(.weekday, from: now)
            let back = (today - weekday + 7) % 7
            base = calendar.date(byAdding: .day, value: -(back == 0 ? 7 : back), to: start)
        case .today?, nil:
            base = start
        }
        guard let base,
              let date = calendar.date(bySettingHour: hourMinute.hour, minute: hourMinute.minute, second: 0, of: base)
        else { return nil }
        // Only a bare time of day rolls: no date, no part of the day.
        return Candidate(date: date, rollsToTomorrow: day == nil && part == nil && time != nil)
    }

    /// A clock word ("9", "9am", "5:30pm", "17:00"), or a number followed by "am" or "pm" ("9 am"); `index` moves past
    /// the second word when it was used.
    private static func clock(_ word: String, following next: String?, consumed index: inout Int)
        -> (hour: Int, minute: Int, meridiem: String?)? {
        var meridiem: String?
        var candidate = word
        if (next == "am" || next == "pm"), word.allSatisfy({ $0.isNumber || $0 == ":" }) {
            candidate = word + next!
            meridiem = next
            index += 1
        }
        let range = NSRange(candidate.startIndex..., in: candidate)
        guard let match = clockPattern.firstMatch(in: candidate, range: range),
              let hourRange = Range(match.range(at: 1), in: candidate), let hour = Int(candidate[hourRange])
        else { return nil }
        var minute = 0
        if let minuteRange = Range(match.range(at: 2), in: candidate) {
            guard let value = Int(candidate[minuteRange]), value < 60 else { return nil }
            minute = value
        }
        if let meridiemRange = Range(match.range(at: 3), in: candidate) { meridiem = String(candidate[meridiemRange]) }
        if meridiem != nil { guard (1 ... 12).contains(hour) else { return nil } } else { guard hour < 24 else { return nil } }
        return (hour, minute, meridiem)
    }

    /// The 24-hour time a clock word and a part of the day make; with neither, 09:00 for a named day.
    private static func resolvedClock(_ time: (hour: Int, minute: Int, meridiem: String?)?, part: DayPart?,
                                      hasDay: Bool) -> Clock? {
        guard let time else {
            if let part { return Clock(hour: part.hour, minute: 0) }
            return hasDay ? Clock(hour: 9, minute: 0) : nil
        }
        var hour = time.hour
        switch time.meridiem ?? "" {
        case "am": hour = hour == 12 ? 0 : hour
        case "pm": hour = hour == 12 ? 12 : hour + 12
        default:
            // "12" is noon; the hours people say alone: 1 to 6 are the afternoon, 7 to 11 the morning, unless the part
            // of the day says otherwise.
            if let part, (1 ... 11).contains(hour) {
                if part.isAfternoonOrLater { hour += 12 }
            } else if (1 ... 6).contains(hour) {
                hour += 12
            }
        }
        return Clock(hour: hour, minute: time.minute)
    }

    /// Days from today to the first `weekday` (1 is Sunday): today when it is that day and not `strictlyAfterToday`.
    private static func daysAhead(untilWeekday weekday: Int, from now: Date, calendar: Calendar,
                                  strictlyAfterToday: Bool) -> Int? {
        let today = calendar.component(.weekday, from: now)
        var ahead = (weekday - today + 7) % 7
        if ahead == 0, strictlyAfterToday { ahead = 7 }
        return ahead
    }

    /// "next friday": the Friday of next week, the week starting on Monday.
    private static func daysAheadToNextWeek(weekday: Int, from now: Date, calendar: Calendar) -> Int? {
        let today = (calendar.component(.weekday, from: now) + 5) % 7 // Monday is 0
        let target = (weekday + 5) % 7
        return 7 - today + target
    }

    // MARK: Dates written out

    private static let timeMarkerPattern = try! NSRegularExpression(
        pattern: #"\d\s*(am|pm)|\d:\d{2}|\bnoon\b|\bmidnight\b|\bat\s+\d"#)

    /// The second reader: `detect` for the dates written out. A part of the day is taken out first and sets the hour;
    /// a date with no time of its own is 09:00, as a day alone is.
    private static func written(_ text: String, now: Date, calendar: Calendar, detect: (String) -> Date?) -> Date? {
        var words = text.split(separator: " ").map(String.init)
        var part: DayPart?
        words.removeAll { word in
            guard let found = DayPart(rawValue: word) else { return false }
            part = found
            return true
        }
        let rest = words.joined(separator: " ")
        guard !rest.isEmpty, let detected = detect(rest) else { return nil }
        let range = NSRange(rest.startIndex..., in: rest)
        let hasTime = timeMarkerPattern.firstMatch(in: rest, range: range) != nil
        var date = detected
        if !hasTime {
            let hour = part?.hour ?? 9
            guard let set = calendar.date(bySettingHour: hour, minute: 0, second: 0, of: detected) else { return nil }
            date = set
        }
        // A date written out is that date: with no year it is this year's, and past if it has gone.
        return date
    }

    private static let detectorFillers: Set<String> = [
        "at", "on", "the", "in", "of", "around", "about", "by", "for", "from", "this", "next", "st", "nd", "rd", "th",
    ]

    /// `NSDataDetector`'s one date in `text`, when it is all of `text` but filler words.
    public static func detectDate(in text: String) -> Date? {
        guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.date.rawValue) else { return nil }
        let string = text as NSString
        let matches = detector.matches(in: text, range: NSRange(location: 0, length: string.length))
        guard matches.count == 1, let match = matches.first, let date = match.date else { return nil }
        let leftover = string.replacingCharacters(in: match.range, with: " ").lowercased()
        let words = leftover.split(whereSeparator: { !$0.isLetter }).map(String.init)
        guard words.allSatisfy(detectorFillers.contains) else { return nil }
        return date
    }
}
