// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import Foundation
import Testing
@testable import VitruvianSpeakerCore

// "Written for listening" (`announcement_style: listening`): a model says the
// whole reply again for the ear, and the rewrite is only spoken when it kept
// every fact and added none. Nothing here reaches the network: every model is
// a fake.

/// A model that answers, fails or stalls, and records what it was asked.
private final class ListeningModel: StyleRewriting, @unchecked Sendable {
    enum Behaviour { case answer(String), fail, stall }
    private let lock = NSLock()
    private let behaviour: Behaviour
    private var _calls: [(text: String, instructions: String, maxOutputTokens: Int?)] = []
    var calls: [(text: String, instructions: String, maxOutputTokens: Int?)] { lock.withLock { _calls } }
    private var _gaveUp = false
    /// A stalled call was cancelled: the stylist gave up on it.
    var gaveUp: Bool { lock.withLock { _gaveUp } }

    init(_ behaviour: Behaviour) { self.behaviour = behaviour }

    func rewrite(_ text: String, instructions: String, apiKey: String?) async throws -> String {
        try await rewrite(text, instructions: instructions, apiKey: apiKey, maxOutputTokens: nil)
    }

    func rewrite(_ text: String, instructions: String, apiKey: String?, maxOutputTokens: Int?) async throws -> String {
        lock.withLock { _calls.append((text, instructions, maxOutputTokens)) }
        switch behaviour {
        case .answer(let out): return out
        case .fail: throw StyleRewriteError.unavailable("no model")
        case .stall:
            // Stalls until cancelled; a stylist that never gives up hangs
            // here, and the test target's own timeout fails it.
            do { try await Task.sleep(for: .seconds(3600)) } catch {
                lock.withLock { _gaveUp = true }
                throw error
            }
            return "too late"
        }
    }
}

private final class LogLines: @unchecked Sendable {
    private let lock = NSLock()
    private var items: [String] = []
    func add(_ s: String) { lock.withLock { items.append(s) } }
    var all: [String] { lock.withLock { items } }
}

private func listening(model: StyleModel = .apple, length: SpeechLength = .full) -> SpeakerConfig {
    var c = SpeakerConfig()
    c.announcementStyle = .listening
    c.styleModel = model
    c.speechLength = length
    return c
}

/// A real shape of reply: a table, PR numbers, a path, a duration.
private let tableReply = """
    Both PRs are open and green.

    | PR | Change | Before | After |
    |---|---|---|---|
    | #6277 | Cache the crate hub | 51.4s | 12.9s |
    | #6281 | Share test helpers | 197 s | 140 s |

    The change is in `apps/desktop/vitruvian-speaker/Sources/VitruvianSpeakerCore/AnnouncementStylist.swift`.
    ```swift
    let x = 1
    ```
    Next: James approves PR #6277.
    """

private let faithfulRewrite = """
    Both pull requests are open and green. PR 6277 caches the crate hub: it went from about 51 seconds \
    to about 13 seconds. PR 6281 shares test helpers: it went from 197 seconds to 140 seconds. The change \
    is in the AnnouncementStylist file. Next, James approves PR 6277.
    """

private func stylist(apple: StyleRewriting, gemini: StyleRewriting = ListeningModel(.fail),
                     key: String? = nil, timeout: Double = 4, listeningTimeout: Double = 4,
                     log: LogLines = LogLines()) -> AnnouncementStylist {
    AnnouncementStylist(
        gemini: gemini, apple: apple, geminiKey: { key }, timeout: timeout,
        listeningTimeouts: .init(gemini: listeningTimeout, apple: listeningTimeout), log: { log.add($0) })
}

// MARK: - The setting

@Suite struct ListeningStyleSettingTests {
    @Test func itIsAChoiceRightAfterAsWritten() {
        #expect(AnnouncementStyle.listening.rawValue == "listening")
        #expect(AnnouncementStyle.listening.label == "Written for listening")
        let values = SettingsCatalog.announcementStyleChoices.map(\.value)
        #expect(values.prefix(2) == ["verbatim", "listening"])
    }

