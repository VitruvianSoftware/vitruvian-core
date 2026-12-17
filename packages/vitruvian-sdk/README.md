# vitruvian-sdk

## What it gives you

The JSON-RPC extension protocol, schemas, conformance suite (`conformance`), CLI (`vitruvian-tool`), and multi-language tool kits (`VitruvianToolKit` / `VitruvianToolProtocol` in Swift, `go/toolkit` in Go, `vitruvian-tool-kit` in Rust and Python, and `@vitruviansoftware/tool-kit` in TypeScript) for building external tools and Dynamic Island panels for Vitruvian Atrium.

## When to use it

- Building a Vitruvian Atrium extension in Swift, Go, Rust, Python, or TypeScript (such as `apps/extensions/atrium/vitruvian-github` or `apps/extensions/atrium/vitruvian-tv`).
- Validating an extension folder or running the protocol conformance harness against a built tool.

## When not to use it

- Building standalone macOS menu-bar apps or Antigravity/Claude Code/OpenCode plugins that do not run as Vitruvian Atrium child processes.

## Example

From `apps/extensions/atrium/vitruvian-github/Sources/github-tool/main.swift:8-56`:

```swift
import Foundation
import GitHubToolCore
import VitruvianToolKit
import VitruvianToolProtocol
// …
final class KitHost: ToolHost {
    var app: App?
    var panels: [String: Panel] = [:]
    // …
    func status(_ status: IslandStatus) {
        do {
            try app?.status(status.state, text: status.text, icon: status.icon, activity: status.activity)
        } catch {
            app?.log("the app did not take the status: \(error)")
            GitHubToolTelemetry.capture(error: error, tags: ["component": "kit_host", "action": "status"])
        }
    }
    // …
}
```

## Depend on it

- Swift: `//packages/vitruvian-sdk:VitruvianToolKit`, `//packages/vitruvian-sdk:VitruvianToolProtocol`
- Go: `//packages/vitruvian-sdk/go/toolkit:toolkit`
- Rust: `//packages/vitruvian-sdk/kits/rust:vitruvian_tool_kit`
- Python: `//packages/vitruvian-sdk:vitruvian_tool_kit`
- TypeScript: `//packages/vitruvian-sdk/kits/typescript:tool-kit-typescript`

## Constraints

- MIT licensed; Vitruvian Atrium (which links `VitruvianToolProtocol`) is GPL-3.0-or-later, so nothing from `apps/desktop/vitruvian-atrium` may ever be copied into this package.
- `BUILD` and `Package.swift` must mirror each other target for target; Swift targets require `--config=macos-app` on macOS (`APPLE_TOOLCHAIN_ONLY`).
- Go kit (`go/toolkit`) is pinned to Go 1.22 (`go_kit_vet_test`); Python kit must run on macOS `/usr/bin/python3` (Python 3.9+, `python_kit_apple_python_test`).
- After editing `Sources/VitruvianToolProtocol`, re-pin Atrium (`bazel run //apps/desktop/vitruvian-atrium:pin_tool_protocol`).

What you build a Vitruvian tool against.

A tool is a separate program, in any language, that Vitruvian Atrium
starts and talks to in JSON over the program's standard input and output. It
adds commands to the app: to the command bar, the radial menu, the Quick
panel, and as shortcuts. A tool of protocol 2 can also show a page of its
own: in the Dynamic Island, in its detail in Settings, and in a window. It
describes the page in blocks and the app draws it, or it brings a web page
from its own folder. It can show a small status mark on the closed island,
with a few words or a running count of seconds beside it, and offer a choice
among fixed options as a pop-up menu: as a setting, or on a page. A page can
also hold chips, options any number of which are on at once, and divide
itself into sections, with help under its controls.

**A tool is trusted like an app.** It runs as you, with every permission
Vitruvian Atrium has. The app does not limit or check what it does.

