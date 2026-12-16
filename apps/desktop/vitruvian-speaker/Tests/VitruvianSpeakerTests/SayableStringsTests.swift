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

// Found on 2026-12-14 (flagged clips 1530 and 1582): the AI voice met machine
// strings an agent's reply kept as written, and garbled them or babbled. A
// 64-character fingerprint took 13 s and ran into the part's length limit
// every time; REMOTE_SIGNING_KEYSTORE_PASSWORD looped "Remote Remote Lee Lee";
// "apps/embedded/tinkerglass" turned into "Leah God's" after a 6 s gap; the
// timestamp came out "2026 12 1 1". `SayableStrings` says each in a form the
// voice reads right, as the last step before any voice speaks.

@Suite struct SayableStringsTests {
    private func say(_ text: String) -> String { SayableStrings.rewrite(text) }

    /// The text the AI voice was given for flagged clip 1530 (clip.json `text`).
    static let clip1530 = """
        Claude: The release key is created and backed up. I checked both backups, and the release job now has the key. \
        The key is RSA 4096, issued to Vitruvian Software, LLC, valid until 2056. Its fingerprint is \
        d5fca4b136dddfb660a38e2c725d65f7c1770c2930c171dc89c28c2794776674. Bitwarden is saved in deploy env secrets. \
        I proved the backup by pulling a fresh copy and comparing; it matches exactly. USB drive is on the Samsung2TB, \
        in vitruvian remote release key. I opened it with the password, and it shows the same fingerprint. CI has both \
        secrets in the vitruvian remote release environment. Fingerprint PR 6577 is open, its checks are running, and I \
        am watching it. Version 0.1.83 in PR 6574 is on hold so it cannot go out before the fingerprint lands. I will \
        release the hold once PR 6577 merges, and 0.1.83 becomes the first release signed with the new key. Your \
        remaining step is to write the keystore password on paper and keep it with the Samsung drive. It is in \
        Bitwarden under deploy env secrets, vitruvian remote release, REMOTE_SIGNING_KEYSTORE_PASSWORD. If Bitwarden \
        were ever lost, the USB copy is useless without it. After 0.1.83 is out, your phone will ask for the one-time \
        reinstall: uninstall, reinstall from vitruviansoftware.dev, then pair your Mac again. Once Google approves your \
        documents, I will build the ownership-proof APK to register the package.
        """

    /// The text the AI voice was given for flagged clip 1582.
    static let clip1582 = """
        Antigravity, DJI Goggles 3: Good news: origin/main already synced past version 0.4.0, commit b461e9a6, to \
        upstream commit 57ef715e via PR 6521 and PR 6540, cut tinkerglass-v0.3.3, PR 6543, and deployed it live to PR \
        6547. Our conversation's forked workspace was still sitting on an older Dec 14 snapshot, 0.3.1, so once track \
        upstream caught that syncing to version 0.4.0 would actually downgrade origin/main, I aborted without opening a \
        PR and updated your weekly sync automation instead. Here is what is already live on your homelab. Verified \
        directly against version 0.3.3, built 2026-12-14T20:39:20Z: all version 0.4.0 Analog FPV upgrades, including \
        headband antennas, Native 2x scaler, Band x Channel matrix UI, false field-sync fix, and Mod Marketplace, are \
        already live. The only commit upstream is ahead, ccec4240, tracked by issue 6581, is a 0.5.0 dev version bump \
        with zero code changes. Regarding the weekly sync automation, I found and fixed a gap. Yes, you have both the \
        daily tinkerglass upstream watch GitHub workflow and a local Monday 7:30 AM PT Weekly Upstream Projects Sync \
        automation in sidecar.json. However, the Monday job still only covered Atrium, God's Eye View, Hub, and Scribe, \
        so I updated it to read upstream-sync.md and automatically sync apps/embedded/tinkerglass going forward. For \
        worktree hygiene, I discarded and removed the temporary feat/tinkerglass sync 20261215 worktree and branch, \
        stopped and pruned its Bazel cache, ran a tools/worktree dry check, and ran tools/bazel-cache:gc.
        """

    // MARK: The two flagged replies, whole

    @Test func clip1530SaysTheFingerprintAndTheSecretNameAndNothingElseChanges() {
        let expected = Self.clip1530
            .replacingOccurrences(of: "d5fca4b136dddfb660a38e2c725d65f7c1770c2930c171dc89c28c2794776674",
                                  with: "a 64-character code starting D 5 F C and ending 6 6 7 4")
            .replacingOccurrences(of: "REMOTE_SIGNING_KEYSTORE_PASSWORD", with: "remote signing keystore password")
        #expect(say(Self.clip1530) == expected)
    }

