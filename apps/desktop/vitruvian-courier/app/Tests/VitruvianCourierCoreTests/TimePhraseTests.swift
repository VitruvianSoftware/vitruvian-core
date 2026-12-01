// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// Times typed in words: "tomorrow at 9", "monday morning", "in 2 hours", "next friday 5pm". Every phrase is read from
/// a fixed moment (Tuesday 1 December 2026, 14:30, in Los Angeles), so the answers don't depend on the day the test runs.
final class TimePhraseTests: XCTestCase {
    private var calendar: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "America/Los_Angeles")!
        calendar.locale = Locale(identifier: "en_US")
        return calendar
    }

    private func date(_ year: Int, _ month: Int, _ day: Int, _ hour: Int = 0, _ minute: Int = 0) -> Date {
        calendar.date(from: DateComponents(year: year, month: month, day: day, hour: hour, minute: minute))!
    }

    /// Tuesday 1 December 2026, 14:30.
    private var now: Date { date(2026, 12, 1, 14, 30) }

    /// What `text` means from `now`; the second reader (`NSDataDetector`) answers nothing unless a test gives one.
    private func read(_ text: String, now: Date? = nil, detect: @escaping (String) -> Date? = { _ in nil }) -> Date? {
        TimePhrase.resolve(text, now: now ?? self.now, calendar: calendar, detect: detect)
    }

    func testTheFixedMomentIsATuesday() {
        XCTAssertEqual(calendar.component(.weekday, from: now), 3, "the tests below say Tuesday")
    }

    // MARK: Days and clock times

    func testTomorrowAtAClockTime() {
        XCTAssertEqual(read("tomorrow at 9"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("tomorrow 9am"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("Tomorrow at 9 AM"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("tomorrow at 9:30 pm"), date(2026, 12, 2, 21, 30))
        XCTAssertEqual(read("tomorrow at 17:45"), date(2026, 12, 2, 17, 45))
        XCTAssertEqual(read("9pm tomorrow"), date(2026, 12, 2, 21), "the words may come in either order")
        XCTAssertEqual(read("tomorrow @ 8 a.m."), date(2026, 12, 2, 8))
    }

    func testAnHourSaidAloneIsTheAfternoonUpToSixAndTheMorningFromSeven() {
        XCTAssertEqual(read("tomorrow at 5"), date(2026, 12, 2, 17))
        XCTAssertEqual(read("tomorrow at 6"), date(2026, 12, 2, 18))
        XCTAssertEqual(read("tomorrow at 7"), date(2026, 12, 2, 7))
        XCTAssertEqual(read("tomorrow at 11"), date(2026, 12, 2, 11))
        XCTAssertEqual(read("tomorrow at 12"), date(2026, 12, 2, 12))
    }

    func testADayAloneIsNineInTheMorning() {
        XCTAssertEqual(read("tomorrow"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("friday"), date(2026, 12, 4, 9))
        XCTAssertEqual(read("fri"), date(2026, 12, 4, 9))
    }

    func testPartsOfTheDay() {
        XCTAssertEqual(read("tomorrow morning"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("tomorrow afternoon"), date(2026, 12, 2, 13))
        XCTAssertEqual(read("tomorrow evening"), date(2026, 12, 2, 18))
        XCTAssertEqual(read("tomorrow night"), date(2026, 12, 2, 20))
        XCTAssertEqual(read("tonight"), date(2026, 12, 1, 20))
        XCTAssertEqual(read("this evening"), date(2026, 12, 1, 18))
        XCTAssertEqual(read("monday morning"), date(2026, 12, 7, 9))
        XCTAssertEqual(read("friday afternoon"), date(2026, 12, 4, 13))
        // An hour said with a part of the day takes that part's half of the day.
        XCTAssertEqual(read("tonight at 9"), date(2026, 12, 1, 21))
        XCTAssertEqual(read("tomorrow evening at 6"), date(2026, 12, 2, 18))
        XCTAssertEqual(read("tomorrow morning at 8"), date(2026, 12, 2, 8))
    }

    func testNextWeekdayIsTheOneInNextWeek() {
        XCTAssertEqual(read("next friday 5pm"), date(2026, 12, 11, 17), "Tuesday's next Friday is the one after this week")
        XCTAssertEqual(read("next monday"), date(2026, 12, 7, 9))
        XCTAssertEqual(read("this friday"), date(2026, 12, 4, 9))
        // On a Sunday the week that begins tomorrow is next week.
        XCTAssertEqual(read("next monday", now: date(2026, 12, 6, 10)), date(2026, 12, 7, 9))
        XCTAssertEqual(read("next week"), date(2026, 12, 7, 9), "the coming Monday, as the Next Week suggestion has it")
        XCTAssertEqual(read("this weekend"), date(2026, 12, 5, 9))
    }

    func testNoonAndMidnight() {
        XCTAssertEqual(read("tomorrow at noon"), date(2026, 12, 2, 12))
        XCTAssertEqual(read("noon"), date(2026, 12, 2, 12), "today's noon is past")
        XCTAssertEqual(read("midnight"), date(2026, 12, 2, 0))
    }

    // MARK: Offsets

    func testInSoManyMinutesHoursDaysWeeks() {
        XCTAssertEqual(read("in 2 hours"), now.addingTimeInterval(2 * 3600))
        XCTAssertEqual(read("in 30 minutes"), now.addingTimeInterval(30 * 60))
        XCTAssertEqual(read("in 30 min"), now.addingTimeInterval(30 * 60))
        XCTAssertEqual(read("in an hour"), now.addingTimeInterval(3600))
        XCTAssertEqual(read("in half an hour"), now.addingTimeInterval(1800))
        XCTAssertEqual(read("in 1.5 hours"), now.addingTimeInterval(5400))
        XCTAssertEqual(read("in two hours"), now.addingTimeInterval(7200))
        XCTAssertEqual(read("2 hours from now"), now.addingTimeInterval(7200))
        XCTAssertEqual(read("in 3 days"), date(2026, 12, 4, 14, 30), "days keep the time of day")
        XCTAssertEqual(read("in 2 weeks"), date(2026, 12, 15, 14, 30))
        XCTAssertEqual(read("in 2h"), now.addingTimeInterval(7200))
    }

    func testABareLetterUnitNeedsAnIn() {
        XCTAssertNil(read("5 m"))
        XCTAssertNil(read("5 d"))
        XCTAssertEqual(read("5 min"), now.addingTimeInterval(300))
    }

    // MARK: Past times roll forward

    func testOnlyABareTimeOfDayRollsToTomorrow() {
        XCTAssertEqual(read("9am"), date(2026, 12, 2, 9), "9am has gone today: tomorrow's")
        XCTAssertEqual(read("5pm"), date(2026, 12, 1, 17), "5pm is still to come today")
        XCTAssertEqual(read("at 9"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("at 3"), date(2026, 12, 1, 15), "3 is the afternoon: 15:00 is still to come")
        XCTAssertEqual(read("at 2"), date(2026, 12, 2, 14), "14:00 has gone")
        XCTAssertEqual(read("9"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("noon"), date(2026, 12, 2, 12))
        // Anything with a date or a part of the day in it is what it says, even when that has gone.
        XCTAssertEqual(read("afternoon"), date(2026, 12, 1, 13), "this afternoon's 13:00 has gone: it stays gone")
        XCTAssertEqual(read("this morning"), date(2026, 12, 1, 9))
        XCTAssertEqual(read("tuesday"), date(2026, 12, 1, 9), "Tuesday's 9am has gone: not moved to next Tuesday")
        XCTAssertEqual(read("tuesday 5pm"), date(2026, 12, 1, 17), "Tuesday at 5pm is still to come")
        XCTAssertEqual(read("monday"), date(2026, 12, 7, 9))
        XCTAssertEqual(read("today at 9"), date(2026, 12, 1, 9))
        XCTAssertEqual(read("today at 5pm"), date(2026, 12, 1, 17))
    }

    /// "9 o'clock" is a bare time of day, as "9" and "at 3" are: it rolls to tomorrow, and is no time that has passed.
    func testOClockIsABareTimeOfDay() {
        XCTAssertEqual(read("9 o'clock"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("9 o’clock"), date(2026, 12, 2, 9), "a curly apostrophe")
        XCTAssertEqual(read("at 9 oclock"), date(2026, 12, 2, 9))
        XCTAssertEqual(read("9 o'clock"), read("9"))
        XCTAssertEqual(read("3 o'clock"), date(2026, 12, 1, 15), "3 is the afternoon, still to come")
        XCTAssertEqual(read("at 2 o'clock"), date(2026, 12, 2, 14), "14:00 has gone: tomorrow's")
        XCTAssertEqual(read("tomorrow at 9 o'clock"), date(2026, 12, 2, 9))
        guard case .ready = status("9 o'clock") else { return XCTFail("9 o'clock is a time to come, not one that has passed") }
        XCTAssertEqual(TimePhrase.choice(of: "9 o'clock", now: now, calendar: calendar), .typed(date(2026, 12, 2, 9)))
    }

    private func status(_ text: String, now: Date? = nil) -> TimePhrase.Status {
        TimePhrase.status(of: text, now: now ?? self.now, calendar: calendar, locale: Locale(identifier: "en_US"))
    }

    func testATimeThatHasGoneSaysSoAndIsNotConfirmed() {
        let passed = TimePhrase.Status.invalid("That time has passed. Choose a later one.")
        let later = date(2026, 12, 1, 21) // after tonight's 20:00
        XCTAssertEqual(status("yesterday"), passed)
        XCTAssertEqual(status("yesterday at 5pm"), passed)
        XCTAssertEqual(status("last friday"), passed)
        XCTAssertEqual(status("today at 9"), passed)
        XCTAssertEqual(status("tonight", now: later), passed, "tonight after 8pm")
        XCTAssertEqual(status("this evening", now: later), passed)
        XCTAssertEqual(status("tuesday morning"), passed)
        // And Return does nothing: the sheets only act on a typed time.
        for text in ["yesterday", "last friday", "today at 9"] {
            XCTAssertEqual(TimePhrase.choice(of: text, now: now, calendar: calendar), .blocked, text)
        }
        XCTAssertEqual(TimePhrase.choice(of: "tonight", now: later, calendar: calendar), .blocked)
        // Tonight before 8pm is still to come.
        if case .ready = status("tonight") {} else { XCTFail("tonight at 14:30 is still to come") }
    }

    func testYesterdayAndLastWeekdayAreReadAsThePast() {
        XCTAssertEqual(read("yesterday"), date(2026, 11, 30, 9))
        XCTAssertEqual(read("last friday"), date(2026, 11, 27, 9))
        XCTAssertEqual(read("last tuesday"), date(2026, 11, 24, 9), "a week back when today is that day")
        XCTAssertEqual(read("last friday 5pm"), date(2026, 11, 27, 17))
    }

    func testAnImpossibleClockIsNotATimeEvenToTheDetector() {
        for text in ["9:60", "13pm", "0am", "13 pm", "0 am", "25:00", "tomorrow at 9:60", "tomorrow 13pm", "dec 25 at 0am",
                     "monday 12:75"] {
            // The real detector is behind these: it must not be asked, or must not be believed.
            XCTAssertEqual(status(text), .invalid("Couldn’t understand that"), text)
        }
        XCTAssertNil(TimePhrase.resolve("9:60", now: now, calendar: calendar))
        XCTAssertNil(TimePhrase.resolve("13pm", now: now, calendar: calendar))
        XCTAssertNil(TimePhrase.resolve("0am", now: now, calendar: calendar))
        // Edges that are times.
        XCTAssertEqual(read("tomorrow at 12am"), date(2026, 12, 2, 0))
        XCTAssertEqual(read("tomorrow at 12pm"), date(2026, 12, 2, 12))
        XCTAssertEqual(read("tomorrow at 23:59"), date(2026, 12, 2, 23, 59))
        XCTAssertEqual(read("tomorrow at 1:05 am"), date(2026, 12, 2, 1, 5))
    }

    // MARK: Dates written out

    func testWhatTheFirstReaderDoesNotKnowGoesToTheDetector() {
        // A date with no time is nine in the morning, as a day alone is.
        let written = self.date(2026, 12, 25, 12)
        XCTAssertEqual(read("dec 25", detect: { _ in written }), date(2026, 12, 25, 9))
        // A time written with it is kept.
        XCTAssertEqual(read("dec 25 at 3pm", detect: { _ in self.date(2026, 12, 25, 15) }), date(2026, 12, 25, 15))
        // A part of the day is taken out before the detector sees it, and sets the hour.
        var asked: [String] = []
        let evening = read("dec 25 evening", detect: { asked.append($0); return written })
        XCTAssertEqual(asked, ["dec 25"])
        XCTAssertEqual(evening, date(2026, 12, 25, 18))
    }

    func testADatedPhraseIsNeverRolledForwardAYear() {
        let after = date(2026, 12, 26, 10)
        let past = read("dec 25", now: after, detect: { _ in self.date(2026, 12, 25, 12) })
        XCTAssertEqual(past, date(2026, 12, 25, 9), "Dec 25 has gone: it is this year's, in the past")
        XCTAssertEqual(read("dec 25 2025", now: after, detect: { _ in self.date(2025, 12, 25, 12) }),
                       date(2025, 12, 25, 9))
        // So the sheet says it has passed, whichever reader found it.
        XCTAssertEqual(TimePhrase.status(of: "dec 25", now: after, calendar: calendar, detect: { _ in self.date(2026, 12, 25, 12) }),
                       .invalid("That time has passed. Choose a later one."))
    }

    func testTheRealDetectorReadsADateWrittenOut() throws {
        let found = try XCTUnwrap(TimePhrase.resolve("December 25, 2099 at 3:00 PM", now: now, calendar: calendar))
        let parts = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: found)
        XCTAssertEqual([parts.year, parts.month, parts.day, parts.hour, parts.minute], [2099, 12, 25, 15, 0])
    }

    func testTheDetectorMustReadAllOfWhatWasTyped() {
        XCTAssertNil(TimePhrase.detectDate(in: "call mom on December 25, 2099"), "other words are not a time")
        XCTAssertNotNil(TimePhrase.detectDate(in: "on December 25, 2099"), "filler words are fine")
    }

    // MARK: Not a time

    func testWhatIsNotATimeIsNil() {
        for text in ["", "   ", "blah", "next", "tomorrow banana", "25:99", "in 0 hours", "at", "2026", "for the win"] {
            XCTAssertNil(read(text), "“\(text)” is no time")
        }
    }

    // MARK: The preview line

    private func plain(_ text: String) -> String {
        text.replacingOccurrences(of: "\u{202F}", with: " ")
    }

    func testTheStatusSaysWhatWasUnderstood() {
        guard case let .ready(due, text) = TimePhrase.status(of: "tomorrow at 9", now: now, calendar: calendar,
                                                            locale: Locale(identifier: "en_US")) else {
            return XCTFail("a time was typed")
        }
        XCTAssertEqual(due, date(2026, 12, 2, 9))
        XCTAssertTrue(plain(text).hasPrefix("Wed, Dec 2"), text)
        XCTAssertTrue(plain(text).hasSuffix("9:00 AM"), text)
    }

    func testTheStatusSaysCouldntUnderstand() {
        XCTAssertEqual(TimePhrase.status(of: "gibberish", now: now, calendar: calendar), .invalid("Couldn’t understand that"))
        XCTAssertEqual(TimePhrase.status(of: "", now: now, calendar: calendar), .empty)
        XCTAssertEqual(TimePhrase.status(of: "   ", now: now, calendar: calendar), .empty)
    }

    func testTheStatusRefusesATimeTooSoonOrTooFar() {
        XCTAssertEqual(TimePhrase.status(of: "in 0.5 minutes", now: now, calendar: calendar),
                       .invalid("Pick a time at least a minute from now."))
        XCTAssertEqual(TimePhrase.status(of: "in 6000 days", now: now, calendar: calendar),
                       .invalid("Choose a time within 5 years."))
    }

    func testTheYearIsShownWhenItIsNotThisOne() {
        let text = TimePhrase.describe(date(2027, 3, 4, 15), now: now, calendar: calendar, locale: Locale(identifier: "en_US"))
        XCTAssertTrue(plain(text).contains("Thu, Mar 4, 2027"), text)
        XCTAssertTrue(plain(text).hasSuffix("3:00 PM"), text)
        let sameYear = TimePhrase.describe(date(2026, 12, 24, 8, 5), now: now, calendar: calendar,
                                           locale: Locale(identifier: "en_US"))
        XCTAssertTrue(plain(sameYear).hasPrefix("Thu, Dec 24"), sameYear)
        XCTAssertTrue(plain(sameYear).hasSuffix("8:05 AM"), sameYear)
    }

    /// The preview line is written by the locale, with no English joining word in it.
    func testThePreviewFollowsTheLocale() {
        let german = TimePhrase.describe(date(2026, 12, 2, 9), now: now, calendar: calendar, locale: Locale(identifier: "de_DE"))
        XCTAssertTrue(german.contains("09:00"), german)
        XCTAssertTrue(german.contains("Dez"), german)
        XCTAssertFalse(german.contains(" at "), german)
        let french = TimePhrase.describe(date(2026, 12, 2, 9), now: now, calendar: calendar, locale: Locale(identifier: "fr_FR"))
        XCTAssertTrue(french.contains("09:00"), french)
        XCTAssertFalse(french.contains(" at "), french)
    }

    // MARK: What a sheet confirms

    func testWhatTheSheetConfirms() {
        XCTAssertEqual(TimePhrase.choice(of: "", now: now, calendar: calendar), .picker)
        XCTAssertEqual(TimePhrase.choice(of: "tomorrow at 9", now: now, calendar: calendar), .typed(date(2026, 12, 2, 9)))
        XCTAssertEqual(TimePhrase.choice(of: "tomorow", now: now, calendar: calendar), .blocked)
    }

    func testThePlaceholderIsBeepersWording() {
        XCTAssertEqual(TimePhrase.placeholder, "When? (try typing something like “tomorrow at 9”)")
    }
}
