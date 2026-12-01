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

import SyntaxHighlight
import XCTest

/// The code-block highlighter.
final class SyntaxHighlightTests: XCTestCase {
    typealias Kind = SyntaxHighlighter.Token.Kind

    private func kinds(_ code: String, _ language: String?) -> [String: Kind] {
        var result: [String: Kind] = [:]
        for token in SyntaxHighlighter.tokens(code: code, language: language) {
            result[token.text] = token.kind
        }
        return result
    }

    func testSwift() {
        let found = kinds(#"let name: String = "hi" // greet"# + "\nreturn 42", "swift")
        XCTAssertEqual(found["let"], .keyword)
        XCTAssertEqual(found["String"], .type)
        XCTAssertEqual(found["\"hi\""], .string)
        XCTAssertEqual(found["// greet"], .comment)
        XCTAssertEqual(found["return"], .keyword)
        XCTAssertEqual(found["42"], .number)
        XCTAssertNil(found["name"])
    }

    func testACommentMarkerInsideAStringIsString() {
        let found = kinds(#"const u = "http://x"; // c"#, "ts")
        XCTAssertEqual(found["\"http://x\""], .string)
        XCTAssertEqual(found["// c"], .comment)
        XCTAssertEqual(found["const"], .keyword)
    }

    func testPython() {
        let found = kinds("def f(x):\n    \"\"\"doc\"\"\"\n    return None  # nothing", "python")
        XCTAssertEqual(found["def"], .keyword)
        XCTAssertEqual(found["\"\"\"doc\"\"\""], .string)
        XCTAssertEqual(found["None"], .keyword)
        XCTAssertEqual(found["# nothing"], .comment)
    }

    func testShell() {
        let found = kinds("export PATH=\"$HOME/bin\" # add\nif [ -n $X ]; then echo ok; fi\ncurl a#b", "bash")
        XCTAssertEqual(found["export"], .keyword)
        XCTAssertEqual(found["\"$HOME/bin\""], .string)
        XCTAssertEqual(found["# add"], .comment)
        XCTAssertEqual(found["$X"], .variable)
        XCTAssertEqual(found["fi"], .keyword)
        XCTAssertNil(found["#b"], "a # inside a word is not a comment")
    }

    func testGoRustKotlin() {
        XCTAssertEqual(kinds("func main() { defer x() }", "go")["defer"], .keyword)
        XCTAssertEqual(kinds("fn main() { let mut v = 1; }", "rust")["mut"], .keyword)
        XCTAssertEqual(kinds("fun f(): Int = 1", "kotlin")["fun"], .keyword)
    }

    func testJSONKeysAndValues() {
        let found = kinds(#"{"name": "x", "ok": true, "n": -1.5}"#, "json")
        XCTAssertEqual(found["\"name\""], .key)
        XCTAssertEqual(found["\"x\""], .string)
        XCTAssertEqual(found["true"], .keyword)
        XCTAssertEqual(found["-1.5"], .number)
    }

    func testYAML() {
        let found = kinds("name: app # the name\nreplicas: 3\nenabled: true", "yaml")
        XCTAssertEqual(found["name"], .key)
        XCTAssertEqual(found["# the name"], .comment)
        XCTAssertEqual(found["3"], .number)
        XCTAssertEqual(found["true"], .keyword)
    }

    func testDiffLines() {
        let found = kinds("@@ -1 +1 @@\n-old\n+new\n same", "diff")
        XCTAssertEqual(found["@@ -1 +1 @@"], .meta)
        XCTAssertEqual(found["-old"], .removed)
        XCTAssertEqual(found["+new"], .added)
        XCTAssertNil(found[" same"])
    }

    func testUnknownLanguageIsPlainAndHighlightKeepsTheText() {
        XCTAssertTrue(SyntaxHighlighter.tokens(code: "let x = 1", language: "brainfuck").isEmpty)
        for language in ["swift", "python", "bash", "json", "yaml", "diff", nil] {
            let code = "let x = \"é😀\" // ü\n# z\n+ 1"
            XCTAssertEqual(String(SyntaxHighlighter.highlight(code: code, language: language).characters), code)
        }
    }

    func testShellLanguages() {
        XCTAssertTrue(SyntaxHighlighter.isShell("bash"))
        XCTAssertTrue(SyntaxHighlighter.isShell("Console"))
        XCTAssertFalse(SyntaxHighlighter.isShell("swift"))
        XCTAssertFalse(SyntaxHighlighter.isShell(nil))
    }

    /// Strings and `${` that never close make the rules re-scan from every opener. Past the cap the code is plain at
    /// once, so these cost nothing (the test asserts the cap, not a stopwatch).
    func testLongCodeIsReturnedPlainWithoutScanning() {
        let hostile: [(String, String)] = [
            ("go", "`"), ("javascript", "`"), ("swift", "`"), ("sh", "\""), ("sh", "${"), ("python", "\"\"\""),
        ]
        for (language, opener) in hostile {
            let code = String(repeating: opener + "a ", count: 20_000 / (opener.count + 2))
            XCTAssertGreaterThan(code.utf16.count, SyntaxHighlighter.maximumLength)
            XCTAssertFalse(SyntaxHighlighter.isColourable(code))
            XCTAssertEqual(SyntaxHighlighter.tokens(code: code, language: language), [], "\(language) \(opener)")
            XCTAssertEqual(String(SyntaxHighlighter.highlight(code: code, language: language).characters), code)
        }
    }

    func testACodeBlockOfNormalLengthIsStillColoured() {
        let line = "let name = \"hello\" // greet\nvar n = 42\n"
        let code = String(repeating: line, count: 1_500 / line.utf16.count)
        XCTAssertLessThanOrEqual(code.utf16.count, SyntaxHighlighter.maximumLength)
        XCTAssertGreaterThan(code.utf16.count, 1_300)
        XCTAssertTrue(SyntaxHighlighter.isColourable(code))
        let kinds = Set(SyntaxHighlighter.tokens(code: code, language: "swift").map(\.kind))
        XCTAssertTrue(kinds.isSuperset(of: [.keyword, .string, .comment, .number]))
    }
}