**The app adds a tool from a folder**, on Settings › Extensions, with "Add
from Folder…". The person picks the folder and agrees on one sheet.

**To write a tool, read [`docs/writing-a-tool.md`](docs/writing-a-tool.md).**
It gets you from nothing to a working tool in ten minutes, and then covers
the manifest, every message, the limits, and how to find out why a tool does
not work.

| Folder | What it is |
|---|---|
| [`docs/`](docs/writing-a-tool.md) | The guide for a tool's author. Its examples are tested. |
| [`protocol/`](protocol/README.md) | The protocol, versions 1 and 2: the manifest and every message as JSON Schema, a table of the messages (`methods.json`), and examples. The source of truth. |
| `samples/` | Twelve tools: `hello-python`, in plain Python with nothing else; `hello-swift`, `hello-typescript`, `hello-python-kit`, `hello-go` and `hello-rust`, each written with its kit; `hello-panel-swift`, `hello-panel-typescript`, `hello-panel-python`, `hello-panel-go` and `hello-panel-rust`, a counter in the island drawn from blocks, with a status on the closed island and a pop-up menu to pick it, and on Vitruvian Atrium 3.50 a second menu for a few words beside the mark; `front-window`, which reads the title of the window in front by asking macOS itself. |
| `Sources/VitruvianToolKit` | A Swift library to write a tool with: declare commands and panels, handle them, call the app, write a page as its blocks. |
| `kits/` | The same, for TypeScript (`@vitruviansoftware/tool-kit`, npm) and Python (`vitruvian-tool-kit`, PyPI). Their types are written from the schemas by `//tools/sdk-codegen`, and a test fails when they are not what it writes. |
| `go/` | The same kit in Go, module `github.com/VitruvianSoftware/vitruvian-sdk/go`, package `toolkit`. Go 1.22 or later, standard library only. |
| `kits/rust` | The same kit in Rust, crate `vitruvian-tool-kit`. Rust 1.98 or later; `serde` and `serde_json`. |
| `Sources/vitruvian-tool` | A command: `init` starts a new tool from a sample, `validate` reads a folder the way the app will, `run` plays the app's side in a terminal. `Sources/VitruvianToolCLI` is what it is made of. |
| `Sources/VitruvianToolProtocol` | The protocol as Swift types: the messages, one message per line, the manifest file and its rules. The app links this module. |
| `conformance/` | A script that plays the app's side to your tool in seven scripted checks, and the two smallest tools that pass it: `reference-tool`, which speaks protocol 1 and has one command, and `reference-tool-2`, the same tool in protocol 2 with one panel, a line of text and a button. Both are plain Python with nothing else. |
| `vendor/vitruvian-pycompat/` | (Public mirror only.) Standard-library-only, MIT-licensed Python 3.12 compatibility crate used by `conformance/`, synced automatically from `vitruvian-core`. |
| `.github/workflows/` | The CI and the release of [VitruvianSoftware/vitruvian-sdk](https://github.com/VitruvianSoftware/vitruvian-sdk). They run only there. |

## Getting it

This folder is published, on every change, to
[VitruvianSoftware/vitruvian-sdk](https://github.com/VitruvianSoftware/vitruvian-sdk),
with a tagged release for each version. In the public `vitruvian-sdk` mirror,
`vendor/vitruvian-pycompat/` is exported automatically from
`packages/pycompat/vitruvian-pycompat` on every change and must not be edited
directly in the mirror.

- **The command, with Homebrew**, which builds it from source on your Mac.
  Trust our tap once (Homebrew 7 refuses to load anything from an untrusted
  third-party tap), then install by full name:
  `brew tap vitruviansoftware/tap && brew trust vitruviansoftware/tap && brew install vitruviansoftware/tap/vitruvian-tool`.
- **The command, downloaded**: `vitruvian-tool-X.Y.Z-macos.tar.gz` from a
  [release](https://github.com/VitruvianSoftware/vitruvian-sdk/releases), one
  program for Apple silicon and Intel, with its `.sha256`. It is signed ad
  hoc, not with an Apple Developer ID, so macOS will not open a copy a
  browser downloaded until you clear the mark once:
  `xattr -d com.apple.quarantine vitruvian-tool`. The guide says how, and why.
- **The Swift package**: `https://github.com/VitruvianSoftware/vitruvian-sdk`,
  by its version tags, with the products `VitruvianToolKit` and
  `VitruvianToolProtocol`. `vitruvian-tool init --template swift` writes a
  package that depends on it.
- **To read**: [vitruviansoftware.dev/tools](https://vitruviansoftware.dev/tools/),
  a copy of the guide, the protocol and the examples.

To change the SDK, or to see how a release is made: [`CONTRIBUTING.md`](CONTRIBUTING.md).

## The command

```sh
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- init ~/my-tool --id com.you.my-tool --name "My tool" --publisher "You"
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- validate ~/my-tool
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- run ~/my-tool
```

- **`init`** writes a new tool into a folder that is not there yet, or is
  empty, and nowhere else. It refuses a path that is a symbolic link, writes
  over nothing, and writes nothing when the app would refuse the id. `--template swift` writes
  a Swift package that uses the kit, from the published SDK at the version
  the command was built from; `--sdk packages/vitruvian-sdk` builds it
  against a checkout instead. `--template typescript` and
  `--template python-kit` write a tool that uses the TypeScript or the Python
  kit, at the version of this SDK.
- **`validate`** reads a folder the way the app does before it offers to add
  a tool, and says what the app would refuse it for. It starts nothing. The
  manifest's rules are the code the app itself links. The folder's rules (the program is
  in the folder and can be run, macOS has not quarantined it, the folder
  holds at most 256 MB and 10,000 things) are written again here, and
  `protocol/examples/folders.json` is tested from both sides to keep the two
  alike: 22 folders today. It cannot promise the rest: an older app may not
  know a service this one does, and the app refuses an id another tool
  already has, and a folder inside its own support folder.
- **`run`** starts the tool and prints what it asks for. It answers every
  request as done and does nothing on your Mac: nothing is shown, opened,
  copied, pasted, pressed or ended. No flag changes that. Every wait has a
  limit but the wait for you to type, and Control-C ends the tool. It is one
  run, not the app, and says so in its first line: every service the manifest
  lists is granted, and there is no idle stop, no restart after a crash and no
  flood count.

## The samples

`samples/hello-python` is a tool as it stands: add that folder to the app. A
Swift sample has to be built first:

```sh
bazel build --config=macos-app //packages/vitruvian-sdk:sample-folders
```

That leaves `bazel-bin/packages/vitruvian-sdk/built/hello-swift`,
`built/hello-panel-swift` and `built/front-window`, each with its manifest
and `bin/tool`. Those are the folders to add.

`hello-panel-swift` is a tool of protocol 2. Once it is added, the island's
Explore gallery has a section "Counter" with a
count, a button that adds to it and a field. Each press puts the count beside
the section, as a badge. Its detail in Settings has the switch "Count by two",
drawn by the app from the tool's own page. The page also has a pop-up menu,
"Status on the closed island": the tool starts at OK, a green tick beside
the agent mark on the closed island, and the menu picks among none, OK,
busy, needs attention and failed. The tool starts with the app, so its mark
lasts; the detail has a switch that hides it.

`hello-swift` declares two preferences with a title. Once the tool is
added, its detail in Settings lists "Counted so far" with a number field;
change it, run "Count one more", and the tool counts on from the new number
without being started again. "Count by" is a pop-up menu of One, Two and
Five: a text preference with `options`. On Vitruvian Atrium 3.46 and 3.47 it is a
text field holding the same text.

`front-window` needs the Accessibility permission of whoever starts it.
Started by Vitruvian Atrium, it has Vitruvian Atrium's. Nothing in this package asks for a
permission or grants one.

## Checking a tool

```sh
cargo run --manifest-path verification/Cargo.toml --bin conformance -- path/to/your-tool
```

Run it from this repository's root. It needs Rust 1.98 or later and no
crate from crates.io, and it does not need the app. In vitruvian-core it is
`bazel run //packages/vitruvian-sdk:conformance -- path/to/your-tool`. It starts
your tool's program in a folder of its own and checks seven things, in order.
The first failure stops the run.

| Check | What must happen |
|---|---|
| handshake | Your tool answers `initialize` first, with a version it was offered, 1 or 2, and its own version. |
| a command | Your first command is run and answered. |
| unknown | A command you do not have is answered with a failure. |
| a panel | For a tool of protocol 2: its first panel the app draws is opened and answered with a page; the page's first button is tapped and answered with another page, or with `open` naming one of its window panels or, on an app that names `ui.open.settings`, its settings panel; the panel is closed. Then each other panel the app draws is opened, answered with a page, and closed. An `open` that names a panel the manifest does not declare, or one the app would not open, fails the run. A page sent with `ui/render` for a panel the manifest does not declare fails the run, and so does any page a block or list row of which has an id that is not a name. |
| refusals | The command is run again with every request you make refused, and is still answered. |
| shutdown | After `shutdown` and the end of its input, your tool exits with 0 within two seconds. What it wrote on the way out is read to the end, and each line must be a message. |
| an older app | Your tool is started once more, by an app from before 3.48: its hello names no `features`, and a `ui/status` is answered with -32601. Your tool must still answer the hello, run its command, draw its panels and leave on `shutdown`. One that stops when it is refused, or sends `ui/status` more than five times after being refused, fails, and so does one any of whose pages sends that app chips, a heading with `section: true` or a control's `help`, or sends that app `notify/notice` or `ui/dock`. |

It exits with 0 when all seven pass. Against the reference tool of protocol
1, `conformance/reference-tool`, it prints:

```
ok       handshake: version 1, tool 0.1.0
ok       a command: hello: ran
ok       unknown: failure -32602
ok       a panel: the manifest declares no panel the app draws
ok       refusals: 1 refused
ok       shutdown: exited with 0
ok       an older app: answered the hello, ran hello and left with 0; it sent no ui/status
```

Against the reference tool of protocol 2, `conformance/reference-tool-2`,
the panel is opened and its button pressed, and the press is answered with
the next page:

```
ok       handshake: version 2, tool 0.1.0
ok       a command: hello: ran
ok       unknown: failure -32602
ok       a panel: hello: a page of 2 blocks, and a new page after a tap on press
ok       refusals: 1 refused
ok       shutdown: exited with 0
ok       an older app: answered the hello, ran hello, drew hello and left with 0; it sent no ui/status
```

While a command runs, the script answers your requests as the app would. A
service your manifest's `uses` does not list is refused with -32001. Its
hello names every feature this SDK knows, `ui.status`, `ui.choice`,
`preferences.options`, `ui.status.activity`, `ui.open.settings`, `ui.chips`,
`ui.sections`, `notify.notice`, `ui.slot`, `preferences.folder`, `ui.actions`,
`ui.messages`, `ui.richRows`, `ui.composer`, `ui.pinnedBars`,
`ui.messageMarkdown`, `ui.imagePreview` and `notify.notice.tap`, so a
tool that asks first shows its status, its words, its `choice`, its chips,
its sections and its notices here. A tool whose manifest declares a slot is
told where it is, with `ui/slot`, after the hello. A `ui/dock` from a tool
whose manifest declares no slot fails the run. A `ui/status` from a tool
whose manifest declares no status fails the run, and so does one with words
from a tool whose status does not say `"activity": true`: the app would draw
the mark and leave the words out. So does a `choice` block that breaks its
rules: an id, a value, and from 1 to 64 options with no two values alike; and
`chips` that break theirs: an id, and from 1 to 64 options, each on or off,
with no two values alike.

Every page is held to the app's rule for names, too. The id of each block,
of any kind, and of each row of a `list` must be ASCII letters, digits, `.`,
`-` and `_`, at most 128 of them, with no `.` at either end and no two
together. The app refuses a whole page that breaks it, and keeps the one it
had, so the script fails it and says which id and which rule:

```
NOT OK   a panel: the page of settings has block id 'installHook:claudeCode', which is not a valid name (ASCII letters, digits, '.', '-' and '_' only): Vitruvian Atrium refuses the whole page
```

Every line your tool writes must be one JSON-RPC 2.0 message of at most 1 MB.
The seventeen messages a tool may send must each carry their own params, of
the right kind: a `notify/hud` with no `message` fails the run.

- `--via PROGRAM` starts your program through another one, for example
  `--via python3` for a script that is not executable.
- `--expect-refusal` fails unless something was refused. Use it when your
  command calls the app, to be sure the refusal path ran.

From this repository the same script is
`bazel run //packages/vitruvian-sdk:conformance -- path/to/your-tool`.

The script holds your tool to the app's time limits: ten seconds to answer
the hello, two to answer anything after it, two to exit after `shutdown`.
They are the limits of a person's Mac. A test that runs the script on a
machine busy with builds and other tests can set
`VITRUVIAN_CONFORMANCE_TIME_SCALE` to a whole number from 1 to 10, and every
limit is that many times as long. A tool that never answers is still caught,
only later, and the failure says how long the script waited. Leave it unset
to check your tool against the app's own limits.

### What it does not check

Passing is not proof that the app will accept everything your tool does.

- **The params are checked against a table written by hand in the script**,
  not against the schemas. The schemas are the source of truth; if the two
  ever disagree, the schemas are right.
- **It does not check your manifest.** It reads the fields it needs from it.
  `protocol/manifest.schema.json` is what a manifest must satisfy.
- **It runs your first command only**, and has no check for a tool that
  floods the app or hangs outside an answer.
- **It opens each panel it draws once, and taps one button**, the first
  panel's first. It does not check a web panel, a page's every block, or how
  often a tool sends pages.
- **It has been proven against** the two reference tools, the samples,
  twelve broken copies of the reference tool of protocol 1, seven broken
  tools that draw and seventeen that set a status or draw a choice, chips, a
  section or help badly, each caught by the check meant for it.

## Working on the package

```sh
bazel test --config=macos-app //packages/vitruvian-sdk:VitruvianToolProtocolTests //packages/vitruvian-sdk:VitruvianToolKitTests //packages/vitruvian-sdk:VitruvianToolCLITests //packages/vitruvian-sdk:swift_samples_test //packages/vitruvian-sdk:init_test //packages/vitruvian-sdk:swift_template_test
bazel test //packages/vitruvian-sdk:protocol_examples_test //packages/vitruvian-sdk:conformance_test //packages/vitruvian-sdk:samples_test //packages/vitruvian-sdk:templates_in_sync_test //packages/vitruvian-sdk:guide_test //packages/vitruvian-sdk:release_version_test //packages/vitruvian-sdk:mirror_workflows_test //tools/sync-site-tools:in_sync_test
bazel test //packages/vitruvian-sdk/go/toolkit:toolkit_test //packages/vitruvian-sdk/kits/rust:all //packages/vitruvian-sdk:go_kit_vet_test //packages/vitruvian-sdk:go_sample_test //packages/vitruvian-sdk:rust_sample_test //tools/sdk-codegen:in_sync_test
```

The third line runs anywhere too: the Go and Rust kits' tests, each the
Swift kit's tests ported; the Go kit through `go vet` as a module of its
own, which holds it to Go 1.22; the two samples, built, against the
conformance script; and the generated types against the schemas. The Go and
Rust kits' types are written by `bazel run //tools/sdk-codegen`: after a
change to `protocol/`, run it and commit what it writes.

Go commands for the Go kit outside Bazel: run them with `GOWORK=off` from
`go/`. In the repository's workspace they would rewrite `go.work.sum`.

The first line needs a Mac: the Swift types against the example files, the
kit against a link made of two files, the command against folders and real
processes, the three Swift samples against the conformance script, what
`init` writes, and the Swift tool `init` writes, built. The second runs anywhere: the example files against the
schemas, the conformance script against the two reference tools, the Python sample,
the templates `init` holds against the samples they are copies of, every
example in the guide, the version in its three files, the mirror's workflows
(with bash, git and jq), and the website's copies of the guide, the protocol
and the samples. Together the first two tests keep the schemas and the
Swift types from drifting apart: see "Changing the protocol" in
[`protocol/README.md`](protocol/README.md).

Without Bazel, in this repository, the same checks that need no build run
with Cargo: `cargo test --manifest-path verification/Cargo.toml` runs the
conformance validator against the reference tools and the broken ones, the
examples against the schemas, every sample's manifest, the Python sample,
and the templates against the samples. `verification/Cargo.toml` says how
to run the rest.

After changing `samples/hello-python` or `samples/hello-swift`, run
`bazel run //packages/vitruvian-sdk:sync-templates`: `init` holds a copy of
each, and a test fails until the copy is the sample again.

`protocol/examples/folders.json` is read by this package's tests and by the
app's (`ToolFolderExamplesTests`). A rule about a tool's folder that changes
in the app changes there, and in `Sources/VitruvianToolCLI/FolderCheck.swift`.

On a Mac, building everything here also needs the flag:
`bazel build --config=macos-app //packages/vitruvian-sdk/...`.

`BUILD` and `Package.swift` describe the same targets and must be changed
together. CI builds with Bazel, with one exception: `swift_template_test`
starts a tool with `init --template swift`, runs the `build.sh` that wrote,
and holds `validate` and `run` to pass on the result. That is `swift build`
with the Mac's own Swift, against a copy of this package, so it builds the
kit and the protocol from `Package.swift` too. It builds no other target of
`Package.swift`. The mirror's own CI (`.github/workflows/ci.yml`) is what
runs `swift build` and `swift test` on every target, with the runner's
Xcode. Put through the conformance script, such a tool passed once, by hand
(Swift 6.4, 2026-10-12).

That test needs a Mac with Xcode and no network. It gives `swift build` a
home and a temporary folder of its own and deletes them. One thing it
cannot hold back: on Swift 6.4 a clean `swift build` leaves one empty
folder, `TemporaryDirectory.XXXXXX`, in the Mac's real temporary folder,
whatever the environment says. The test takes away the ones its own build
made: new since the test began, the test's user's, still for two seconds,
and holding nothing but an empty `.keep-directory`.

After changing a file under `Sources/VitruvianToolProtocol`, Vitruvian Atrium
must take the change too:
`bazel run //apps/desktop/vitruvian-atrium:pin_tool_protocol`, and a line in
`apps/desktop/vitruvian-atrium/UPSTREAM.md`. A test in the app's folder fails until
you do.

## Licence

MIT. See [`LICENSE`](LICENSE). Vitruvian Atrium, which links this package, is
GPL-3.0-or-later; nothing from the app's folder may be copied here.

## Interface
- Internal implementation components
- Subdirectory: [Sources](./Sources/README.md)
- Subdirectory: [conformance](./conformance/README.md)
- Subdirectory: [go](./go/README.md)
- Subdirectory: [samples](./samples/README.md)
- Subdirectory: [verification](./verification/README.md)

## Invariants
- None

## Side Effects
- None

## Verification
- Run: `bazel test //packages/vitruvian-sdk/...`
