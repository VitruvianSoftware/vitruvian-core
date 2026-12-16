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

// Found in review of the table change: the one-line pass restarted from the
// start after every table, so a long reply full of tables took seconds.

@Suite struct SpokenTablesSpeedTests {
    @Test func aLongTextWithManyTablesIsRewrittenInOnePass() {
        let table = "Done: | Name | Size | |---|---| | a | 1 | | b | 2 | and ls | grep x. "
        let text = String(repeating: table, count: 600)
        // Processor time, not the wall clock, so a busy Mac cannot fail it
        // by keeping this thread waiting for a core (`cpuTime`).
        let took = cpuTime { _ = SpokenTables.rewriteInline(text) }
        #expect(took < .seconds(1), "took \(took) for \(text.count) characters")
        #expect(SpokenTables.rewriteInline(table) == "Done: A table of 2 rows: a; b. and ls, grep x.")
    }
}
