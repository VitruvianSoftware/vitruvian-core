// Copyright 2026 VitruvianSoftware
// SPDX-License-Identifier: AGPL-3.0-or-later

import XCTest

@testable import VitruvianCourierCore

/// A fenced code block knows its language (```swift), so the bubble can colour it: how it is read from a fence the
/// person types, from a message's HTML, from a saved draft, and how it reaches the layout and the wire.
final class CodeBlockLanguageTests: XCTestCase {
    private func block(_ language: String?, _ length: Int, offset: Int = 0) -> TextEntity {
        TextEntity(kind: .pre, offset: offset, length: length, language: language)
    }

    // MARK: Typed fences

    func testAFenceNamesItsLanguage() throws {
        let converted = try XCTUnwrap(MarkdownConverter.convertAll(text: "```swift\nlet x = 1\nlet y = 2\n```"))
        XCTAssertEqual(converted.text, "let x = 1\nlet y = 2")
        XCTAssertEqual(converted.entities, [block("swift", 19)])
    }

    func testALanguageWithSymbolsIsKept() throws {
        let converted = try XCTUnwrap(MarkdownConverter.convertAll(text: "```c++\nint x;\nint y;\n```"))
        XCTAssertEqual(converted.entities, [block("c++", 13)])
    }

    func testAFenceWithNoLanguageIsAsBefore() throws {
        let converted = try XCTUnwrap(MarkdownConverter.convertAll(text: "```\nlet x = 1\nlet y = 2\n```"))
        XCTAssertEqual(converted.text, "let x = 1\nlet y = 2")
        XCTAssertEqual(converted.entities, [block(nil, 19)])
    }

    func testAFirstLineThatIsNotOneWordStaysCode() throws {
        let converted = try XCTUnwrap(MarkdownConverter.convertAll(text: "```let x = 1\nlet y = 2\n```"))
        XCTAssertEqual(converted.text, "let x = 1\nlet y = 2")
        XCTAssertEqual(converted.entities.first?.language, nil, "more than one word is code, not a language")
    }

    func testAWordWithNothingAfterItStaysCode() throws {
        // "```swift\n```" has no code to name a language for: the word is the code, as it was.
        XCTAssertNil(MarkdownConverter.fenceLanguage(of: "swift\n"))
        XCTAssertNil(MarkdownConverter.fenceLanguage(of: "swift\n\n  \n"))
        XCTAssertEqual(MarkdownConverter.fenceLanguage(of: "swift\nlet x = 1"), "swift")
        XCTAssertNil(MarkdownConverter.fenceLanguage(of: "\nlet x = 1"), "an empty opening line names nothing")
        XCTAssertNil(MarkdownConverter.fenceLanguage(of: "no spaces\nlet x = 1"))
        XCTAssertNil(MarkdownConverter.fenceLanguage(of: "<script>\nlet x = 1"))
    }

    // MARK: Drafts

    func testALanguageSurvivesASavedDraft() {
        let text = "look\nlet x = 1\nlet y = 2\nbye"
        let entities = [block("swift", 19, offset: 5)]
        let kept = MarkdownConverter.markdown(text: text, entities: entities)
        XCTAssertEqual(kept, "look\n```swift\nlet x = 1\nlet y = 2\n```\nbye")
        let back = MarkdownConverter.restoredDraft(kept)
        XCTAssertEqual(back.text, text)
        XCTAssertEqual(back.entities, entities)
    }

    // MARK: Messages

    func testTheCodeTagsClassNamesTheLanguage() {
        let rich = RichTextHTML.parse(html: #"look<pre><code class="language-swift">let x = 1</code></pre>done"#, fallback: "")
        XCTAssertEqual(rich.text, "look\nlet x = 1\ndone")
        XCTAssertEqual(rich.entities, [block("swift", 9, offset: 5)])
        let other = RichTextHTML.parse(html: #"<pre><code class="hljs lang-go">x</code></pre>"#, fallback: "")
        XCTAssertEqual(other.entities, [block("go", 1)])
    }

    func testAClassThatIsNotALanguageNameIsIgnored() {
        for html in [
            #"<pre><code>x</code></pre>"#,
            #"<pre><code class="highlight">x</code></pre>"#,
            #"<pre><code class="language-">x</code></pre>"#,
            #"<pre><code class="language-a&quot;b">x</code></pre>"#,
            #"<pre><code class="language-\#(String(repeating: "a", count: 33))">x</code></pre>"#,
        ] {
            XCTAssertEqual(RichTextHTML.parse(html: html, fallback: "").entities, [block(nil, 1)], html)
        }
    }

    func testLanguageOnlyBelongsToCodeBlocks() {
        let rich = RichTextHTML.parse(html: #"a <code class="language-swift">x</code> b"#, fallback: "")
        XCTAssertEqual(rich.entities.map(\.language), [nil], "inline code names no language")
    }

    func testTheLayoutCarriesTheLanguage() throws {
        let rich = RichText(text: "look\nlet x = 1\nlet y = 2\nbye", entities: [block("swift", 19, offset: 5)])
        let blocks = RichTextLayout.blocks(of: rich)
        XCTAssertEqual(blocks.map(\.kind), [.paragraph, .code, .paragraph])
        XCTAssertEqual(blocks.map(\.language), [nil, "swift", nil])
        let plain = RichText(text: "let x = 1", entities: [block(nil, 9)])
        XCTAssertNil(RichTextLayout.blocks(of: plain).first?.language)
    }

    // MARK: The wire

    func testTheLanguageIsSentWhenThereIsOne() throws {
        let sent = try JSONEncoder().encode(block("swift", 4))
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: sent) as? [String: Any])
        XCTAssertEqual(object["language"] as? String, "swift")
        let bare = try JSONEncoder().encode(block(nil, 4))
        XCTAssertNil((try XCTUnwrap(JSONSerialization.jsonObject(with: bare) as? [String: Any]))["language"])
        let empty = try JSONEncoder().encode(block("", 4))
        XCTAssertNil((try XCTUnwrap(JSONSerialization.jsonObject(with: empty) as? [String: Any]))["language"])
        XCTAssertEqual(try JSONDecoder().decode(TextEntity.self, from: sent), block("swift", 4))
    }
}
