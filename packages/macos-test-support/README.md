# MacTestSupport

## What it gives you

Two helpers for the tests of the macOS Swift apps, so each app stops keeping its own copy:

- `ScratchDefaults.suite(named:)` opens a UserDefaults suite that never lands in the account's real `~/Library/Preferences`. Under `bazel test`, //tools/swift-test-preferences already puts every suite under the test's `TEST_TMPDIR`; run any other way (`swift test`, Xcode), the suite goes to a folder of the test process's own under the temporary directory. (On 2026-11-02 some 56,000 leftover test suites in `~/Library/Preferences` had stopped macOS saving any app's settings.)
- `AppearanceSnapshot.render(_:width:height:into:prepare:_:)` draws a SwiftUI view through AppKit (an `NSHostingView` in a window that is never shown) to `<name>-light.png` and `<name>-dark.png`, and returns each image's file, size in points and size in pixels. AppKit controls (pickers, toggles, text views) come out as they do in the app, which `ImageRenderer` can't do. Before taking each picture, `render` settles AppKit layout with an early-exit loop (`AppearanceSnapshot.settle`) that stops once the main run loop goes quiet while still honoring timers due within the 0.1 s budget. `AppearanceSnapshot.outputDirectory(fallback:)` is Bazel's undeclared outputs folder, or a named folder under the temporary directory outside Bazel.

## When to use it

- A Swift test that needs its own UserDefaults suite. `bazel run //tools/conformance:check` fails a test that calls `UserDefaults(suiteName:)` itself.
- A view test that draws a SwiftUI view in light and dark mode, for a person to look at or for the test to measure.

## When not to use it

- App code. The target is `testonly`.
- Pixel-exact snapshot comparison. It writes PNGs and reports sizes; it keeps no reference images.

## Example

For example:

```swift
import MacTestSupport

let defaults = try XCTUnwrap(ScratchDefaults.suite(named: "dev.vitruvian.example.\(UUID())"))
let directory = AppearanceSnapshot.outputDirectory(fallback: "ExampleTests")
let images = try AppearanceSnapshot.render("greeting", width: 320, into: directory) { Text("Hello") }
XCTAssertEqual(images.map(\.points.width), [320, 320])
```

## Depend on it

`//packages/macos-test-support:MacTestSupport`

Vitruvian Code's and Vitruvian Courier's standalone mirrors build with SwiftPM, so each carries a copy of this folder (`macos-test-support/` beside `macos/` or `app/`, see `tools/copybara/copy.bara.sky`), and `Package.swift` here lists the same targets as `BUILD`.

## Constraints

- Apple/macOS toolchain only (`APPLE_TOOLCHAIN_ONLY`); build with `--config=macos-app`.
- Foundation, ObjectiveC, AppKit and SwiftUI only; no XCTest, so Swift Testing and XCTest suites can both use it.
- Swift 6 language mode.
- Vitruvian Atrium (GPL-3.0-or-later) keeps its own `ScratchDefaults.swift` and does not depend on this MIT package.