    @Test func clip1582SaysHashesRefsPathsTheTagAndTheTimestamp() {
        let expected = Self.clip1582
            .replacingOccurrences(of: "origin/main", with: "origin main")
            .replacingOccurrences(of: "commit b461e9a6", with: "commit B 4 6 1 E 9 A 6")
            .replacingOccurrences(of: "commit 57ef715e", with: "commit 5 7 E F 7 1 5 E")
            .replacingOccurrences(of: "tinkerglass-v0.3.3", with: "tinkerglass version 0.3.3")
            .replacingOccurrences(of: "2026-12-14T20:39:20Z", with: "December 14, 2026 at 20:39 UTC")
            .replacingOccurrences(of: "ahead, ccec4240,", with: "ahead, C C E C 4 2 4 0,")
            .replacingOccurrences(of: "sync apps/embedded/tinkerglass going", with: "sync tinkerglass going")
            .replacingOccurrences(of: "ran a tools/worktree dry", with: "ran a worktree dry")
            .replacingOccurrences(of: "ran tools/bazel-cache:gc.", with: "ran bazel-cache gc.")
        #expect(say(Self.clip1582) == expected)
        // Left as written: versions, PR and issue numbers, the date, the
        // time, a file name, a branch and a run of digits.
        for kept in ["version 0.4.0", "PR 6521", "issue 6581", "Dec 14", "0.3.1", "7:30 AM PT", "sidecar.json",
                     "upstream-sync.md", "feat/tinkerglass", "20261215", "0.5.0"] {
            #expect(say(Self.clip1582).contains(kept), "lost \(kept)")
        }
    }

    @Test func theFlaggedRepliesAreSaidTheSameWayThroughTheCleaner() {
        // Every voice gets the cleaner's output; the step is its last.
        for clip in [Self.clip1530, Self.clip1582] {
            let spoken = GoogleHomeClient.cleanForSpeech(clip, length: .full)
            #expect(!spoken.contains("REMOTE_SIGNING"))
            #expect(!spoken.contains("d5fca4b1"))
            #expect(!spoken.contains("2026-12-14T"))
            #expect(!spoken.contains("apps/embedded"))
            #expect(!spoken.contains("b461e9a6"))
        }
    }

    // MARK: Hex codes

