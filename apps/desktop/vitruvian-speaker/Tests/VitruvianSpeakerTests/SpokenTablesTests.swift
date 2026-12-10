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

// Found on 2026-12-09 (flagged clip 940): a markdown table read aloud. The AI
// voice said its pipes as "the absolute value of" and its separator row as
// "negative negative", then babbled for two minutes. A table is now said in
// one sentence, its rows by name, and no pipe ever reaches a voice.

@Suite struct SpokenTablesTests {
    private func spoken(_ text: String) -> String { GoogleHomeClient.cleanForSpeech(text, length: .full) }

    /// The reply James flagged, as the agent wrote it (links shortened).
    static let clip940 = """
        | Optimization | PR & Status | Before | After | Measured Improvement |
        |---|---|---|---|---|
        | **Cargo crate hub consolidation** | [#6292](https://example.com/6292) (Merged) | 11 hubs, 1,313 duplicate entries, 1,450 cold compile steps (94s / 107s wall) | 5 hubs, 553 duplicate entries, 891 compile steps (40s / 53s wall) | -6 hubs, -39% compile steps, ~2x faster alternating cold build (plus 3 `serde_json` RUSTSEC fixes) |
        | **Presubmit runner batching** | [#6277](https://example.com/6277) (CI green, needs approval) | 65 total jobs (62 units: 51 Linux, 11 Mac); `openui` woke 10 lanes | 51 total jobs (48 units: 41 Linux, 7 Mac); `openui` wakes 1 lane | -14 workflow jobs (-36% Mac units), -90% `openui` fan-out |
        | **Remaining Rust `-Copt-level=3` sweep** | [#6270](https://example.com/6270) (Merged) | 58 flags in 17 dev/test files; 12-target cold mean 72.2s wall (57.3s critical path) | 0 flags in those files; cold mean 51.4s wall (33.1s critical path) | -29% mean wall, -42% critical path (noisy 2-trial run on shared host) |
        | **`gods-eye-view` asset compression & build inputs** | [#6278](https://example.com/6278) (Merged) | 105.3 MB uncompressed wire transfer (56.3 MB JSON packs); 5,506 build inputs | 48.6 MB Brotli wire transfer (20.3 MB JSON packs); 5,301 build inputs | -53.9% wire transfer (-63.9% on JSON packs), -205 build inputs (`dist/` on disk grows to 173.5 MB) |
        | **Desktop Swift test helpers** | [#6294](https://example.com/6294) (CI green, needs approval) | 6 duplicate copies (541 lines) across Code, Courier, Speaker | 1 shared `MacTestSupport` (192 shared + 193 wrapper lines; +162 new test lines) | -45% duplicated code (348 to 192 lines; +159 Swift net including new tests and imports) |
        | **`pycompat` HTTP helpers** | [#6269](https://example.com/6269) (Merged) | 2,121 lines across 5 touched files (27 dupcheck family copies) | 2,076 lines (26 family copies) | -45 net code lines |
        | **Tabs Pulumi revision naming** | [#6271](https://example.com/6271) (Merged) | 2,207 Go lines (2 copies of `ShortDigest` + `Name`) | 2,173 Go lines (1 shared `revisionname` module) | -34 Go lines (-1.5%), zero Pulumi URN changes |
        | **Shared `packages/mcp-server` crate** | [#6276](https://example.com/6276) (Merged) | 3,837 lines across 4 `mcp.rs` servers | 4,477 total lines (`macagent` non-test 245 to 230; +618 crate & tests) | Foundation landed (+640 net until Relay & Roborock migrate past standalone `cargo --locked` constraints) |

        Full details and caveats are in [nbo-batch2-optimization-report.md](file:///Users/me/report.md).
        """