    @Test func itRoundTripsAndAnOlderNameStillReadsAsWritten() throws {
        var c = SpeakerConfig()
        c.effectiveAnnouncementStyle = .listening
        let data = try JSONEncoder().encode(c)
        let json = try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(json["announcement_style"] as? String == "listening")
        #expect(try JSONDecoder().decode(SpeakerConfig.self, from: data).effectiveAnnouncementStyle == .listening)
    }

    @Test func itRewritesButNeverSummarises() {
        let c = listening()
        #expect(AnnouncementStylist.rewrites(c))
        #expect(!AnnouncementStylist.summarises(c))
        #expect(SettingsCatalog.Key.styleModel.shown(config: {
            var shown = c
            shown.announceClaudeCode = true
            return shown
        }()) == SettingsCatalog.Key.announcementStyle.shown(config: {
            var shown = c
            shown.announceClaudeCode = true
            return shown
        }()), "the model picker shows for it, as for every rewriting style")
    }

    @Test func itsInstructionKeepsEveryFactRatherThanSummarising() throws {
        let text = try #require(AnnouncementStylist.instructions(for: listening()))
        #expect(!text.contains("one or two short sentences"), "it must not ask for a summary")
        #expect(text.contains("Keep every fact"))
        #expect(text.localizedCaseInsensitiveContains("table"))
        #expect(text.contains("PR 6277"))
    }

    /// Flagged clip 2030 (2026-12-17): with only a table rule, Gemini said a
    /// six-item bullet list as six copies of one sentence ("The Mac job the
    /// Mac build is waiting to start. The Mac job Atrium is waiting to
    /// start. ..."). A list has its own rule, and the table rule stays.
    @Test func itsInstructionSaysAShortListAsOneSentenceNotOneTemplatePerItem() throws {
        let text = try #require(AnnouncementStylist.instructions(for: listening()))
        #expect(text.contains("A bulleted or numbered list is not a table."))
        #expect(text.contains("""
            "Six Mac jobs are still waiting to start: the Mac build, Atrium, the Courier app, mac-tools, Wand and Code."
            """), "a worked example of the joined sentence")
        #expect(text.contains("Never repeat the lead-in or one sentence pattern for each item"))
        #expect(text.contains("never add a count of the items that the message does not give"))
        #expect(text.contains("When items are long or each holds several facts, give each its own short sentence"))
        #expect(text.contains("Say a table row by row, one sentence per row"), "tables still read row by row")
    }
}

// MARK: - The stylist

@Suite struct ListeningStylistTests {
    @Test func aFaithfulRewriteIsSpokenCleaned() async throws {
        let apple = ListeningModel(.answer(faithfulRewrite))
        let out = await stylist(apple: apple).style(tableReply, config: listening())
        #expect(out == GoogleHomeClient.cleanForSpeech(faithfulRewrite, length: .full))
        let call = try #require(apple.calls.first)
        #expect(call.instructions == AnnouncementStylist.instructions(for: listening()))
    }

    @Test func theModelSeesTheTableRowsButNotTheCode() async throws {
        let apple = ListeningModel(.answer(faithfulRewrite))
        _ = await stylist(apple: apple).style(tableReply, config: listening())
        let input = try #require(apple.calls.first?.text)
        #expect(input.contains("| #6277 | Cache the crate hub | 51.4s | 12.9s |\n| #6281"), "one row per line")
        #expect(!input.contains("let x = 1"))
        #expect(!input.contains("```"))
    }

    @Test func itAsksForRoomForTheWholeReply() async throws {
        let apple = ListeningModel(.answer(faithfulRewrite))
        _ = await stylist(apple: apple).style(tableReply, config: listening())
        let tokens = try #require(apple.calls.first?.maxOutputTokens)
        #expect(tokens >= 1024)
    }

    @Test func aRewriteThatDropsAPRNumberIsNotSpoken() async {
        let log = LogLines()
        let dropped = faithfulRewrite.replacingOccurrences(of: "PR 6281 shares", with: "Another one shares")
        let out = await stylist(apple: ListeningModel(.answer(dropped)), log: log).style(tableReply, config: listening())
        #expect(out == GoogleHomeClient.cleanForSpeech(tableReply, length: .full), "as written instead")
        #expect(log.all.contains { $0.contains("dropped") })
    }

    @Test func aRewriteThatInventsANumberIsNotSpoken() async {
        let invented = faithfulRewrite + " That saves 25 minutes a day."
        let out = await stylist(apple: ListeningModel(.answer(invented))).style(tableReply, config: listening())
        #expect(out == GoogleHomeClient.cleanForSpeech(tableReply, length: .full))
    }

    @Test func aRewriteThatFlipsAnOutcomeIsNotSpoken() async {
        let reply = "The build failed on #6290, so nothing was merged. I'll retry it after lunch with Greg."
            + " It needs your approval first, and the queue is paused until then for everyone."
        let flipped = "The build passed on PR 6290, so it was merged. I'll retry it after lunch with Greg."
            + " It needs your approval first, and the queue is paused until then for everyone."
        let out = await stylist(apple: ListeningModel(.answer(flipped))).style(reply, config: listening())
        #expect(out == GoogleHomeClient.cleanForSpeech(reply, length: .full))
    }

    @Test func geminiIsTriedFirstWhenChosenAndAppleWhenItFailsTheCheck() async {
        let gemini = ListeningModel(.answer("Something else entirely about 99 bottles."))
        let apple = ListeningModel(.answer(faithfulRewrite))
        let out = await stylist(apple: apple, gemini: gemini, key: "k")
            .style(tableReply, config: listening(model: .gemini))
        #expect(gemini.calls.count == 1)
        #expect(out == GoogleHomeClient.cleanForSpeech(faithfulRewrite, length: .full))
    }

    /// No wall-clock bound (a busy CI runner took 17 s, and #5749 learned
    /// the same): the stalled call must be cancelled, or this hangs and the
    /// target's own timeout fails it.
    @Test func aModelThatStallsIsGivenUpOnAtTheListeningLimit() async {
        let gemini = ListeningModel(.stall), apple = ListeningModel(.stall)
        let out = await stylist(apple: apple, gemini: gemini, key: "k", listeningTimeout: 0.2)
            .style(tableReply, config: listening(model: .gemini))
        #expect(out == GoogleHomeClient.cleanForSpeech(tableReply, length: .full))
        #expect(gemini.calls.count == 1 && gemini.gaveUp, "Gemini was asked, then given up on")
        #expect(apple.calls.count == 1 && apple.gaveUp, "Apple was asked, then given up on")
    }

    @Test func noModelReadsTheReplyAsWritten() async {
        let out = await stylist(apple: ListeningModel(.fail)).style(tableReply, config: listening())
        #expect(out == GoogleHomeClient.cleanForSpeech(tableReply, length: .full))
    }

    @Test func aShortPlainReplyAsksNoModel() async {
        let apple = ListeningModel(.answer("Anything."))
        let out = await stylist(apple: apple).style("Done. The tests pass.", config: listening())
        #expect(apple.calls.isEmpty)
        #expect(out == "Done. The tests pass.")
    }

    @Test func theInputIsCappedForTheSpeechLength() async throws {
        let long = (1...400).map { "Line \($0) says something plain." }.joined(separator: "\n")
        let apple = ListeningModel(.answer("x"))
        _ = await stylist(apple: apple).style(long, config: listening(length: .summary))
        let input = try #require(apple.calls.first?.text)
        #expect(input.count <= 2 * SpeechLength.summary.maxCharacters)
        #expect(input.hasSuffix("."), "cut at a line, never mid-word")
    }

    @Test func theTimeLimitCoversListening() {
        var c = SpeakerConfig()
        c.speakHome = true
        let none = AIVoiceStore(root: FileManager.default.temporaryDirectory.appendingPathComponent("no-voices-\(UUID().uuidString)"))
        let base = VitruvianSpeakerCommandLine.announceTimeout(tableReply, config: c, restyle: true, aiVoices: none)
        c.effectiveAnnouncementStyle = .listening
        let styled = VitruvianSpeakerCommandLine.announceTimeout(tableReply, config: c, restyle: true, aiVoices: none)
        #expect(styled >= base + AnnouncementStylist.worstCaseSeconds(for: c))
        #expect(AnnouncementStylist.worstCaseSeconds(for: c) > AnnouncementStylist.worstCaseSeconds)
    }
}

// MARK: - The fidelity check

@Suite struct ListeningFidelityTests {
    private func check(_ original: String, _ rewrite: String) -> ListeningFidelity.Report {
        ListeningFidelity.check(original: original, rewrite: rewrite)
    }

    @Test func aFaithfulTableRewritePasses() {
        let r = check(tableReply, faithfulRewrite)
        #expect(r.passes, "dropped \(r.dropped), invented \(r.invented)")
    }

    @Test func aPRNumberMustBeKeptExactly() {
        #expect(check("I opened PR #6306.", "I opened PR 6306.").passes)
        #expect(check("I opened PR #6306.", "I opened PR 6036.").dropped == ["6306"])
        #expect(check("I opened PR #6306.", "I opened PR 6036.").invented == ["6036"])
    }

    @Test func aMeasurementMayBeRoundedButACountMayNot() {
        #expect(check("It took 51.4s.", "It took about 51 seconds.").passes)
        #expect(check("It took 197 s.", "It took about 200 seconds.").passes)
        #expect(check("Peak memory was 2.53 GB.", "Peak memory was about 2.5 gigabytes.").passes)
        #expect(!check("All 20 CI checks passed.", "All 25 CI checks passed.").passes)
        #expect(!check("It took 51.4s.", "It took about 80 seconds.").passes)
    }

    @Test func numbersInWordsCount() {
        #expect(check("Three PRs landed.", "3 PRs landed.").passes)
        #expect(check("All 6 plugins are on 0.1.5.", "All six plugins are on 0.1.5.").passes)
        #expect(check("All 6 plugins are on 0.1.5.", "All twenty-one plugins are on 0.1.5.").invented == ["twenty-one"])
    }

    @Test func aVersionMustBeExact() {
        #expect(check("Speaker 1.51.3 is out.", "Speaker 1.51.3 is out.").passes)
        #expect(check("Speaker 1.51.3 is out.", "Speaker 1.51 is out.").dropped == ["1.51.3"])
    }

    @Test func aDroppedOrInventedNameIsCaught() {
        #expect(check("I sent the reply to Greg and Louis.", "I sent the reply to Greg.").dropped == ["Louis"])
        #expect(check("I sent the reply to Greg.", "I sent the reply to Greg and Kubernetes.").invented == ["Kubernetes"])
    }

    @Test func aPathIsKeptByItsMeaningfulPart() {
        let original = "The fix is in `Sources/VitruvianSpeakerCore/SpeakableNames.swift`."
        #expect(check(original, "The fix is in the SpeakableNames file.").passes)
        #expect(check(original, "The fix is in the speakable names file.").passes)
        #expect(!check(original, "The fix is in a file.").passes)
    }

    @Test func anEmailIsKeptByWhoseItIs() {
        #expect(check("Sent to greg@example.com.", "Sent to Greg's address.").passes)
        #expect(!check("Sent to greg@example.com.", "Sent to the address.").passes)
    }

    @Test func aDateMaySayItsMonth() {
        #expect(check("It ships on 2026-12-09.", "It ships on December 9.").passes)
        #expect(!check("It ships on 2026-12-09.", "It ships on December 19.").passes)
    }

    @Test func anOutcomeMustNotFlip() {
        #expect(check("The build failed.", "The build did not pass.").passes == false, "failed must be said")
        #expect(check("The build failed.", "The build passed.").dropped.contains("failed"))
        #expect(check("The build failed.", "The build passed.").invented.contains("passed"))
        #expect(check("It was not merged.", "It was merged.").dropped.contains("not"))
    }

    @Test func aCommitAndACaseNumberAreKept() {
        #expect(check("Landed as 111b1b28.", "Landed as 111b1b28.").passes)
        #expect(!check("Landed as 111b1b28.", "Landed.").passes)
        #expect(check("It is case 2026-GBL-48449.", "It is case 2026 GBL 48449.").passes)
    }

    // False alarms seen on James's replies (the style lab, 2026-12-09): each
    // made a faithful Gemini rewrite read as written.
    @Test func aDateMaySwapItsOrderOrSpellItsMonthOut() {
        #expect(check("D&B's deadline is 21 December.", "D and B's deadline is December 21st.").passes)
        #expect(check("Due Dec 18, then Dec 21.", "It is due December 18th, then December 21st.").passes)
        #expect(!check("Due Dec 18.", "It is due December 21st.").passes)
    }

    @Test func aShortcutKeyMaySayItsName() {
        #expect(check("Press Shift + Cmd + A to open it.", "Press Shift plus Command plus A to open it.").passes)
    }

    @Test func aTablesColumnLabelsAreNotFacts() {
        let table = "| Optimization | Measured Improvement |\n|---|---|\n| Crate hub | -39% compile steps |"
        #expect(check(table, "The crate hub change cut compile steps by 39 percent.").passes)
        let flat = "| Optimization | Measured Improvement | |---|---| | Crate hub | -39% compile steps |"
        #expect(check(flat, "The crate hub change cut compile steps by 39 percent.").passes)
    }

    @Test func anAddressWrittenOutIsTheSameAddress() {
        #expect(check("All three units (192.168.86.1, .26, and .27) are on port 6.",
                      "All three units, at 192.168.86.1, 192.168.86.26 and 192.168.86.27, are on port 6.").passes)
        #expect(!check("The router is 192.168.86.1.", "The router is 192.168.86.99.").passes)
    }

    @Test func aTimeIsKept() {
        #expect(check("Checked at 10:11 PM: no new replies.", "Checked at 10:11 PM. No new replies.").passes)
        #expect(!check("Checked at 10:11 PM: no new replies.", "Checked tonight. No new replies.").passes)
    }

    // Number words, fractions and outcomes around the false alarms reported
    // on Apple's on-device rewrites (the style lab, 2026-12-10).
    @Test func aNumberInWordsIsTheSameNumber() {
        #expect(check("It took 949 seconds.", "It took nine hundred forty-nine seconds.").passes)
    }

    // Reading "PR nine four nine" as 949, or "two three-hour runs" as 2 and
    // 3, was tried and dropped (2026-12-10): every rule for number words side
    // by side let some changed fact through. These pin that none slips in.
    @Test func aNumberReadOutDigitByDigitIsDeliberatelyNotJoined() {
        #expect(!check("PR #949 is open.", "PR nine four nine is open.").passes)
        #expect(!check("PR nine four nine is open.", "PR 949 is open.").passes)
        #expect(!check("PR two three tests passed.", "PR 23 tests passed.").passes)
        #expect(!check("PR two three failed.", "PR 23 failed.").passes)
        #expect(!check("The issue two three.", "The issue 23.").passes)
        #expect(!check("Count #two three.", "Count #23.").passes)
    }

    @Test func andJoinsNumberWordsAsOnMain() {
        #expect(check("It is three hundred and five lines.", "It is 305 lines.").passes)
        // A known false rejection, kept on purpose: "two and three" reads as
        // five. Splitting it let "two and one" lose its "one" (2026-12-10).
        #expect(!check("PRs two and three landed.", "PRs 2 and 3 landed.").passes)
    }

    @Test func aFractionMaySayItsSlashAsOf() {
        #expect(check("CI is 19/19 checks.", "CI is 19 of 19 checks.").passes)
        #expect(check("CI is 19/20 checks.", "CI is 19 of 20 checks.").passes)
        #expect(check("CI is 19/19 checks.", "CI is all 19 checks.").passes)
        // A bare whole count does not say they passed (a hung or skipped
        // check hides in it): "passed" must come from the reply.
        #expect(check("CI is 19/19 checks.", "All 19 checks passed.").invented == ["passed"])
    }

    // What the rules above must still catch.
    @Test func aNumberRunsMustStillBeExact() {
        #expect(check("PR #949 is open.", "PR nine four eight is open.").dropped == ["949"])
        #expect(!check("PR six three two one fixed it.", "It fixed it.").passes)
        #expect(!check("PRs 2 and 3 landed.", "PRs two and four landed.").passes)
        #expect(!check("All 17 checks passed.", "All twenty checks passed.").passes, "a count is not rounded")
    }

    @Test func aFractionMustStillBeSaidAsItWas() {
        #expect(check("CI: 19/20 checks.", "CI passed all 20 checks.").dropped == ["19"])
        #expect(check("CI: 19/20 checks.", "CI passed 19 of 20 checks.").invented == ["passed"])
        #expect(check("Bazel: 17 of 17 tests.", "Bazel passed all 17 tests.").invented == ["passed"],
                "a whole count does not say they passed")
        #expect(check("Shards: 19/19 tests skipped.", "All 19 tests passed.").invented == ["passed"])
        #expect(check("Uploaded 19/19 files.", "All 19 files passed.").invented == ["passed"])
        #expect(check("19/19 tests, but the deploy failed.", "All 19 tests passed, and the deploy passed.").dropped == ["failed"])
        #expect(check("CI: 19/19 checks.", "CI passed all 20 checks.").invented.contains("20"))
        #expect(!check("CI: 19/19 checks.", "CI passed about 20 checks.").passes, "a count is not rounded")
    }

    // Found in review: "all passed" would hide a skipped or hung check, so
    // a whole count never licenses "passed".
    @Test func aWholeFractionDoesNotSayTheyPassed() {
        let allPassed = "All 19 checks passed."
        #expect(check("19/19 checks; one skipped.", allPassed).invented == ["passed"])
        #expect(check("19/19 checks. Some were skipped.", allPassed).invented == ["passed"])
        #expect(check("19/19 skipped checks.", allPassed).invented == ["passed"])
        for hedge in ["aborted", "ignored", "quarantined", "excluded", "incomplete", "unfinished", "in progress",
                      "hung", "stalled", "errored", "unverified", "deferred", "waived", "untested", "unrun", "stale",
                      "lost", "omitted", "unchecked", "dropped", "open", "unstable", "unreachable"] {
            #expect(check("19/19 checks, one \(hedge).", allPassed).invented == ["passed"], "\(hedge)")
        }
        #expect(check("19/19 checks and 19/20 tests.", "All 19 checks and all 20 tests passed.").invented
            .contains("passed"), "a partial fraction anywhere")
        #expect(check("19/19 checks and nineteen of twenty tests.", "All 19 checks and all 20 tests passed.").invented
            .contains("passed"))
        #expect(check("00/00 checks.", "All 0 checks passed.").invented == ["passed"])
    }

    @Test func aHyphenatedNumberBeforeAUnitStaysOneNumber() {
        #expect(check("Use a twenty-four-hour window.", "Use a 24-hour window.").passes)
        #expect(check("It is a twenty-one-day trial.", "It is a 21-day trial.").passes)
        #expect(check("A sixty-three-minute build.", "A 63-minute build.").passes)
    }

    @Test func numberWordsSideBySideAreDeliberatelyNotRegrouped() {
        #expect(!check("We booked two one-hour sessions.", "We booked 2-hour sessions.").passes)
        #expect(!check("It took two three-hour runs.", "It took 3 runs of 2 hours.").passes)
        #expect(!check("PR nine four nine is open.", "PR 4 9 is open.").passes)
        #expect(!check("We booked two one hour sessions.", "We booked 2 hour sessions.").passes)
        #expect(!check("Twenty ten was the year.", "20 and 10 was the year.").passes)
        #expect(!check("It is one two-minute slot.", "It is a 2-minute slot.").passes)

        #expect(!check("PR nine-four-nine is open.", "PR 949 is open.").passes)
        #expect(!check("It took two three hour runs.", "It took 23 hour runs.").passes)
        #expect(!check("The top five ten minute jobs.", "The top 510 minute jobs.").passes)
        #expect(!check("I opened PR six three three nine.", "I opened PR 6277.").passes)
        // Found in review.
        #expect(!check("PR two three-hour runs.", "PR 23-hour runs.").passes)
        #expect(!check("The issue one two-minute fix.", "The issue 12-minute fix.").passes)
        #expect(!check("PR one two-minute deploy.", "PR 12-minute deploy.").passes)
        #expect(!check("PRs two three landed.", "PRs 23 landed.").passes)
        #expect(!check("The number two three runs.", "The number 23 runs.").passes)
        #expect(!check("I opened number six three three nine.", "I opened PR 6339.").passes)
        #expect(!check("PR sixty-three twenty-one is open.", "PR 6321 is open.").passes)
    }

    @Test func aReplyThatSaysTheyPassedMaySayAllOfThemPassed() {
        #expect(check("19/19 checks passed.", "All 19 checks passed.").passes)
        #expect(check("It passed 19/19.", "It passed all 19 checks.").passes)
    }

    @Test func erroredIsAFailure() {
        #expect(check("The job errored.", "The job finished.").dropped == ["errored"])
        #expect(check("The job errored.", "The job errored.").passes)
    }

    @Test func aCountBeforeAHyphenatedWordIsNotPartOfALongerNumber() {
        #expect(!check("It took two three-hour runs.", "It took 23-hour runs.").passes)
        #expect(!check("It took two three-hour runs.", "It took twenty-three hour runs.").passes)
        #expect(!check("The top five ten-minute jobs.", "The top 510-minute jobs.").passes)
        #expect(!check("Twenty ten-minute tests ran.", "2010-minute tests ran.").passes)
        #expect(!check("PR #949 fixed it.", "PR nine-four-nine fixed it.").passes)
    }

    @Test func anOutcomeQuotedButNeverSaidIsStillMadeUp() {
        // A quote in the rewrite is the rewrite's words unless the reply has
        // them: the model only ever sees the reply, so a quoted "merged" it
        // never used is not a quotation.
        #expect(check("I read Greg's reply.", "Greg replied \"merged\".").invented == ["merged"])
        #expect(check("Greg wrote \"it merged\" this morning.", "Greg wrote \"it merged\" this morning.").passes)
    }

    /// Flagged clip 2030's reply, as the model sees it.
    private static let macJobsReply = AnnouncementStylist.listeningInput("""
        No, it hasn't merged yet. #6736 is first in the merge queue, nothing has failed, and it's waiting for Mac build machines.

        The queue's test run started at 17:20 UTC (9:20 AM Pacific). Every Linux job in it has passed. Six Mac jobs are still waiting to start:

        - the Mac build
        - Atrium
        - the Courier app
        - mac-tools
        - Wand
        - Code

        One more Mac job, the Courier engine, is running now. Other PRs' queue runs are also waiting behind the same small pool of Mac machines, so this is a backlog. It isn't a fault in #6736.

        The watcher is still running. I'll come back when it lands, or straight away if a job fails.
        """, length: .full)

    private static let macJobsJoined = """
        No, it has not merged yet. PR 6736 is first in the merge queue, nothing has failed, and it is waiting \
        for Mac build machines. The queue's test run started at 17:20 UTC, which is 9:20 AM Pacific. Every \
        Linux job in it has passed. Six Mac jobs are still waiting to start: the Mac build, Atrium, the Courier \
        app, mac-tools, Wand and Code. One more Mac job, the Courier engine, is running now. Other PRs' queue \
        runs are also waiting behind the same small pool of Mac machines, so this is a backlog. It is not a \
        fault in PR 6736. The watcher is still running. I will come back when it lands, or straight away if a \
        job fails.
        """

    @Test func aShortListSaidAsOneSentenceKeepsItsFacts() {
        let report = check(Self.macJobsReply, Self.macJobsJoined)
        #expect(report.passes, "dropped \(report.dropped), invented \(report.invented)")
    }

    /// Joined into one sentence, a one-word item is easy to lose without
    /// trace, so each one is a name the rewrite must say.
    @Test func aShortListItemLeftOutIsCaught() {
        let leftOut: [(item: String, said: String, instead: String)] = [
            ("Wand", "mac-tools, Wand and Code", "mac-tools and Code"),
            ("Atrium", "the Mac build, Atrium, the Courier", "the Mac build, the Courier"),
            ("Code", "Wand and Code.", "and Wand."),
            ("mac-tools", "app, mac-tools, Wand", "app, Wand"),
        ]
        for (item, said, instead) in leftOut {
            let report = check(Self.macJobsReply, Self.macJobsJoined.replacingOccurrences(of: said, with: instead))
            #expect(report.dropped.contains(item), "\(item): dropped \(report.dropped)")
        }
    }

    @Test func aNumberedListsPlacesAreNotFacts() {
        let reply = "To find it:\n1. Sign in to Stripe.\n2. Open the CP 575 letter.\n3. Copy the number.\n"
        #expect(check(reply, "To find it: first, sign in to Stripe. Second, open the CP 575 letter. Third, copy the number.").passes)
        #expect(check(reply, "To find it: step 1, sign in to Stripe. Step 2, open the CP 575 letter. Step 3, copy the number.").passes)
        #expect(check(reply, "To find it: sign in to Stripe, then open the CP 575 letter and copy the number.").passes)
        #expect(check(reply, "To find it: sign in to Stripe, then open the CP letter and copy the number.").dropped == ["575"],
                "a number inside an item is still a fact")
        #expect(!check(reply, "To find it: sign in to Stripe, open the CP 575 letter and copy the number. It takes 2 hours.").passes,
                "a place explains a bare step number, not a measurement")
    }

    /// Scout's probes on #6817: a short item is a step or a sentence as often
    /// as a name, and a rewrite that says it in its own words keeps it.
    @Test func aShortItemSaidInOtherWordsIsKept() {
        let steps = "Then:\n1. Open the Settings app\n2. Restart the Mac\n"
        #expect(check(steps, "Then open Settings, and restart your Mac.").passes)
        #expect(check(steps, "Then open Settings.").dropped == ["Restart"], "a step left out is still caught")
        #expect(check("Results:\n- Every Linux job passed\n", "Results: all the Linux jobs passed.").passes)
        // Scout's second pass: an item that starts with a count or an outcome.
        #expect(check("CI:\n- Nothing failed\n- Two jobs wait\n", "CI: no jobs failed, and 2 jobs wait.").passes)
    }

    @Test func aStarBulletIsAListToo() {
        let reply = "Waiting:\n* Atrium\n* Wand\n"
        #expect(check(reply, "Waiting: Atrium and Wand.").passes)
        #expect(check(reply, "Waiting: Atrium.").dropped == ["Wand"])
    }

    @Test func aLongListItemIsNotItselfAName() {
        // A sentence-long item is said in the rewrite's own words; only its
        // names and numbers are facts, as in any sentence.
        let reply = "Done so far:\n- Polish fixes for the Save panel are in\n- Tests now cover the retry path\n"
        #expect(check(reply, "Done so far: the Save panel has polish fixes, and the retry path has tests.").passes)
    }

    @Test func aListItemHoldingACodeNameIsCheckedByIt() {
        // Seen in the style lab with an earlier draft: "mlx-audio Qwen3-TTS
        // models" with its code name taken out was looked for as "mlx-audio
        // models", which no rewrite says.
        let reply = "Sources:\n- [mlx-audio Qwen3-TTS models](https://example.com/models)\n- [Qwen3-TTS (GitHub)](https://example.com/repo)\n"
        let report = check(reply, "Sources: the mlx-audio Qwen3-TTS models page, and Qwen3-TTS on GitHub.")
        #expect(report.passes, "dropped \(report.dropped)")
    }
}

