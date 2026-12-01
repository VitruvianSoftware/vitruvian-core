# SyntaxHighlight

## What it gives you

A small syntax highlighter for the fenced code blocks in chat replies and messages. `SyntaxHighlighter.highlight(code:language:)` returns the code as a coloured `AttributedString` for SwiftUI (`Text(...)`), and `SyntaxHighlighter.tokens(code:language:)` returns the tokens themselves (keyword, string, comment, number, type, key, variable, and the added, removed and meta lines of a diff) with their UTF-16 ranges, for views that draw text another way. Colours come in a light and a dark shade and follow the window's appearance.

It knows Swift, JavaScript and TypeScript, Go, Kotlin, Rust, the C family and Java, Python, shell, JSON, YAML and TOML, and diffs. For any other language, the code comes back unchanged and uncoloured. It reads tokens with regular expressions, not a grammar, so it can be wrong at the edges; it is only ever colour, and the text it returns is always the text it was given.

`SyntaxHighlighter.isShell(_:)` says whether a fence's language is a shell, for callers that offer to run those blocks.

## When to use it

- Showing a fenced code block (a ```` ```swift ```` fence) in a macOS Swift app.

## When not to use it

- Where the exact grammar matters (folding, refactoring, linting). It is a colouring aid, not a parser.
- Other platforms. It draws its colours with AppKit (`NSColor`).

## Example

From `apps/desktop/vitruvian-code/macos/Sources/VitruvianCodeUI/VitruvianCodeCodeBlocks.swift`:

```swift
import SyntaxHighlight
// …
Text(SyntaxHighlighter.highlight(code: bodyText, language: language))
```

## Depend on it

`//packages/syntax-highlight:SyntaxHighlight`

Vitruvian Code's standalone mirror builds with SwiftPM, so it carries a copy of this folder (`syntax-highlight/` beside `macos/`) and `Package.swift` here lists the same target as `BUILD`. A source file added to the folder is built by both or by neither.

## Constraints

- Apple/macOS toolchain only (`APPLE_TOOLCHAIN_ONLY`); build with `--config=macos-app`.
- Foundation, AppKit and SwiftUI only; no third-party dependencies.
- Swift 6 language mode.
