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
/// of the day ("tomorrow evening at 6") settles it. A time already past rolls on to its next turn: "9am" at 3pm is
/// tomorrow's, "monday" on a Monday afternoon is next Monday's. A day that was named and has gone ("today at 9" at 3pm)
/// is not guessed at: there is no answer.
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
        /// The time it means, and how it is said ("Mon, Dec 1 at 9:00 AM").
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
                              locale: Locale = .current) -> Status {
        guard !normalized(text).isEmpty else { return .empty }
        guard let date = resolve(text, now: now, calendar: calendar) else { return .invalid(notUnderstood) }
        if let problem = ScheduleTime.problem(with: date, now: now, calendar: calendar) { return .invalid(problem) }
        return .ready(date, describe(date, now: now, calendar: calendar, locale: locale))
    }

    /// "Mon, Dec 1 at 9:00 AM", in `calendar`'s time zone; the year is added when it isn't this one.
    public static func describe(_ date: Date, now: Date = Date(), calendar: Calendar = .current,
                                locale: Locale = .current) -> String {
        let showsYear = calendar.component(.year, from: date) != calendar.component(.year, from: now)
        let dayFormat = DateFormatter()
        dayFormat.locale = locale
        dayFormat.calendar = calendar
        dayFormat.timeZone = calendar.timeZone
        dayFormat.setLocalizedDateFormatFromTemplate(showsYear ? "EEE MMM d y" : "EEE MMM d")
        let timeFormat = DateFormatter()
        timeFormat.locale = locale
        timeFormat.calendar = calendar
        timeFormat.timeZone = calendar.timeZone
        timeFormat.setLocalizedDateFormatFromTemplate("jmm")
        let day = dayFormat.string(from: date)
        let time = timeFormat.string(from: date)
        return String(localized: "\(day) at \(time)")
    }

    // MARK: - Reading

    /// The time `text` means, or nil when it isn't one. `detect` reads what the first reader doesn't (tests give their
    /// own; the default is `NSDataDetector`).
    public static func resolve(_ text: String, now: Date = Date(), calendar: Calendar = .current,
                               detect: (String) -> Date? = { TimePhrase.detectDate(in: $0) }) -> Date? {
        let text = normalized(text)
        guard !text.isEmpty else { return nil }
        if let date = offset(text, now: now, calendar: calendar) { return date }
        if let candidate = grammar(text, now: now, calendar: calendar) {
            return settle(candidate, now: now, calendar: calendar)
        }
        return written(text, now: now, calendar: calendar, detect: detect)
    }

    /// How a time that is already past moves on to its next turn.
    private enum Roll { case none, day, week, year }

    private struct Candidate {
        var date: Date
        var roll: Roll
    }

    /// A candidate that is still to come is its date; one that is past rolls on if it may, once, and is nothing if it
    /// may not or is still past.
    private static func settle(_ candidate: Candidate, now: Date, calendar: Calendar) -> Date? {
        if candidate.date > now { return candidate.date }
        let component: Calendar.Component
        let value: Int
        switch candidate.roll {
        case .none: return nil
        case .day: (component, value) = (.day, 1)
        case .week: (component, value) = (.day, 7)
        case .year: (component, value) = (.year, 1)
        }
        guard let next = calendar.date(byAdding: component, value: value, to: candidate.date), next > now else { return nil }
        return next
    }

    /// Lowercase, one space between words, "a.m." as "am", "@" as "at", and no commas or a full stop at the end.
    private static func normalized(_ text: String) -> String {
        var text = text.lowercased()
        for (from, to) in [("a.m.", "am"), ("p.m.", "pm"), ("@", " at "), (",", " "), (";", " "), ("!", " "), ("?", " ")] {
            text = text.replacingOccurrences(of: from, with: to)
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
        case today, tomorrow, nextWeek
        /// A day of the week as `Calendar` numbers them (1 is Sunday); `next` is "next friday".
        case weekday(Int, next: Bool)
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
        var index = 0
        while index < words.count {
            let word = words[index]
            index += 1
            if fillers.contains(word) { continue }
            if word == "next" { nextIsPending = true; continue }
            if word == "today" { day = .today; continue }
            if word == "tomorrow" || word == "tmrw" || word == "tmr" { day = .tomorrow; continue }
            if word == "tonight" { if day == nil { day = .today }; part = .tonight; continue }
            if word == "night" { part = .tonight; continue }
            if word == "week", nextIsPending { day = .nextWeek; nextIsPending = false; continue }
            if word == "weekend" { day = .weekday(7, next: nextIsPending); nextIsPending = false; continue }
            if let weekday = weekdays[word] { day = .weekday(weekday, next: nextIsPending); nextIsPending = false; continue }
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
        guard !nextIsPending, day != nil || part != nil || time != nil else { return nil }

        let hourMinute = resolvedClock(time, part: part, hasDay: day != nil)
        guard let hourMinute else { return nil }
        let start = calendar.startOfDay(for: now)
        let base: Date?
        let roll: Roll
        switch day {
        case .tomorrow?:
            base = calendar.date(byAdding: .day, value: 1, to: start)
            roll = .none
        case .nextWeek?:
            base = daysAhead(untilWeekday: 2, from: now, calendar: calendar, strictlyAfterToday: true)
                .flatMap { calendar.date(byAdding: .day, value: $0, to: start) }
            roll = .none
        case let .weekday(weekday, next)?:
            let ahead = next
                ? daysAheadToNextWeek(weekday: weekday, from: now, calendar: calendar)
                : daysAhead(untilWeekday: weekday, from: now, calendar: calendar, strictlyAfterToday: false)
            base = ahead.flatMap { calendar.date(byAdding: .day, value: $0, to: start) }
            roll = next ? .none : .week
        case .today?:
            base = start
            roll = .none
        case nil:
            base = start
            roll = .day
        }
        guard let base,
              let date = calendar.date(bySettingHour: hourMinute.hour, minute: hourMinute.minute, second: 0, of: base)
        else { return nil }
        return Candidate(date: date, roll: roll)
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

    private static let datePattern = try! NSRegularExpression(pattern: #"\b(19|20)\d{2}\b"#)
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
        let hasYear = datePattern.firstMatch(in: rest, range: range) != nil
        return settle(Candidate(date: date, roll: hasYear ? .none : .year), now: now, calendar: calendar)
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
