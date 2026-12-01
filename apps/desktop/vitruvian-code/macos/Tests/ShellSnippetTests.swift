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

import VitruvianCodeUI
import XCTest

/// Running a shell block, and the thinking pill.
final class ShellSnippetTests: XCTestCase {
    func testConsoleTranscriptRunsOnlyThePromptedLines() {
        XCTAssertEqual(VitruvianCodeShellSnippet.runnableScript(from: "$ ls -la\ntotal 0\n$ pwd\n/x"), "ls -la\npwd")
        XCTAssertEqual(VitruvianCodeShellSnippet.runnableScript(from: "brew update\nbrew upgrade"), "brew update\nbrew upgrade")
    }

    func testCommandFileDeletesItselfAndQuotesTheFolder() {
        let file = VitruvianCodeShellSnippet.commandFile(script: "make", directory: "/it's here")
        let lines = file.components(separatedBy: "\n")
        XCTAssertTrue(lines[0].hasPrefix("#!"))
        XCTAssertEqual(lines[1], "rm -f -- \"$0\"")
        XCTAssertEqual(lines[2], "cd -- '/it'\\''s here' || exit 1")
        XCTAssertTrue(file.hasSuffix("make\n"))
        XCTAssertFalse(VitruvianCodeShellSnippet.commandFile(script: "ls", directory: nil).contains("cd --"))
    }

    func testRunAsksFirst() {
        let start = Date(timeIntervalSince1970: 1000)
        XCTAssertFalse(VitruvianCodeRunSnippetGuard.clickRuns(firstClick: nil, now: start))
        XCTAssertTrue(VitruvianCodeRunSnippetGuard.clickRuns(firstClick: start, now: start.addingTimeInterval(2.9)))
        XCTAssertFalse(VitruvianCodeRunSnippetGuard.clickRuns(firstClick: start, now: start.addingTimeInterval(3)))
        XCTAssertFalse(VitruvianCodeRunSnippetGuard.clickRuns(firstClick: start, now: start.addingTimeInterval(-1)))
    }

    func testThinkingPill() {
        let strings = VitruvianCodeChatStrings()
        XCTAssertNil(VitruvianCodeThinkingPill.label(durationMs: nil, tokens: nil, isStreaming: true, strings: strings))
        XCTAssertEqual(VitruvianCodeThinkingPill.label(durationMs: 4200, tokens: 320, isStreaming: false, strings: strings),
                       "Thought for 4s · 320 tok")
        XCTAssertEqual(VitruvianCodeThinkingPill.label(durationMs: nil, tokens: 420, isStreaming: true, strings: strings),
                       "Thinking… · 420 tok")
        XCTAssertEqual(VitruvianCodeThinkingPill.label(durationMs: nil, tokens: 420, isStreaming: false, strings: strings),
                       "Thought · 420 tok")
        XCTAssertEqual(VitruvianCodeThinkingPill.duration(400), "<1s")
        XCTAssertEqual(VitruvianCodeThinkingPill.duration(65_000), "1m 5s")
        XCTAssertEqual(VitruvianCodeThinkingPill.duration(120_000), "2m")
    }
}