    @Test func aLongHexCodeIsSaidByItsFirstAndLastFourCharacters() {
        #expect(say("Its fingerprint is d5fca4b136dddfb660a38e2c725d65f7c1770c2930c171dc89c28c2794776674.")
                == "Its fingerprint is a 64-character code starting D 5 F C and ending 6 6 7 4.")
        // After a word that already says what it is, no "a … code".
        #expect(say("Merged as commit 3f9a2c4e1b7d8e6f0a1b2c3d4e5f60718293a4b5 today.")
                == "Merged as commit starting 3 F 9 A and ending A 4 B 5 today.")
        #expect(say("sha256 0123456789abcdef0123456789abcdef matches")
                == "sha256 starting 0 1 2 3 and ending C D E F matches")
        // After an article, the article is not doubled, and fits the number.
        #expect(say("It printed the 0123456789abcdef0123 value") == "It printed the 20-character code starting 0 1 2 3 and ending 0 1 2 3 value")
        #expect(say("Paste an 0f3a9c2b8d7e6f5a4b3c2d1e here.") == "Paste a 24-character code starting 0 F 3 A and ending 2 D 1 E here.")
        #expect(say("An 0f3a9c2b8d7e6f5a4b3c2d1e it is.") == "A 24-character code starting 0 F 3 A and ending 2 D 1 E it is.")
        #expect(say("Use 0f3a9c2b8d7e6f5a4b now") == "Use an 18-character code starting 0 F 3 A and ending 5 A 4 B now")
        #expect(say("Use a 0f3a9c2b8d7e6f5a4b now") == "Use an 18-character code starting 0 F 3 A and ending 5 A 4 B now")
        #expect(say("Uppercase D5FCA4B136DDDFB660A38E2C725D65F7 too.")
                == "Uppercase a 32-character code starting D 5 F C and ending 6 5 F 7 too.")
    }

    @Test func aShortCommitHashIsSpelledOutInCapitals() {
        // Lowercase "a" alone was heard as "0" or dropped; capitals were
        // said right in 6 of 6 replays (scratch voice server, 2026-12-15).
        #expect(say("commit b461e9a6, then") == "commit B 4 6 1 E 9 A 6, then")
        #expect(say("(ccec4240)") == "(C C E C 4 2 4 0)")
        #expect(say("at 1a2b3c4") == "at 1 A 2 B 3 C 4")
    }

    @Test func wordsAndNumbersThatOnlyLookHexStayAsWritten() {
        for text in [
            "11301992", "20261215", "6577", "RSA 4096",  // digits only
            "deadbeef", "facade", "accede", "defaced",   // letters only
            "face2face",                                 // one digit: a word, not a hash
            "Face2Face", "D5fca4b136", "e9a6", "1e10", "bf16", "a55",  // mixed case, or too short
            "0x1F", "#333", "PR #6577", "949-724-7128",
        ] {
            #expect(say(text) == text, "changed \(text)")
        }
    }

    @Test func aUUIDIsSaidByItsEnds() {
        #expect(say("session f09ced1e-cf22-419a-80cf-6e4c66bab984 ended")
                == "session an ID starting F 0 9 C and ending B 9 8 4 ended")
        // As the names step leaves one: its parts split by spaces.
        #expect(say("session f09ced1e cf22 419a 80cf 6e4c66bab984 ended")
                == "session an ID starting F 0 9 C and ending B 9 8 4 ended")
        #expect(say("Ended f09ced1e-cf22-419a-80cf-6e4c66bab984.") == "Ended an ID starting F 0 9 C and ending B 9 8 4.")
        // After a word that already says what it is, no "an ID".
        #expect(say("Use the UUID f09ced1e-cf22-419a-80cf-6e4c66bab984 here.")
                == "Use the UUID starting F 0 9 C and ending B 9 8 4 here.")
        #expect(say("session id f09ced1e-cf22-419a-80cf-6e4c66bab984") == "session id starting F 0 9 C and ending B 9 8 4")
        // A folder in a path is the path's business (clip 207): rewritten in
        // place, it ate the character after it.
        let path = "/private/tmp/claude-501/x/f09ced1e-cf22-419a-80cf-6e4c66bab984/scratchpad/claude_desktop_config.json"
        #expect(say(path) == path)
        #expect(say("v.f09ced1e-cf22-419a-80cf-6e4c66bab984.json") == "v.f09ced1e-cf22-419a-80cf-6e4c66bab984.json")
    }

    // MARK: Timestamps

    @Test func anISOTimestampIsSaidAsADateAndTime() {
        #expect(say("built 2026-12-14T20:39:20Z: all") == "built December 14, 2026 at 20:39 UTC: all")
        #expect(say("at 2026-01-05T09:05:00+05:30.") == "at January 5, 2026 at 9:05 UTC plus 5:30.")
        #expect(say("(2026-03-01T00:00:00-08:00)") == "(March 1, 2026 at 0:00 UTC minus 8)")
        #expect(say("2026-07-04T18:30:00.123Z") == "July 4, 2026 at 18:30 UTC")
        #expect(say("2026-07-04T18:30") == "July 4, 2026 at 18:30")
        #expect(say("2026-07-04T18:30:00+00:00") == "July 4, 2026 at 18:30 UTC")
    }

    @Test func datesTimesAndImpossibleTimestampsStay() {
        for text in ["2026-12-14", "Dec 14", "7:30 AM", "UTC-08:00", "2026-13-45T99:99Z", "2026-12-14T25:00Z",
                     "12/04/2026", "20:39:20"] {
            #expect(say(text) == text, "changed \(text)")
        }
    }

    // MARK: Constant names

    @Test func aScreamingSnakeNameIsSaidAsWords() {
        #expect(say("REMOTE_SIGNING_KEYSTORE_PASSWORD.") == "remote signing keystore password.")
        #expect(say("set AWS_ACCESS_KEY_ID") == "set AWS access key ID")
        #expect(say("GITHUB_TOKEN") == "github token")
        #expect(say("O_APPEND") == "O append")
        #expect(say("HF_HUB_OFFLINE=1") == "HF_HUB_OFFLINE=1")  // an assignment is a command; left alone
        #expect(say("S3_BUCKET_NAME") == "S3 bucket name")
        // Short English words are words; known acronyms stay in capitals
        // (found in review: "USB_C" was "usb C", "DO_NOT" "DO not").
        #expect(say("USB_C") == "USB C")
        #expect(say("DO_NOT_TRACK") == "do not track")
        #expect(say("HF_HOME") == "HF home")
        #expect(say("UTF_8") == "UTF 8")
    }

    @Test func capitalsWithoutAnUnderscoreOrWithoutAWordStay() {
        for text in ["USB", "API", "README", "RSA", "LLC", "A_B", "__init__", "X_Y_Z", "Samsung2TB", "x86_64"] {
            #expect(say(text) == text, "changed \(text)")
        }
    }

    // MARK: Release tags

    @Test func aReleaseTagIsANameAndAVersion() {
        #expect(say("cut tinkerglass-v0.3.3,") == "cut tinkerglass version 0.3.3,")
        #expect(say("(vitruvian-scribe-v0.1.1)") == "(vitruvian scribe version 0.1.1)")
        for text in ["v0.3.3", "COVID-19", "0.4.0", "x-v1", "well-known"] {
            #expect(say(text) == text, "changed \(text)")
        }
    }

    // MARK: Paths and refs

    @Test func aRepositoryPathIsSaidByItsLastPart() {
        #expect(say("sync apps/embedded/tinkerglass going") == "sync tinkerglass going")
        #expect(say("read docs/guides/upstream-sync.md,") == "read upstream-sync.md,")
        #expect(say("ran a tools/worktree dry check") == "ran a worktree dry check")
        #expect(say("ran tools/bazel-cache:gc.") == "ran bazel-cache gc.")
        #expect(say("in Sources/VitruvianSpeakerCore/SpokenTables.swift") == "in SpokenTables.swift")
        #expect(say(".github/workflows/ci.yaml") == "ci.yaml")
        #expect(say("//apps/desktop/vitruvian-speaker:publish") == "vitruvian-speaker publish")
        #expect(say("//tools/worktree:worktree") == "worktree")
        #expect(say("catalog/tools.json") == "tools.json")
    }

    @Test func aGitRefKeepsItsRemote() {
        #expect(say("origin/main, then") == "origin main, then")
        #expect(say("upstream/main") == "upstream main")
        #expect(say("origin/feat/sayable-strings") == "origin sayable-strings")
        #expect(say("origin/release-1.2") == "origin release-1.2")
        // A pair of words is prose, not a ref (found in review).
        for text in ["upstream/downstream", "origin/destination", "upstream/feature", "upstream/downstream/owners",
                     "origin/source/destination", "origin/feat/tinkerglass"] {
            #expect(say(text) == text, "changed \(text)")
        }
    }

    @Test func listsRoutesAndOtherSlashesStay() {
        for text in ["and/or", "dev/test", "sleep/wake", "TCP/IP", "red/green/blue", "bun/deno/node.js",
                     "react-router/remix/next.js", ".tar.gz/.mcpb", "/dev/mem", "/v1/speaker",
                     "tinkerglass-org/tinkerglass", "Bazel/GitOps", "PAL/NTSC", "19/19", "1/2", "km/h", "w/o",
                     "feat/tinkerglass", "in/ft/sq.ft.", "vmlal_s8/vmlsl_s8", "~/Downloads", "a//b", "apps/"] {
            #expect(say(text) == text, "changed \(text)")
        }
    }

    // MARK: Comparisons, versions and API routes (flagged clips 1679 and 1697)

    /// Part 3 of flagged clip 1679 (2026-12-15), as the AI voice was given
    /// it: it babbled from ">= version 0.28 / >= 0.7" on, in both takes and
    /// in 2 of 3 replays. Said this way, 5 of 5 replays were right.
    static let clip1679Part3 = """
        Key exporter and version-floor tests: Updated configmap-key-exporter.yaml, deployment-key-exporter.yaml, \
        and key exporter test.py for v0.28+'s global /api/v1/preauthkey endpoint, covering user-less tagged keys, \
        and changed lib.rs plus BUILD from hardcoded "version 0.26.1" to >= version 0.28 / >= 0.7 floors so \
        Renovate PRs pass CI cleanly.
        """

    @Test func clip1679Part3SaysTheFloorsTheVersionAndTheRoute() {
        #expect(say(Self.clip1679Part3) == """
            Key exporter and version-floor tests: Updated configmap-key-exporter.yaml, deployment-key-exporter.yaml, \
            and key exporter test.py for version 0.28 or later's global preauthkey endpoint, covering user-less tagged \
            keys, and changed lib.rs plus BUILD from hardcoded "version 0.26.1" to at least version 0.28 or at least \
            0.7 floors so Renovate PRs pass CI cleanly.
            """)
        // Part 7 of flagged clip 1697, the same floors again.
        #expect(say("The babble began exactly at >= version 0.28 / >= 0.7.")
            == "The babble began exactly at at least version 0.28 or at least 0.7.")
    }

    @Test func aComparisonWithANumberIsSaidInWords() {
        #expect(say("Keep the batch size <= 64 and the timeout < 30 seconds.")
            == "Keep the batch size at most 64 and the timeout less than 30 seconds.")
        #expect(say("Alert when latency > 250 ms.") == "Alert when latency greater than 250 ms.")
        #expect(say("It needs Node >= 18 and Python ≥ 3.11, with ≤ 2 retries.")
            == "It needs Node at least 18 and Python at least 3.11, with at most 2 retries.")
        #expect(say("Pinned to >=0.28 and <1.0.") == "Pinned to at least 0.28 and less than 1.0.")
        #expect(say("Raised the floor to >= v0.28.") == "Raised the floor to at least v0.28.")
    }

    // Found 2026-12-16 (#6666's measurements): a bare sign on a plain number
    // and a sign with no space before it were left as written, and the
    // voice skipped them in some takes, which said the opposite: "Latency
    // is now 50 milliseconds" for "<50 ms".

    @Test func aBareSignOnAPlainNumberIsSaidInWords() {
        #expect(say("Errors are now <5% of requests.") == "Errors are now less than 5% of requests.")
        #expect(say("Coverage is >90% on every target.") == "Coverage is greater than 90% on every target.")
        #expect(say("Latency is now <50 ms.") == "Latency is now less than 50 ms.")
        #expect(say("p99 stays <250ms (was >1,200ms).") == "p99 stays less than 250ms (was greater than 1,200ms).")
        #expect(say("Timeouts are now <30 seconds.") == "Timeouts are now less than 30 seconds.")
        #expect(say("Flaky tests dropped (<2%).") == "Flaky tests dropped (less than 2%).")
        #expect(say("Targets: [<5%], \"<1s\".") == "Targets: [less than 5%], \"less than 1s\".")
        // After a quote or a colon, and a number with no digit before its point.
        #expect(say("Set it to '<50 ms', Latency:<50ms, ratio >.9.")
            == "Set it to 'less than 50 ms', Latency:less than 50ms, ratio greater than .9.")
        #expect(say("It needs >0.5 GB free.") == "It needs greater than 0.5 GB free.")
        // A 3 with a unit is a number, not a heart.
        #expect(say("Each step takes <3 seconds, <3s or <3%.") == "Each step takes less than 3 seconds, less than 3s or less than 3%.")
        #expect(say("Builds take <33 minutes.") == "Builds take less than 33 minutes.")
        #expect(say("Scored <3.5 and <3,000 rows.") == "Scored less than 3.5 and less than 3,000 rows.")
    }

    @Test func aSignRightAfterANameIsSaidInWords() {
        #expect(say("Retry while count<10.") == "Retry while count less than 10.")
        #expect(say("Use x<=5 and y>=3.") == "Use x at most 5 and y at least 3.")
        #expect(say("Only when x>=5.") == "Only when x at least 5.")
        #expect(say("We need p<0.05.") == "We need p less than 0.05.")
        #expect(say("Keep size<=64, and len(items)>3 or tags[0]>2.")
            == "Keep size at most 64, and len(items) greater than 3 or tags[0] greater than 2.")
        #expect(say("Warn when latency>250ms or x≤5 or y≥7.")
            == "Warn when latency greater than 250ms or x at most 5 or y at least 7.")
        #expect(say("Pin requests>=2.28 for now.") == "Pin requests at least 2.28 for now.")
    }

    @Test func aSignBeforeANegativeNumberIsSaidInWords() {
        #expect(say("Alert when x > -5.") == "Alert when x greater than -5.")
        #expect(say("Alert when x < -0.5 or y >= -10.") == "Alert when x less than -0.5 or y at least -10.")
        #expect(say("Keep x<=-5 and y>=-3 and z >=-2.") == "Keep x at most -5 and y at least -3 and z at least -2.")
        #expect(say("Keep count>-5 and x >-2.") == "Keep count greater than -5 and x greater than -2.")
        // The cleaner says "-5" as "minus 5" before this step.
        #expect(GoogleHomeClient.cleanForSpeech("Alert when the margin is > -5 points.", length: .full)
            == "Alert when the margin is greater than minus 5 points.")
        #expect(GoogleHomeClient.cleanForSpeech("Keep x>=-5.", length: .full) == "Keep x at least minus 5.")
    }

    @Test func theSignsSaidThroughTheWholeCleaner() {
        // What the speaker is given: names and units first, then this step.
        #expect(GoogleHomeClient.cleanForSpeech("Latency is now <50 ms and errors <5%.", length: .full)
            == "Latency is now less than 50 ms and errors less than 5%.")
        #expect(GoogleHomeClient.cleanForSpeech("Retry while `count<10`, and keep p99 <250ms.", length: .full)
            == "Retry while count less than 10, and keep p99 less than 250 milliseconds.")
        #expect(GoogleHomeClient.cleanForSpeech("Each step takes <3s.", length: .full) == "Each step takes less than 3 seconds.")
        // Inline code loses its backticks first: a comparison in it is said
        // as one, as a reader would.
        #expect(GoogleHomeClient.cleanForSpeech("Use `if (count<10) retry()` here.", length: .full)
            == "Use if (count less than 10) retry() here.")
    }

    @Test func signsThatAreCodeMarkupOrAHeartStay() {
        for text in [
            // A heart, and a sign with nothing to compare.
            "I <3 tests", "<3", "We <3 it.", "Love it <3.", "Thanks <33!", "(<3)", "Thanks <33", "x<y", "a < b",
            // Generics and templates, with a number inside.
            "List<String>", "Array<3>", "bitset<8>", "Matrix<3, 4>", "std::get<0>(t)", "Vec<4,Float>",
            // Tags.
            "<div>", "<td>5</td>", "<span>3 items</span>", "<b>5</b> and <i>2</i>", "<h1>Title</h1>", "<br/>",
            // Shell redirects and heredocs.
            "cmd 2>&1", "cmd 2>/dev/null", "ls 2>1", "cat <1.txt", "echo hi >2.log", "sort <<EOF", "cat <<5",
            "run >>3.log", "cmd >& 2",
            // Shifts, arrows and other runs of signs.
            "1<<10", "x<<2", "x>>3", "x<<=2", "y>>=1", "x>>>2", "a->5", "x=>5", "5->6", "v1 => v2", "x<-5",
            "go <- 5", "<-5", ">-5", "a<=>5", "x~>5", "gem ~> 2.0", "a<->5", "x!<5",
            // Angle-bracket addresses, dates and times.
            "Keep a>5,b≤3 here.", "x<5,y≥3", "Rate=<5% today.",
            "<a@b.com>", "<123abc@mail.example.com>", "<12@x>", "<2026-12-14>", "<12:30>", "<555-1234>",
            // Version ranges with more than one sign.
            "requests>=2.28,<3", "foo>=1.2,!=1.3", "pkg<2,>=1", "pin <2,>=1.5",
            // A number on the left: a redirect or a breadcrumb as often as a comparison.
            "10<20", "5>3", "1>2>3",
            // File names, and a range.
            "a<5.txt", "out>1.log", "<5-10%",
            // A markdown quote, when this step is given one directly.
            "> 90% of tests passed", ">90% of tests passed", "Note:\n>5 items left",
        ] {
            #expect(say(text) == text, "changed \(text)")
        }
        // A version range is left as before: its first sign was already said.
        #expect(say(">=1.2,<2") == "at least 1.2,<2")
        #expect(say("Pinned to >=0.28,<1.0 for now.") == "Pinned to at least 0.28,<1.0 for now.")
    }

    @Test func aLongRunOfSignsWithNoSpaceIsSaidQuickly() {
        // Each sign looks at the rest of its word, never more than 64
        // characters each way, so a long run with no space is not
        // quadratic. About 0.25 s here (`cpuTime`).
        let run = String(repeating: "a)<5)", count: 40_000)
        let took = cpuTime { _ = say(run) }
        #expect(took < .seconds(2), "\(took)")
        // Each said in words makes three words of one, for the rest of the
        // step: about 0.4 s here, as for text already worded.
        let spaced = String(repeating: "x<5 ", count: 20_000)
        let tookSpaced = cpuTime { _ = say(spaced) }
        #expect(say(spaced).hasPrefix("x less than 5 x less than 5 "))
        #expect(tookSpaced < .seconds(2), "\(tookSpaced)")
    }

    @Test func equalityBetweenTwoValuesIsSaidInWords() {
        #expect(say("The check fails when status != 0 and passes when ready == true.")
            == "The check fails when status is not 0 and passes when ready equals true.")
        #expect(say("Use a === b, not a !== c.") == "Use a equals b, not a is not c.")
    }

    @Test func aSlashBetweenVersionsIsOr() {
        #expect(say("The floors are versions 0.28 / 0.7 for the two tools.")
            == "The floors are versions 0.28 or 0.7 for the two tools.")
        #expect(say("Tested on v1.2 / v1.3.") == "Tested on v1.2 or v1.3.")
        #expect(say("Pinned 1.2.3 / 1.2.4.") == "Pinned 1.2.3 or 1.2.4.")
        // As `SpeakableNames` leaves them first, in the cleaner.
        #expect(say("Tested on version 1.2 / version 1.3.") == "Tested on version 1.2 or version 1.3.")
        #expect(GoogleHomeClient.cleanForSpeech("Tested on v1.2 / v1.3 and >= v0.28.", length: .full)
            == "Tested on version 1.2 or version 1.3 and at least version 0.28.")
    }

    @Test func aVersionWithAPlusIsThatVersionOrLater() {
        // A "v" version with dots as `SpeakableNames` says one: "version 0.28".
        #expect(say("This needs v0.28+'s global endpoint.") == "This needs version 0.28 or later's global endpoint.")
        #expect(say("Works with 1.2.3+, v18+ and v0.28+.") == "Works with 1.2.3 or later, v18 or later and version 0.28 or later.")
    }

    @Test func anAPIRouteIsSaidByItsLastPart() {
        #expect(say("It calls the global /api/v1/preauthkey endpoint.") == "It calls the global preauthkey endpoint.")
        #expect(say("(/api/v2/node-keys)") == "(node-keys)")
    }

    @Test func symbolsThatAreNotComparisonsOfValuesStay() {
        for text in ["File > Export as PDF", "Settings > General > About", "a -> b", "x => y", "go <- back", "a >= b",
                     "a < b", "x<y", "2>&1", "<b>bold</b>", "Use < or > to sort.", "I <3 tests", "rated 8 / 10",
                     "8 GB / 16 GB", "19/19", "0.28/0.7", "Node 18+", "C++", "1+1", "A+ grade", "+1", "+0.5%", "18+ only",
                     "i++", "3 + 4", "x = 5", "a == ", "== b", "--count=5", ">=", "<=, a, between", "/v1/speaker",
                     "/api", "/api/v1/users/{id}", "/Users/james/api/v1", "api/v1/preauthkey",
                     // Found in review: decimals that are not versions.
                     "rated 9.5 / 10.0", "scored 4.5 / 5.0 overall", "2.5+ hours", "a 4.5+ rating", "Python 3.11+"] {
            #expect(say(text) == text, "changed \(text)")
        }
    }

    // MARK: Everything else

    @Test func ordinaryProseIsLeftExactlyAsWritten() {
        let prose = """
            Version 0.4.0 shipped in PR 6577, fixing issue 412 for $1,250.00. It took about 51 seconds, 19 of 19 \
            checks passed, and the decade-old cafe facade got a well-known, state-of-the-art GitHub, iPhone and macOS \
            build. AnnouncementStylist, cleanForSpeech and MacTestSupport read fine as written. Call me at 7:30 AM PT.
            """
        #expect(say(prose) == prose)
    }

    @Test func sayingTwiceChangesNothingMore() {
        // The Stop hook cleans a reply twice, and the speaker cleans again.
        for text in [Self.clip1530, Self.clip1582, "f09ced1e-cf22-419a-80cf-6e4c66bab984", "2026-12-14T20:39:20Z",
                     Self.clip1679Part3, "status != 0, ready == true, v18+, v0.28+'s, 0.28 / 0.7, < 30, >= v1.2 / v1.3",
                     "Latency <50 ms, errors <5%, count<10, x<=-5, y > -2, p<0.05, I <3 it, >=1.2,<2",
                     // Found in review: a sign kept only for a sign beside it
                     // that the first pass then said in words.
                     "Keep a>5,b≤3 here.", "x<5,y≥3", "m<5\"%/x)3-%\">5"] {
            let once = say(text)
            #expect(say(once) == once)
            let cleaned = GoogleHomeClient.cleanForSpeech(text, length: .full)
            #expect(GoogleHomeClient.cleanForSpeech(cleaned, length: .full) == cleaned)
        }
    }

    @Test func theCapStillChoosesSentencesByWhatWasWritten() {
        // Found in review: run after the cap, a spelled hash pushed the text
        // past it, and a second clean (the Stop hook cleans twice) dropped
        // sentences. The cap counts a spelled hash as the characters it was.
        let reply = Array(repeating: "Commit b461e9a6 landed.", count: 60).joined(separator: " ")
        for length in [SpeechLength.full, .summary, .headline] {
            let once = GoogleHomeClient.cleanForSpeech(reply, length: length)
            let written = GoogleHomeClient.cleanForSpeech(reply, length: length, sayable: false)
            #expect(GoogleHomeClient.cleanForSpeech(once, length: length) == once, "\(length)")
            #expect(once.components(separatedBy: "landed.").count == written.components(separatedBy: "landed.").count,
                    "\(length) said a different number of sentences")
        }
        #expect(SayableStrings.writtenLength("Commit B 4 6 1 E 9 A 6 landed.") == "Commit b461e9a6 landed.".count)
        // So what is said may run past the cap, as spelled PR numbers
        // already do: the cap keeps the sentences the reply wrote.
        #expect(GoogleHomeClient.cleanForSpeech(reply, length: .full).count > SpeechLength.full.maxCharacters)
    }

    @Test func aLongRunOfSymbolsIsLeftAloneQuickly() {
        let noise = String(repeating: "ab12", count: 50_000)
        // The work done, in this thread's processor time, not how long a
        // busy Mac took to give it a core (`cpuTime`): read from the wall
        // clock this failed 2 of 65 runs under load (#6643). It takes well
        // under 0.1 s.
        let took = cpuTime { _ = say(noise) }
        #expect(say(noise) == noise)
        #expect(took < .seconds(2), "\(took)")
    }

    // MARK: Where it runs

    @Test func theFactCheckStillSeesTheRewriteAsTheModelWroteIt() {
        // A rewrite that kept the hash passes the check; the hash is then
        // said in its sayable form. One that dropped it still fails.
        let reply = "Merged as commit b461e9a6. Released tinkerglass-v0.3.3 in PR 6543."
        let kept = "I merged it as commit b461e9a6, and released tinkerglass-v0.3.3 in PR 6543."
        let dropped = "I merged it and released tinkerglass in PR 6543."
        #expect(ListeningFidelity.check(original: reply, rewrite: kept).passes)
        #expect(!ListeningFidelity.check(original: reply, rewrite: dropped).passes)
        let spoken = GoogleHomeClient.cleanForSpeech(kept, length: .full)
        #expect(spoken == "I merged it as commit B 4 6 1 E 9 A 6, and released tinkerglass version 0.3.3 in PR 6543.")
    }

    @Test func whetherAReplyIsShortIsJudgedOnItsWrittenWords() {
        // A hash said as eight letters must not make a short reply long.
        #expect(AnnouncementStylist.isAlreadyShort("Merged as b461e9a6, 57ef715e and ccec4240, all green, and released it today for you."))
        #expect(GoogleHomeClient.cleanForSpeech("Merged b461e9a6.", length: .full, sayable: false) == "Merged b461e9a6.")
    }

    // MARK: Measuring

    /// Runs the step over saved texts, to see what it changes: the JSON
    /// array of `{"label", "text"}` at `SAYABLE_CORPUS` (saved clips and
    /// history), one JSON line `{"label", "before", "after"}` per text it
    /// changes to `SAYABLE_OUT`. Skipped unless both are set; run it with
    /// `--strategy=TestRunner=local`.
    @Test func measureOnSavedTexts() throws {
        let env = ProcessInfo.processInfo.environment
        guard let corpus = env["SAYABLE_CORPUS"], let out = env["SAYABLE_OUT"] else { return }
        let items = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: corpus))) as? [[String: String]])
        var lines: [String] = []
        for item in items {
            let before = item["text"] ?? ""
            let after = say(before)
            guard after != before else { continue }
            let line = ["label": item["label"] ?? "", "before": before, "after": after]
            lines.append(String(decoding: try JSONSerialization.data(withJSONObject: line, options: [.sortedKeys]), as: UTF8.self))
        }
        try lines.joined(separator: "\n").write(toFile: out, atomically: true, encoding: .utf8)
    }
}