    @Test func theFlaggedTableIsSaidByItsRowNames() {
        let said = spoken(Self.clip940)
        #expect(said.hasPrefix("A table of 8 rows: Cargo crate hub consolidation; Presubmit runner batching; "))
        #expect(said.contains("; Tabs Pulumi revision naming; Shared "))
        // The sentence after the table is said now; it was cut off before.
        #expect(said.hasSuffix("Full details and caveats are in nbo-batch2-optimization-report.md."))
        #expect(!said.contains("|"))
        #expect(!said.contains("1,313"))
        // Short: the cells of figures are left out.
        #expect(said.count < 400)
    }

    @Test func aTableIsSaidInOneSentenceWithTheProseAroundIt() {
        let reply = """
            Here is where each service stands:

            | Service | Status | Latency |
            | :--- | :---: | ---: |
            | Gateway | up | 12 ms |
            | Billing | down | n/a |

            Billing needs a restart.
            """
        #expect(spoken(reply) == "Here is where each service stands: A table of 2 rows: Gateway; Billing. Billing needs a restart.")
    }

    @Test func theRowsAreNamedByTheFirstColumnThatHoldsNames() {
        let reply = """
            | # | Step | Took |
            |---|------|------|
            | 1 | Build | 4.2s |
            | 2 | Test | 9s |
            | 3 | Deploy | 31s |
            """
        #expect(spoken(reply) == "A table of 3 rows: Build; Test; Deploy.")
    }

    @Test func aTableWithoutOuterPipesOrWithManyRowsIsSaidToo() {
        let reply = """
            Name | Size
            ---- | ----
            a.json | 2 KB
            b.json | 3 KB
            """
        #expect(spoken(reply) == "A table of 2 rows: a.json; b.json.")
        let long = (["| Item | Count |", "|---|---|"] + (1...11).map { "| Item\($0) | \($0) |" }).joined(separator: "\n")
        #expect(spoken(long) == "A table of 11 rows: Item1; Item2; Item3; Item4; Item5; Item6; Item7; Item8; and 3 more.")
        #expect(spoken("| Only |\n|---|\n| one |") == "A table of 1 row: one.")
    }

    @Test func aTableAlreadyOnOneLineIsSaidTheSameWay() {
        // How the hook hands a reply to the detached announcement: cleaned
        // once, on one line. Cleaning it again changes nothing.
        let once = spoken(Self.clip940)
        #expect(spoken(once) == once)
        let joined = "Results: | Service | Status | |---|---| | Gateway | up | | Billing | down | Billing needs a restart."
        #expect(spoken(joined) == "Results: A table of 2 rows: Gateway; Billing. Billing needs a restart.")
        // A pipe written "\\|" belongs to its cell; no backslash is said.
        let escaped = "| Command | Use |\n|---|---|\n| ls \\| grep | find files |\n| top | watch load |"
        #expect(spoken(escaped) == "A table of 2 rows: ls, grep; top.")
        #expect(spoken("Results: | Command | Use | |---|---| | ls \\| grep | find | | top | load | Done.")
                == "Results: A table of 2 rows: ls, grep; top. Done.")
        // A row with a cell more than the header keeps its name.
        let wide = "Results: | Service | Status | |---|---| | Gateway | up | extra | | Billing | down | Billing needs a restart."
        #expect(spoken(wide) == "Results: A table of 2 rows: Gateway; Billing. Billing needs a restart.")
    }

    @Test func noPipeOrSeparatorIsEverSpoken() {
        // What reached the voice in clip 940: the table cut short on one line.
        let cut = "Antigravity: | Optimization | PR and Status | Before | |---|---|---| | Cargo crate hub consolidation | #6292 (Merged) | 11 hubs, 1,313 duplicate entries (348 to 192..."
        let said = spoken(cut)
        #expect(!said.contains("|"))
        #expect(!said.contains("---"))
        #expect(spoken("Run ls | grep foo, then |---| and a || b.") == "Run ls, grep foo, then and a, b.")
        // A dash between words is no separator.
        #expect(spoken("Wait --- then go - fast.") == "Wait --- then go - fast.")
    }
}
