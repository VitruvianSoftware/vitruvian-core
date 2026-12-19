# Writing a tool for Vitruvian Atrium

This is the guide for someone who wants to write a tool. It covers what a
tool is, how to write one in ten minutes, the manifest, every message, the
limits, how to add a tool to the app, and how to find out why one does not
work.

The exact statement of the protocol is [`../protocol/`](../protocol/README.md).
Where this page and the schemas there disagree, the schemas are right.

## What a tool is

A tool is a folder with two things in it: a file called `vitruvian-tool.json`
that says what the tool is, and a program. Vitruvian Atrium starts the
program when it is needed and talks to it in JSON, one message per line, over
the program's standard input and output. A tool adds commands to the app: to
the command bar, the radial menu, the Quick panel, and as shortcuts. It can be
written in any language.

**A tool can do anything Vitruvian Atrium can.** The app starts it as an ordinary
program. It runs as the person, with every permission Vitruvian Atrium has: if
Vitruvian Atrium may read the screen or control other apps, so may the tool, with no
prompt of its own. It can read the person's files and use the network. The app
does not limit or check what it does.

**The person agrees once.** They add a tool from a folder, by hand, after
reading one sheet that says exactly this. Nothing asks again, for any
command or any service. That is why there is no store of tools.

## Your first tool, in ten minutes

You need a Mac. Install the `vitruvian-tool` command with Homebrew, which
builds it from source on your Mac. Homebrew 7 refuses to load anything from a
third-party tap until you trust it, so trust ours once first:

```sh
brew tap vitruviansoftware/tap
brew trust vitruviansoftware/tap
brew install vitruviansoftware/tap/vitruvian-tool
vitruvian-tool --version
```

If an older `vitruvian-tool` never updates, `brew upgrade` is skipping the
untrusted tap without saying so:
`brew trust vitruviansoftware/tap && brew upgrade vitruviansoftware/tap/vitruvian-tool`.

Without Homebrew, download `vitruvian-tool-<version>-macos.tar.gz` and the
`.sha256` file beside it from the
[releases](https://github.com/VitruvianSoftware/vitruvian-sdk/releases), and
unpack it in the same folder:

```sh
shasum -a 256 -c vitruvian-tool-*-macos.tar.gz.sha256
tar -xzf vitruvian-tool-*-macos.tar.gz
xattr -d com.apple.quarantine vitruvian-tool
```

The last line is there because the program is signed ad hoc, not with an
Apple Developer ID. macOS marks a file a browser downloaded, and will not
open a program with that mark unless a Developer ID signed it. The line takes
the mark off that one file. Run it only when the checksum matched. Homebrew
needs none of this: what it builds on your Mac carries no mark.

In a checkout of the vitruvian-core repository, from its root, the same
command is:

```sh
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool --
```

### In Python, with nothing

```sh
vitruvian-tool init ~/my-tool --id com.you.my-tool --name "My tool" --publisher "You"
vitruvian-tool validate ~/my-tool
vitruvian-tool run ~/my-tool
```

`init` writes two files: the manifest, and `bin/tool.py`, a copy of the sample
in [`../samples/hello-python`](../samples/hello-python). It writes only in the
folder you name, and only when that folder is not there yet or is empty.
`validate` reads the folder the way the app will. `run` starts the tool and
plays the app's side in your terminal: type `hello` and Return, then `quit`.

`run` is not the app. When it starts a tool it prints one line, after the
word `note`, that says where it differs:

```text said=Sources/VitruvianToolCLI/Words.swift
This is not the app. Every service the manifest lists is granted, and nothing real is done. There is no idle stop, no restart after a crash and no flood count.
```

The first line of `bin/tool.py` is `#!/usr/bin/env python3`. In a terminal
that finds your Python. The app looks in fewer places: see
[What a tool must not assume](#what-a-tool-must-not-assume) before you add
the tool to the app.

The whole of the protocol, for a tool that asks the app for something, is this
function and the loop that calls it:

```python file=samples/hello-python/bin/tool.py
def ask(method, params):
    """Asks the app for something, and waits for its answer."""
    global asked
    asked += 1
    send({"jsonrpc": "2.0", "id": asked, "method": method, "params": params})
    while True:
        message = read()
        if message is None or message.get("method") == "shutdown":
            sys.exit(0)
        if "method" not in message and message.get("id") == asked:
            if "error" in message:
                raise Refused(message["error"])
            return message["result"]
        kept.append(message)
```

A command is then a few lines:

```python file=samples/hello-python/bin/tool.py
def copy_time():
    now = datetime.datetime.now().strftime("%H:%M:%S")
    ask("clipboard/writeText", {"text": now})
    ask("notify/hud", {"icon": "clock", "message": "Copied " + now})
```

To add a command: write its function, add it to `COMMANDS`, and add it to
`contributes.commands` in the manifest. If it calls a new service of the app,
add the service to `uses`.

### In Swift, with the kit

```sh
vitruvian-tool init ~/my-swift-tool --id com.you.my-swift-tool --name "My Swift tool" --publisher "You" --template swift
~/my-swift-tool/build.sh
vitruvian-tool validate ~/my-swift-tool/tool
vitruvian-tool run ~/my-swift-tool/tool
```

This writes a Swift package and, beside it, `tool/`: the folder you add to the
app. `build.sh` builds the package and copies the program into `tool/bin/`.
The package depends on the published SDK,
`https://github.com/VitruvianSoftware/vitruvian-sdk`, from the version that
`vitruvian-tool --version` prints, and its first build fetches it. To build
against a checkout of the SDK instead, add `--sdk` and the checkout's folder.

The whole tool is one file:

```swift file=samples/hello-swift/main.swift
import VitruvianToolKit

let tool = Tool(version: "0.1.0")

tool.command("hello") { app in
    try app.showMessage("Hello from a Swift tool", icon: "hand.wave")
}

tool.command("count") { app in
    // The step is saved as text. The options are how the app draws the
    // setting, not a rule on what is saved: an app before 3.48 draws a text
    // field, so anything may be there. What is no number counts as one.
    let step = Double(try app.value("step").stringValue ?? "") ?? 1
    let next = (try app.value("count").numberValue ?? 0) + step
    try app.setValue(.number(next), for: "count")
    try app.showMessage("Counted to \(Int(next))", icon: "number")
}

tool.run()
```

What the kit gives a handler:

| Call on `app` | Message | In `uses` |
|---|---|---|
| `showMessage(_:icon:)` | `notify/hud` | `notify` |
| `beep()` | `notify/beep` | `notify` |
| `open(_:)` | `open/url` | `open` |
| `clipboardText()` | `clipboard/readText` | `clipboard.read` |
| `setClipboardText(_:)` | `clipboard/writeText` | `clipboard.write` |
| `paste(_:)` | `keystrokes/paste` | `keystrokes` |
| `pressMenuItem(_:)` | `keystrokes/pressMenuItem` | `keystrokes` |
| `endProcess(pid:name:force:)` | `processes/terminate` | `processes` |
| `value(_:)`, `setValue(_:for:)` | `storage/get`, `storage/set` | `storage` |
| `setRunnable(_:)` | `commands/state` | |
| `log(_:)` | `log` | |
| `language`, `dataFolder` | what `initialize` said | |
| `render(_:)`, on a panel | `ui/render` | |
| `badge(count:dot:)`, on a panel | `ui/badge` | `notify` |
| `status(_:text:icon:)` | `ui/status` | |
| `showNotice(_:detail:icon:system:tap:)` | `notify/notice`, or `notify/hud` to an older app | `notify` |
| `dockToSlot()` | `ui/dock` | |
| `supports(_:)` | what `initialize` said the app has | |

Three rules of the kit:

- **A call can be refused.** It then throws the failure the app answered
  with, an `RPCErrorObject`. If your handler lets it through, the command is
  answered as refused. Throw `CommandRefused("why")` to refuse a command
  yourself.
- **The kit works on one thread**, the one that calls `run()`. A handler runs
  on it, and a call to the app waits on it for the answer, ten seconds at
  most. Do not use `tool` or `app` from another thread.
- **Never `print`.** Standard output is the link. Write to standard error,
  or call `app.log`.

To hear that the person changed a preference, set `tool.onPreferencesChanged`
before `run()`. It is handed the id and the new value of each preference that
changed. A tool that reads its preferences each time a command runs, as the
sample above does, needs no such handler.

The same goes for the app's language. `app.language` is always the current
one: the kit follows `language/changed` by itself. Set
`tool.onLanguageChanged` before `run()` only when your tool must do
something at that moment.

A tool that watches something, a service it polls or a folder it reads,
sets a timer before `run()`: `tool.every(seconds: 30) { app in … }`. The
handler runs on the kit's one thread, between messages: never while a
command or a panel's handler is running or waiting for the app, and not
before the app has said hello, so it may call the app like any handler. A
handler that runs late runs once, not again to catch up; an error it
throws goes to the tool's log and the timer goes on. Ask for a few seconds
at least.

A tool with a thread of its own, one that shows a window or waits on a
child process, hands work to the kit's thread with
`tool.waker.later { app in … }`, from any thread. The work runs on the
kit's thread as soon as it is between messages, after the hello, and may
call the app like any handler; an error it throws goes to the tool's log.
Nothing else of a `Tool` may be used from another thread.

### In TypeScript, with the kit

```sh
vitruvian-tool init ~/my-ts-tool --id com.you.my-ts-tool --name "My TypeScript tool" --publisher "You" --template typescript
cd ~/my-ts-tool && npm install
vitruvian-tool validate ~/my-ts-tool
vitruvian-tool run ~/my-ts-tool
```

This writes the manifest, `bin/tool.mjs`, `bin/tool` and a `package.json` that
depends on [`@vitruviansoftware/tool-kit`](../kits/typescript) at the version
of this SDK. `npm install` puts the kit in `node_modules/`, inside the tool's
folder, which is where it must be: the app runs the folder as it is, and
`node_modules/` goes with it. You need Node 20 or later.

There is no build step. The program is JavaScript that Node runs as it is,
and its first line, `// @ts-check`, has an editor check it against the kit's
types. The whole tool is one file:

```javascript file=samples/hello-typescript/bin/tool.mjs
import { Tool } from "@vitruviansoftware/tool-kit";

const tool = new Tool({ version: "0.1.0" });

tool.command("hello", (app) => {
  app.notify.hud({ icon: "hand.wave", message: "Hello from TypeScript" });
});

tool.command("count", (app) => {
  const next = Number(app.storage.get({ key: "count" }).value) + 1;
  app.storage.set({ key: "count", value: next });
  app.notify.hud({ icon: "number", message: `Counted to ${next}` });
});

tool.run();
```

The manifest names `bin/tool`, not the `.mjs` file. It is a two-line shell
script that starts Node, and it exists because the app starts a tool with a
`PATH` that has no `node` in it: see
[What a tool must not assume](#what-a-tool-must-not-assume). It looks in
Homebrew's two places and where the installer from nodejs.org puts Node; if
yours is elsewhere, say so in it.

### In Python, with the kit

```sh
vitruvian-tool init ~/my-py-tool --id com.you.my-py-tool --name "My Python tool" --publisher "You" --template python-kit
/usr/bin/python3 -m pip install --target ~/my-py-tool/lib -r ~/my-py-tool/requirements.txt
vitruvian-tool validate ~/my-py-tool
vitruvian-tool run ~/my-py-tool
```

This writes the manifest, `bin/tool.py`, and a `requirements.txt` that names
[`vitruvian-tool-kit`](../kits/python) at the version of this SDK. The kit is
installed into `lib/`, inside the tool's folder, with Apple's `python3`,
because that is the one the app finds. The kit needs Python 3.9 or later and
nothing but the standard library. The program puts `lib/` on its path, then:

```python file=samples/hello-python-kit/bin/tool.py
tool = Tool(version="0.1.0")


@tool.command("hello")
def hello(app):
    app.notify.hud(icon="hand.wave", message="Hello from a Python tool, with the kit")


@tool.command("count")
def count(app):
    # The step is saved as text. The options are how the app draws the
    # setting, not a rule on what is saved: an app before 3.48 draws a text
    # field, so anything may be there. What is no number counts as one.
    step = str(app.storage.get(key="step").value)
    counted = app.storage.get(key="count").value + (int(step) if step.isdigit() else 1)
    app.storage.set(key="count", value=counted)
    app.notify.hud(icon="number", message=f"Counted to {counted}")


tool.run()
```

The plain Python tool above needs no kit and no install, and stays the
quickest start. The kit is for a tool with more than a few commands.

### The TypeScript and Python kits

Both kits are the Swift kit's shape, with one difference: a call on `app` is
named after its message. `notify/hud` is `app.notify.hud`, `storage/get` is
`app.storage.get`, and `log` is `app.log`. In Python a name in two words is
written with an underscore: `clipboard/readText` is
`app.clipboard.read_text`. Each call takes the message's params, by name, and
returns what the answer carries. The types are made from the schemas, so the
list of calls is the list of messages a tool may send, above.

- **A call can be refused.** It then throws a `Refusal` (TypeScript) or raises
  one (Python), whose `code` is the failure's. If your handler lets it
  through, the command is answered as refused. Throw or raise
  `CommandRefused("why")` to refuse a command yourself.
- **One thread, and synchronous.** A call to the app waits for its answer,
  ten seconds at most, and returns it as a value. A handler must not be
  `async`: the kit refuses a command whose handler is.
- **Never write to standard output.** No `console.log`, no `print`. Write to
  standard error, or call `app.log`.
- **Two calls are the kit's own**, beside the ones named after messages:
  `app.supports(name)` says whether the app named a feature at hello, and
  `app.status(state, ...)` sets the tool's status on the closed island, and
  sends nothing to an app that does not have one. `app.ui.status(...)` is
  the bare message, sent whatever the app said. "A status on the closed
  island", below, has both in use.
- `app.language` and `app.dataFolder` (`app.data_folder` in Python) are what
  the app said at hello; `tool.onStart`, `tool.onPreferencesChanged` and
  `tool.onLanguageChanged` (`on_start`, and so on, in Python) are called as in
  Swift.

To work from a checkout of this repository before a release of the kit, add
`--sdk packages/vitruvian-sdk` to `init`. The Python kit is then copied from
the checkout into `lib/`, and the TypeScript tool's `package.json` names the
kit by its path: build it once with `npm run build` in
`packages/vitruvian-sdk/kits/typescript`, then use `npm install --install-links`
in the tool's folder, so that a copy of the kit, not a link, goes in it.

### In Go or Rust, with a kit

```sh
vitruvian-tool init ~/my-go-tool --id com.you.my-go-tool --name "My Go tool" --publisher "You" --template go
vitruvian-tool init ~/my-rust-tool --id com.you.my-rust-tool --name "My Rust tool" --publisher "You" --template rust
~/my-go-tool/build.sh
vitruvian-tool validate ~/my-go-tool/tool
vitruvian-tool run ~/my-go-tool/tool
```

Each writes a program and, beside it, `tool/`: the folder you add to the
app. `build.sh` builds the program, with `go build` or `cargo build`, and
puts it in `tool/bin/`. The Go module requires
`github.com/VitruvianSoftware/vitruvian-sdk/go` and the Rust package
`vitruvian-tool-kit`, each at the version of the `vitruvian-tool` you ran,
so the first build fetches the kit. With `--sdk packages/vitruvian-sdk` the
tool builds against the kit in this repository instead, and fetches
nothing for Go.

The Go kit needs Go 1.22 or later and nothing outside Go's standard library.
The Rust kit needs Rust 1.98 or later and two crates, `serde` and
`serde_json`: Rust has no JSON of its own. Either way the program is one
file with nothing to install beside it.

A Go tool is one file:

```go file=samples/hello-go/main.go
package main

import (
	"context"
	"fmt"

	"github.com/VitruvianSoftware/vitruvian-sdk/go/toolkit"
)

func main() {
	tool := toolkit.New("0.1.0")

	tool.Command("hello", func(ctx context.Context, app *toolkit.App) error {
		return app.Notify.HUD("Hello from a Go tool", "hand.wave")
	})

	tool.Command("count", func(ctx context.Context, app *toolkit.App) error {
		saved, err := app.Storage.Get("count")
		if err != nil {
			return err
		}
		next, _ := saved.(float64)
		next++
		if err := app.Storage.Set("count", next); err != nil {
			return err
		}
		return app.Notify.HUD(fmt.Sprintf("Counted to %d", int(next)), "number")
	})

	tool.Run()
}
```

A Rust tool is one file too:

```rust file=samples/hello-rust/src/main.rs
use vitruvian_tool_kit::Tool;

fn main() {
    let mut tool = Tool::new("0.1.0");

    tool.command("hello", |app| {
        app.notify().hud("Hello from a Rust tool", "hand.wave")
    });

    tool.command("count", |app| {
        let next = app.storage().get("count")?.as_f64().unwrap_or(0.0) + 1.0;
        app.storage().set("count", next)?;
        app.notify().hud(&format!("Counted to {next}"), "number")
    });

    tool.run();
}
```

The calls are the Swift kit's, grouped by the service they need:

| In Go | In Rust | Message | In `uses` |
|---|---|---|---|
| `app.Notify.HUD` | `app.notify().hud` | `notify/hud` | `notify` |
| `app.Notify.Beep` | `app.notify().beep` | `notify/beep` | `notify` |
| `app.Open.URL` | `app.open().url` | `open/url` | `open` |
| `app.Clipboard.ReadText` | `app.clipboard().read_text` | `clipboard/readText` | `clipboard.read` |
| `app.Clipboard.WriteText` | `app.clipboard().write_text` | `clipboard/writeText` | `clipboard.write` |
| `app.Keystrokes.Paste` | `app.keystrokes().paste` | `keystrokes/paste` | `keystrokes` |
| `app.Keystrokes.PressMenuItem` | `app.keystrokes().press_menu_item` | `keystrokes/pressMenuItem` | `keystrokes` |
| `app.Processes.Terminate` | `app.processes().terminate` | `processes/terminate` | `processes` |
| `app.Storage.Get`, `app.Storage.Set` | `app.storage().get`, `app.storage().set` | `storage/get`, `storage/set` | `storage` |
| `app.SetRunnable` | `app.set_runnable` | `commands/state` | |
| `app.Log` | `app.log` | `log` | |
| `app.UI.Badge` | `app.ui().badge` | `ui/badge` | `notify` |
| `app.UI.Status` | `app.ui().status` | `ui/status` | |
| `app.Notify.ShowNotice`, `app.Notify.ShowNoticeWithTap` | `app.show_notice`, `app.show_notice_with_tap` | `notify/notice`, or `notify/hud` to an older app | `notify` |
| `app.UI.DockToSlot` | `app.dock_to_slot` | `ui/dock` | |
| `app.Supports` | `app.supports` | what `initialize` said the app has | |

The three rules of the Swift kit hold for both. **A call can be refused**:
it returns the app's failure, a `*toolkit.Error` in Go and
`ToolError::App` in Rust, and a handler that returns it has its command
answered as refused; return `toolkit.Refuse("why")` or
`Err(ToolError::refused("why"))` to refuse a command yourself. **Handlers
run one at a time**, on the thread that called `Run` or `run`, and a call
waits there for its answer, ten seconds at most; one more thread reads
standard input, and what comes while a handler waits is handled after it.
**Never print to standard output**: it is the link.

In Go a handler is also handed a `context.Context`. It is done once the
app has said goodbye or gone away: a handler that works for long without
calling the app should watch it. `tool.OnPreferencesChanged` and
`tool.OnLanguageChanged`, in Rust `tool.on_preferences_changed` and
`tool.on_language_changed`, are the Swift kit's hooks.

For the two samples, build their folders with Bazel:

```sh
bazel build //packages/vitruvian-sdk:native-sample-folders
```

They are then in `bazel-bin/packages/vitruvian-sdk/built/`.

### A tool that does not ask the app

A tool may do anything itself. [`../samples/front-window`](../samples/front-window)
reads the title of the window in front by asking macOS, through
Accessibility. The protocol has no message for that, and the tool needs none:

```swift file=samples/front-window/main.swift
func frontWindowTitle() throws -> String {
    guard let front = frontApp() else { throw refused("no app is in front") }
    AXUIElementSetMessagingTimeout(front, 1)
    guard let window = element(attribute(front, kAXFocusedWindowAttribute)),
          let title = attribute(window, kAXTitleAttribute) as? String
    else { throw refused("the app in front has no window with a title") }
    return title
}
```

Started by Vitruvian Atrium, it works once Vitruvian Atrium has Accessibility, with no
prompt of its own. Started from a terminal that lacks Accessibility, it
refuses its command and says why.

## The manifest, field by field

```json manifest
{
  "id": "com.acme.deploys",
  "name": { "en": "Deploys", "fr": "Déploiements" },
  "description": { "en": "Copies the address of your latest deploy." },
  "version": "1.2.0",
  "protocol": "1",
  "publisher": "Acme",
  "license": "MIT",
  "icon": "shippingbox",
  "uses": ["clipboard.write", "notify", "storage"],
  "contributes": {
    "commands": [
      {
        "id": "copyLatest",
        "title": { "en": "Copy latest deploy" },
        "icon": "link",
        "surfaces": ["commandBar", "radial", "shortcut"]
      }
    ]
  },
  "preferences": [
    { "id": "project", "title": { "en": "Project" }, "type": "string", "default": "" }
  ],
  "activation": ["onCommand"],
  "runtime": { "kind": "external", "exec": "bin/deploys" }
}
```

| Field | Needed | What it is |
|---|---|---|
| `id` | yes | The tool's name to the app. Letters, digits, dots, hyphens and underscores, at most 128 characters, **with a dot**: `com.you.tool`. An id with no dot is one of the app's own tools and is refused. |
| `name` | yes | What the person sees. A map from a language tag to text. `en` is required. |
| `description` | no | One sentence, shown on the sheet. A map of languages, like `name`. |
| `version` | yes | Your own version, as text. Shown on the sheet, and again when the tool is updated. |
| `protocol` | yes | `"1"`, or `"2"` for a tool that draws. Version 2 adds `panels` and changes nothing else. |
| `publisher` | yes | Who made it. Shown beside the name. |
| `license` | no | Text. Not shown yet. |
| `icon` | no | An SF Symbol name. One the Mac does not have, or none, draws as a puzzle piece. |
| `uses` | no | The app services the tool calls: `notify`, `open`, `clipboard.read`, `clipboard.write`, `keystrokes`, `processes`, `storage`. A request for a service that is not listed is refused. **It is not a list of what the tool may do**: a tool may do anything. |
| `contributes` | no | Holds `commands`: at most 32. Each has an `id`, a `title` (a map of languages), an optional `icon`, and `surfaces`: where it is offered, any of `commandBar`, `radial`, `quickPanel`, `shortcut`. `quickPanel` is the island's Tools grid, and it is only for tools that have no island page of their own. If your tool has a panel (protocol 2, below), the app ignores `quickPanel` on its commands: they still appear on the other surfaces they ask for, so put the action on a button in your panel instead. In protocol 2 it may hold `panels` too: "Drawing", below. And `status`, `{ "placement": "island" }`: the tool shows a small status mark on the closed island, which it sets with `ui/status`. `island` is the only placement. Without it the app refuses `ui/status`. `status` may also say `"activity": true`: the status may carry a few words for the closed island, and the sheet that asks before the tool is added says so. Without it the app leaves the words out. And `slot`, `{ "placement": "agents" }`: the tool is drawn in a slot the app keeps for it, the Chat tab of the island's Agents page. The app tells the tool where the slot is with `ui/slot`, and the tool asks the app to show it with `ui/dock`. `agents` is the only placement. Without it the app refuses `ui/dock`. |
| `preferences` | no | At most 32 values the app keeps for the tool. Each is `{ id, title, type, default }`; `type` is `string`, `boolean`, `integer` or `number`, and the default is of that type. `title` may be left out. It is what the setting is called to the person: a map of languages, like `name`, of at most 60 characters each, with no line break. A preference with a title is shown in the tool's detail in Settings, where the person can change it: a switch for `boolean`, a text field for `string`, a number field for `integer` and `number`. A preference with no title is the tool's alone and is never shown to the person. A `string` preference may carry `options`: from 1 to 64 of `{ value, title }`, and the app then draws a pop-up menu in place of the text field. A `value` is text of at most 128 characters, with no line break, and may be empty; no two options share one; the default is one of them. A `title` is a map of languages held to what the preference's own title is. A `string` preference may also carry `"picker": "folder"`: the app draws a Choose… button beside the text field, which opens a panel to pick a folder and saves its path. The tool reads and writes any of them with `storage/get` and `storage/set`. |
| `activation` | no | `onCommand` (the default): started the first time one of its commands runs, stopped after two minutes with nothing asked of it. `onLaunch`: started with the app and kept running. |
| `runtime` | yes | `kind` is `"external"`. `exec` is the program, as a path inside the folder. |

- **Text in several languages** is looked up by the app's language: its own
  entry (`pt-BR`), else the language without the region (`pt`), else English.
  The app shows your words as you wrote them and never translates them.
- **A field the app does not know is ignored.** A service, a surface, a
  preference type or an activation it does not know refuses the whole tool,
  and the reason names it.
- **A preference's `title` is newer than the rest of the manifest.** An app
  from before it ignores the field, as it ignores any field it does not
  know: the tool is added and runs there as before, and the person is shown
  no setting. The manifest has no field for the oldest app a tool needs, and
  a title needs none.
- **`options` and `status` are newer still**, from Vitruvian Atrium 3.48. An app
  from before them ignores both fields: a preference with options is a text
  field there, holding the same text, and the tool shows no status. So the
  options are how the app draws, never a rule on the value: the app keeps a
  saved value that is no option's and shows it as written.
- **`slot` and `picker` are newer again.** An app that does not name
  `ui.slot` or `preferences.folder` ignores them: the tool runs there with
  no slot, and the setting is a plain text field.
- **Never write a preference `type` the table above does not list.** A list
  of choices is `"type": "string"` with `options`. A type an app does not
  know refuses the whole tool, on every app released so far.
- **The file is at most 65,536 bytes.**

## Every message

A message is one line of JSON-RPC 2.0. A **request** has an `id` and is
answered, with a result or a failure that carries the same `id`. A **notice**
has no `id` and is not answered. A request that was simply done is answered
with `{}`.

### What the app sends

`initialize` is always first. Answer it before you send anything else. You
have ten seconds; for everything after it, two.

```json message
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersions":["1","2"],"language":"en-US","dataFolder":"/Users/you/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/com.acme.deploys","features":["ui.status","ui.choice","preferences.options","ui.status.activity","ui.open.settings"]}}
{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"1","toolVersion":"1.2.0"}}
```

`features` names what this app has beyond the first release of the protocol
version: `ui.status` (the `ui/status` request), `ui.choice` (the `choice`
block), `preferences.options` (a preference's `options`, drawn as a
menu), `ui.status.activity` (a status's `activity` and `since`, drawn
beside the mark), `ui.open.settings` (an answer's `open` may name your
settings panel), `ui.chips` (the `chips` block), `ui.sections` (a
heading's `section`, and a control's `help`), `ui.actions` (the `actions`
block), `ui.messages` (the `message` block and `scrollToBottom`), `ui.richRows`
(row `avatar`, `badge`, and `emphasis`), `ui.composer` (a field's
`submitTitle`, `submitIcon`, and `clearOnSubmit`), `ui.pinnedBars` (a page's
`header` and `footer`, pinned above and below the blocks that scroll),
`ui.messageMarkdown` (a message's `markdown`), `ui.imagePreview` (a
message's `image` and `imageAlt`, a `tap` on a picture, and an answer's
`preview`), and `notify.notice.tap` (a notice's `tap`). Vitruvian Atrium 3.48 and later send
it; 3.48 and 3.49 name the first three, 3.50 to 3.57 the first four, and
3.58 and later at least the first five. An older app sends no `features` at
all, and has none of them. Ignore a name you do not know.

`command/run` runs a command, named by the id the manifest gives it. Answer
`{}` when it ran, or failure -32010 when you will not run it.

```json message
{"jsonrpc":"2.0","id":2,"method":"command/run","params":{"command":"copyLatest"}}
{"jsonrpc":"2.0","id":2,"result":{}}
```

```json message
{"jsonrpc":"2.0","id":3,"method":"command/run","params":{"command":"copyLatest"}}
{"jsonrpc":"2.0","id":3,"error":{"code":-32010,"message":"no deploy yet"}}
```

`preferences/changed` is a notice: the person changed one of your preferences
in the tool's detail in Settings. It carries the id and the new value of each
preference that changed; today that is one at a time. It is sent only to a
tool that is running and has answered `initialize`. A tool that is not
running is not started for it, and reads the value with `storage/get` when it
next starts. What your own `storage/set` saved is not sent back to you.

`language/changed` is a notice too: the person changed the app's language in
Settings. It carries the new language as a tag, the same kind `initialize`
carries. Like `preferences/changed` it is sent only to a tool that is
running and has answered `initialize`, once for each change. A tool that is
not running is not started for it: `initialize` tells it the language when
it next starts. An app from before 2026-10-12 never sent it, so a tool
there learns the language only when it starts.

```json message
{"jsonrpc":"2.0","method":"preferences/changed","params":{"values":{"project":"web"}}}
{"jsonrpc":"2.0","method":"language/changed","params":{"language":"fr"}}
```

`shutdown` means stop. The app then closes your input. Exit with 0 within two
seconds.

```json message
{"jsonrpc":"2.0","method":"shutdown"}
```

### What a tool sends

`commands/state` says which commands can run now. It carries the whole list
every time. Until you send one, all of them can. `log` writes a line to the
tool's log.

```json message
{"jsonrpc":"2.0","method":"commands/state","params":{"runnable":["copyLatest"]}}
{"jsonrpc":"2.0","method":"log","params":{"message":"fetched 3 deploys"}}
```

Everything else is a request, so the app can refuse it. You pick the `id`.

```json message
{"jsonrpc":"2.0","id":"a","method":"notify/hud","params":{"icon":"link","message":"Copied the address"}}
{"jsonrpc":"2.0","id":"a","result":{}}
```

```json message
{"jsonrpc":"2.0","id":"b","method":"notify/beep"}
{"jsonrpc":"2.0","id":"b","result":{}}
```

```json message
{"jsonrpc":"2.0","id":"c","method":"open/url","params":{"url":"https://example.com/deploys/41"}}
{"jsonrpc":"2.0","id":"c","result":{"opened":true}}
```

`clipboard/readText` leaves `text` out when the clipboard holds no text.

```json message
{"jsonrpc":"2.0","id":"d","method":"clipboard/readText"}
{"jsonrpc":"2.0","id":"d","result":{"text":"what was copied"}}
```

```json message
{"jsonrpc":"2.0","id":"e","method":"clipboard/writeText","params":{"text":"https://example.com/deploys/41"}}
{"jsonrpc":"2.0","id":"e","result":{"written":true}}
```

```json message
{"jsonrpc":"2.0","id":"f","method":"keystrokes/paste","params":{"text":"pasted into the app in front"}}
{"jsonrpc":"2.0","id":"f","result":{}}
```

`keystrokes/pressMenuItem` takes a list of key equivalents, and presses the
menu item of the app in front that has one of them. Command is always part of
an equivalent; `modifiers` names what is held with it.

```json message
{"jsonrpc":"2.0","id":"g","method":"keystrokes/pressMenuItem","params":{"equivalents":[{"character":"c","modifiers":[]},{"character":"c","modifiers":["shift"]}]}}
{"jsonrpc":"2.0","id":"g","result":{"pressed":true}}
```

`processes/terminate` ends a process with the app's checks. `force` true ends
it at once; false asks it to quit.

```json message
{"jsonrpc":"2.0","id":"h","method":"processes/terminate","params":{"pid":4242,"name":"node","force":false}}
{"jsonrpc":"2.0","id":"h","result":{}}
```

`storage/get` and `storage/set` read and write a preference the manifest
declares, by its id. A value is text, yes or no, or a number. Text is at most
4,096 characters: a longer one is answered with failure -32602, and nothing
is saved.

```json message
{"jsonrpc":"2.0","id":"i","method":"storage/get","params":{"key":"project"}}
{"jsonrpc":"2.0","id":"i","result":{"value":"web"}}
```

```json message
{"jsonrpc":"2.0","id":"j","method":"storage/set","params":{"key":"project","value":"api"}}
{"jsonrpc":"2.0","id":"j","result":{}}
```

### What version 2 adds

Protocol 2 adds six messages, for a tool that draws: its manifest says
`"protocol": "2"` and lists `panels`. Nothing of version 1 changes, and a
tool that draws nothing never sees them. "Drawing", below, says how a tool
uses them.

`ui/open` asks for a panel's first page; `ui/event` says what the person did
in it, and the answer is the next page, or `keep`. `ui/close` says the panel
went away.

```json message
{"jsonrpc":"2.0","id":14,"method":"ui/open","params":{"panel":"deploys"}}
{"jsonrpc":"2.0","id":14,"result":{"tree":{"blocks":[{"type":"heading","text":"Today"},{"type":"button","id":"again","title":"Deploy again"}]}}}
{"jsonrpc":"2.0","id":15,"method":"ui/event","params":{"panel":"deploys","block":"again","event":"tap"}}
{"jsonrpc":"2.0","id":15,"result":{"keep":true}}
{"jsonrpc":"2.0","method":"ui/close","params":{"panel":"deploys"}}
```

`ui/render` sends a new page for a panel that is open, when the tool has
news. `ui/badge` puts a count or a dot beside the tool in the island; it needs
`notify` in `uses`.

```json message
{"jsonrpc":"2.0","method":"ui/render","params":{"panel":"deploys","tree":{"blocks":[{"type":"text","text":"Nothing deployed today."}]}}}
{"jsonrpc":"2.0","id":"l","method":"ui/badge","params":{"count":2}}
{"jsonrpc":"2.0","id":"l","result":{}}
```

`ui/status` sets the tool's status: a small mark the app draws on the closed
island. `state` is `none`, `ok`, `busy`, `attention` or `failure`. `text`, a
string or a map of languages, says what it means, for VoiceOver. `icon`, an
SF Symbol name, replaces the state's own glyph. It needs nothing in `uses`:
the manifest declares it, under `contributes.status`, and without that the
app answers failure -32602. Each one replaces the last, and the mark goes
when your program ends. An app before 3.48 answers failure -32601.

Two more fields put a few words beside the mark, when the manifest's
status says `"activity": true` and the app names `ui.status.activity`.
`activity`, a string or a map of languages, is the words: six characters or
fewer, and a number is best. `since` is a start time in Unix seconds: with
no `activity`, the app counts the seconds since then itself. Words from a
tool that did not declare them are left out, and the mark is drawn. An app
before 3.50 ignores both.

```json message
{"jsonrpc":"2.0","id":"m","method":"ui/status","params":{"state":"busy","icon":"arrow.triangle.branch","text":{"en":"Checks are running","fr":"Vérifications en cours"}}}
{"jsonrpc":"2.0","id":"m","result":{}}
{"jsonrpc":"2.0","id":"o","method":"ui/status","params":{"state":"busy","text":"Checks are running","activity":"3"}}
{"jsonrpc":"2.0","id":"o","result":{}}
{"jsonrpc":"2.0","id":"p","method":"ui/status","params":{"state":"busy","text":"Deploying","since":1760450400}}
{"jsonrpc":"2.0","id":"p","result":{}}
{"jsonrpc":"2.0","id":"n","method":"ui/status","params":{"state":"none"}}
{"jsonrpc":"2.0","id":"n","result":{}}
```

`notify/notice` shows a notice: an SF Symbol, a `title`, and an optional
`detail` under it, in the island. With `system` true the app also posts a
macOS notification. It needs `notify` in `uses`. An app that does not name
`notify.notice` answers failure -32601: send it `notify/hud` instead, which
every kit's call does for you.

```json message
{"jsonrpc":"2.0","id":"q","method":"notify/notice","params":{"icon":"checkmark.circle","title":"Claude finished","detail":"vitruvian-core: the tests pass","system":true}}
{"jsonrpc":"2.0","id":"q","result":{}}
```

A notice may also say what a click on its macOS notification does. `tap`
names a panel and a block. When the person clicks the notification, the app
sends `ui/event` with that panel and block and the event `tap`, as if the
block were pressed. It does so whether or not the panel is open, and draws
the answer's page only if it is. Only an app that names `notify.notice.tap`
does this; every kit leaves `tap` out for any other app.

```json message
{"jsonrpc":"2.0","id":"r","method":"notify/notice","params":{"icon":"bell","title":"Messages","detail":"Alice: are you coming?","system":true,"tap":{"panel":"remote","block":"open:1"}}}
{"jsonrpc":"2.0","id":"r","result":{}}
{"jsonrpc":"2.0","id":"s","method":"ui/event","params":{"panel":"remote","block":"open:1","event":"tap"}}
```

A tool whose manifest declares `contributes.slot` is drawn in a slot the
app keeps for it. `ui/slot`, a notice from the app, says where the slot is
each time it shows, moves or goes: with `visible` true, its rectangle in
screen points from the bottom left of the main screen; with `visible` false,
`popOut` says whether the person asked for the tool in a window of its own.
`ui/dock` asks the app to show the slot: it opens the island on it. It needs
nothing in `uses`, and without a slot in the manifest the app answers
failure -32602. Both come only from an app that names `ui.slot`.

```json message
{"jsonrpc":"2.0","method":"ui/slot","params":{"visible":true,"x":512,"y":640,"width":420,"height":300}}
{"jsonrpc":"2.0","method":"ui/slot","params":{"visible":false,"popOut":true}}
{"jsonrpc":"2.0","id":"r","method":"ui/dock"}
{"jsonrpc":"2.0","id":"r","result":{}}
```

### Being refused

Any request can be refused, at any time. Your tool must cope.

```json message
{"jsonrpc":"2.0","id":"k","method":"open/url","params":{"url":"https://example.com"}}
{"jsonrpc":"2.0","id":"k","error":{"code":-32001,"message":"not listed in uses","data":{"service":"open"}}}
```

| Code | Meaning |
|---|---|
| -32001 | The service is not in your manifest's `uses`. `data.service` names it. |
| -32002 | The tool is not installed, or is switched off. |
| -32003 | Vitruvian Atrium lacks a macOS permission the service needs. `data.permission` names it. |
| -32004 | Not available right now. |
| -32010 | Yours: you will not run the command. |
| -32601 | A method the other side does not know. |
| -32602 | Params that are not the message's own, a command you do not have, a preference the manifest does not declare, a value of the wrong kind, or text over 4,096 characters. |

## Drawing

A tool of protocol 2 can show the person a page of its own, in three places:
a page in the island's Explore gallery, a part of the tool's detail in Settings,
and a window. It describes the page as a list of blocks and the app draws
them, with its own controls, in the person's light or dark appearance and at
the island's small size. Or it brings a web page from its own folder, for
what blocks cannot carry. A tool of protocol 1 draws nothing and changes
nothing by staying one.

Each place is a panel, in the manifest:

```json manifest
{
  "id": "com.acme.deploys",
  "name": { "en": "Deploys" },
  "version": "2.0.0",
  "protocol": "2",
  "publisher": "Acme",
  "uses": ["notify", "open"],
  "contributes": {
    "panels": [
      { "id": "deploys", "title": { "en": "Deploys" }, "placement": "island", "icon": "shippingbox" },
      { "id": "settings", "title": { "en": "Deploys" }, "placement": "settings" },
      { "id": "dashboard", "title": { "en": "Dashboard" }, "placement": "window", "kind": "web", "entry": "ui/dashboard.html" }
    ]
  },
  "runtime": { "kind": "external", "exec": "bin/deploys" }
}
```

- **At most 8 panels**, one in the island and one in Settings at most; any
  number of the rest are windows. A window opens when the person asks: from
  the tool's detail in Settings, or in answer to something they did in
  another of the tool's panels.
- **`kind`** is `blocks`, which you may leave out, or `web`, which needs an
  `entry`: a path inside the folder, like `runtime.exec`.
- **The person decides** whether the island lists your page, with a switch in
  the tool's detail. It is on until they turn it off.

When the person opens a panel the app asks for its first page with
`ui/open`, starting your program first if it is not running. While a panel
is open your program is not stopped for being idle. What the person does is
a `ui/event`, answered with the next page; `ui/close` says the panel went
away. To change an open page by yourself, send `ui/render`. "What version 2
adds", above, shows each message.

**Your settings, from another panel.** On an app that names
`ui.open.settings`, an answer's `open` may name your own settings panel: the
app brings Settings to the front on your tool's detail, where that panel is
drawn. A "More settings…" button on your island page is the usual way in. It
opens only your own: the id is looked up in your manifest, and an id it does
not declare opens nothing. Ask `supports("ui.open.settings")` first. An app
without it opens nothing for that answer and writes a line in your tool's
log, so show the person where to look instead, such as "More in Settings ›
Extensions".

```json message
{"jsonrpc":"2.0","id":16,"method":"ui/event","params":{"panel":"deploys","block":"moreSettings","event":"tap"}}
{"jsonrpc":"2.0","id":16,"result":{"open":"settings"}}
```

### The sixteen kinds of block

| Kind | Fields | What the person does |
|---|---|---|
| `text` | `text`, `style` (`body`, `secondary`, `caption`, `monospaced`), `lines` (1 to 10; 4 when left out) | |
| `heading` | `text`; two lines at most; `section`: true when it starts a section of the page | |
| `row` | `title`, `subtitle`, `icon`, `trailing`, `avatar`, `badge`, `emphasis` | taps it, when it has an `id`: `tap` |
| `button` | `title`, `style` (`plain`, `prominent`, `destructive`), `enabled`; needs an `id` | presses it: `tap` |
| `toggle` | `title`, `value`, `enabled`, `help`; needs an `id` | turns it: `toggle`, with the new state |
| `field` | `title`, `value`, `placeholder`, `kind` (`text`, `number`, `secret`), `help`, `submitTitle`, `submitIcon`, `clearOnSubmit`; needs an `id` | presses Return or the submit button: `submit`; leaves it changed: `change`; each with the text |
| `list` | `rows`, each `{ id, title, subtitle, icon, trailing, avatar, badge, emphasis }`, at most 200; needs an `id` | taps a row: `tap`, with the row's id |
| `progress` | `value` from 0 to 1, or none when nobody knows; `label` | |
| `image` | `source`: a path inside your folder, or a `data:` PNG or JPEG; `alt`; `height` up to 300 | |
| `divider` | none | |
| `link` | `title`, `url`: a web or mail address, opened through the app, so it needs `open` in `uses` | clicks it |
| `spacer` | `size`, up to 40 points | |
| `choice` | `title`, `value`, `options`, each `{ value, title }`, from 1 to 64, no two with one `value`; `enabled`, `help`; needs an `id` | picks an option: `change`, with the option's `value` |
| `chips` | `title`, `options`, each `{ value, title, on, enabled, reason }`, from 1 to 64, no two with one `value`; `enabled`, `help`; needs an `id` | turns a chip on or off: `change`, with the `value` of every option then on, as an array |
| `actions` | `items`, each `{ id, title, icon, style, enabled }`, from 1 to 8, unique well-formed `id`; needs an `id` | presses an item: `tap`, with the item's `id` |
| `message` | `sender`, `text`, `timestamp`, `outgoing`, `avatar`, `caption` | reads the conversation bubble (incoming left, outgoing right) |

Any text is a string or a map of languages, and it is drawn as you wrote it:
never as markdown, never as a link, and cut to its lines. A block of a kind
this app does not know, from a later protocol, is drawn as its `fallback`
text, or left out. `choice` is such a kind to an app before 3.48: it is in
the hello's `features` as `ui.choice`, and a tool sends a `field` to an app
that does not name it. `chips` is one to an app that does not name
`ui.chips`: send it a `toggle` for each option. A heading's `section` and a
control's `help` are ignored by an app that does not name `ui.sections`: send
it the help as a `text` after the control. A page is at most 262,144 bytes and
200 blocks; one over either is not drawn, the panel keeps the page it had, and
your log says why.

An `id`, a block's of any kind or a list row's, is a name: ASCII letters,
digits, `.`, `-` and `_`, at most 128 of them, with no `.` at either end and
no two together, such as `install-hook.claude-code`. A colon, a space or an
accented letter is none of these. A page with one id that is not a name is
not drawn at all: the panel keeps the page it had, and your log says why. The
conformance script fails it and names the id.

### In Swift, with the kit

[`../samples/hello-panel-swift`](../samples/hello-panel-swift) is a counter
in the island and a switch in Settings. A page is written as the blocks it
holds, one function for each kind:

```swift file=samples/hello-panel-swift/main.swift
    func page(_ app: App) -> UITree {
        UITree {
            heading("Counter")
            text("Pressed \(count) times")
            button("add", "Add \(step)", style: .prominent)
            field("name", title: "Your name", value: name, placeholder: "Type it and press Return")
            if !name.isEmpty { text("Hello, \(name)", style: .secondary) }
            statusPicker(app)
            if app.supports(.statusActivity) { wordsPicker() }
        }
    }
```

`tool.panel` says what a panel shows when it opens, and what each thing the
person does gives. The handle it returns sends a page unprompted, with
`render`, and sets the tool's badge in the island, with `badge`:

```swift file=samples/hello-panel-swift/main.swift
let island = tool.panel("counter", onOpen: { app, _ in counter.page(app) }, onEvent: { app, panel, event in
    switch event.block {
    case "add"?:
        counter.count += counter.step
        try panel.badge(count: counter.count)
        if counter.words == "count" { try counter.showStatus(app) }
    case "name"?:
        counter.name = event.text ?? counter.name
    case "status"?:
        // A pick is the event `change`, as leaving a field changed is.
        guard let picked = event.text.flatMap(StatusState.init(rawValue:)) else { return .keep }
        counter.status = picked
        try counter.showStatus(app)
    case "words"?:
        guard let picked = event.text, Counter.wordsOptions.contains(where: { $0.value == picked }) else {
            return .keep
        }
        counter.words = picked
        if picked == "seconds" { counter.since = Date() }
        try counter.showStatus(app)
    default:
        return .keep
    }
    return .page(counter.page(app))
})
```

```swift file=samples/hello-panel-swift/main.swift
tool.command("addOne") { app in
    counter.count += counter.step
    island.render(counter.page(app))
    if counter.words == "count" { try counter.showStatus(app) }
}
```

An answer is `.page`, `.keep`, `.open` with one of your window panels, or
`.reply` for a web page's call. `render` sends nothing while the panel is
not open, and the app draws at most four pages a second for a panel: send
fewer.

### In TypeScript, with the kit

[`../samples/hello-panel-typescript`](../samples/hello-panel-typescript) is
the same counter, in plain JavaScript that Node runs. A page is `tree` of
its blocks, one function for each kind, and a block that is `false` is left
out:

```javascript file=samples/hello-panel-typescript/bin/tool.mjs
/** The island page: what it says now. */
function page(app) {
  return tree([
    heading("Counter"),
    text(`Pressed ${counter.count} times`),
    button("add", `Add ${step()}`, { style: "prominent" }),
    field("name", {
      title: "Your name",
      value: counter.name,
      placeholder: "Type it and press Return",
    }),
    counter.name !== "" &&
      text(`Hello, ${counter.name}`, { style: "secondary" }),
    statusPicker(app),
    app.supports(Feature.statusActivity) && wordsPicker(),
  ]);
}
```

`tool.panel` takes the two handlers by name. An answer is `{ page }`,
`{ keep: true }`, `{ open }` with one of your window panels, or `{ reply }`
for a web page's call; `event.text` and `event.isOn` are what a field and a
switch carry, and `event.row` the row of a list that was tapped:

```javascript file=samples/hello-panel-typescript/bin/tool.mjs
const island = tool.panel("counter", {
  onOpen: (app) => page(app),
  onEvent: (app, panel, event) => {
    switch (event.block) {
      case "add":
        counter.count += step();
        panel.badge({ count: counter.count });
        if (counter.words === "count") showStatus(app);
        break;
      case "name":
        counter.name = event.text ?? counter.name;
        break;
      case "status":
        // A pick is the event `change`, as leaving a field changed is.
        if (!STATUSES.some(({ state }) => state === event.text))
          return { keep: true };
        counter.status = event.text;
        showStatus(app);
        break;
      case "words":
        if (!WORDS.some(({ value }) => value === event.text))
          return { keep: true };
        counter.words = event.text;
        if (event.text === "seconds") counter.since = new Date();
        showStatus(app);
        break;
      default:
        return { keep: true };
    }
    return { page: page(app) };
  },
});
```

A web panel's `onCall` is `panel.onCall = (app, method, params) => ...`; throw
a `Refusal` to refuse a call.

### In Python, with the kit

[`../samples/hello-panel-python`](../samples/hello-panel-python) is the same
counter again. A page is `tree` of its blocks, one function for each kind,
and a block that is `None` is left out; `list` is `list_`, as Python has the
word:

```python file=samples/hello-panel-python/bin/tool.py
    def page(self, app):
        """The island page: what it says now."""
        return tree(
            heading("Counter"),
            text(f"Pressed {self.count} times"),
            button("add", f"Add {self.step}", style="prominent"),
            field(
                "name",
                title="Your name",
                value=self.name,
                placeholder="Type it and press Return",
            ),
            text(f"Hello, {self.name}", style="secondary") if self.name else None,
            self.status_picker(app),
            self.words_picker() if app.supports(Feature.STATUS_ACTIVITY) else None,
        )
```

`tool.panel` takes the two handlers by name. An answer is one of
`PanelAnswer`'s four: `page(tree)`, `keep()`, `open(panel)` with one of your
window panels, or `reply(value)` for a web page's call; `event.text` and
`event.is_on` are what a field and a switch carry, and `event.row` the row
of a list that was tapped:

```python file=samples/hello-panel-python/bin/tool.py
def island_event(app, panel, event):
    if event.block == "add":
        counter.count += counter.step
        panel.badge(count=counter.count)
        if counter.words == "count":
            counter.show_status(app)
    elif event.block == "name":
        counter.name = event.text if event.text is not None else counter.name
    elif event.block == "status":
        # A pick is the event change, as leaving a field changed is.
        if event.text not in STATUSES:
            return PanelAnswer.keep()
        counter.status = event.text
        counter.show_status(app)
    elif event.block == "words":
        if event.text not in WORDS:
            return PanelAnswer.keep()
        counter.words = event.text
        if event.text == "seconds":
            counter.since = datetime.now(timezone.utc)
        counter.show_status(app)
    else:
        return PanelAnswer.keep()
    return PanelAnswer.page(counter.page(app))


island = tool.panel(
    "counter", on_open=lambda app, panel: counter.page(app), on_event=island_event
)
```

A web panel's `on_call` is `panel.on_call = lambda app, method, params: ...`;
raise a `Refusal` to refuse a call.

### In Go, with the kit

[`../samples/hello-panel-go`](../samples/hello-panel-go) is the same
counter, with package `ui` of the kit. A page is `ui.Tree` of its blocks,
one function for each kind; what a block may carry beyond its words is an
options struct, left out when there is none, and `ui.If` leaves a block
out:

```go file=samples/hello-panel-go/main.go
// page is the island page: what it says now.
func (c *counter) page(app *toolkit.App) toolkit.UITree {
	return ui.Tree(
		ui.Heading("Counter"),
		ui.Text(fmt.Sprintf("Pressed %d times", c.count)),
		ui.Button("add", fmt.Sprintf("Add %d", c.step()), ui.ButtonOptions{Style: ui.Prominent}),
		ui.Field("name", ui.FieldOptions{Title: "Your name", Value: c.name, Placeholder: "Type it and press Return"}),
		ui.If(c.name != "", ui.Text("Hello, "+c.name, ui.TextOptions{Style: ui.Secondary})),
		c.statusPicker(app),
		ui.If(app.Supports(toolkit.FeatureStatusActivity), c.wordsPicker()),
	)
}
```

`tool.Panel` takes the two handlers: the first gives a `*toolkit.UITree`,
nil for a web panel; the second answers what the person did with
`toolkit.Page`, `toolkit.Keep`, `toolkit.OpenWindow` with one of your window
panels, or `toolkit.Reply` for a web page's call. `event.Text()` and
`event.IsOn()` are what a field and a switch carry, and `event.Row()` the
row of a list that was tapped. The handle it returns sends a page
unprompted, with `Render`, and sets the tool's badge in the island, with
`Badge`:

```go file=samples/hello-panel-go/main.go
	island := tool.Panel("counter",
		func(app *toolkit.App, panel *toolkit.PanelHandle) (*toolkit.UITree, error) {
			page := state.page(app)
			return &page, nil
		},
		func(app *toolkit.App, panel *toolkit.PanelHandle, event toolkit.PanelEvent) (toolkit.PanelAnswer, error) {
			switch event.Block {
			case "add":
				state.count += state.step()
				if err := panel.Badge(state.count, false); err != nil {
					return toolkit.Keep(), err
				}
				if state.words == "count" {
					if _, err := state.showStatus(app); err != nil {
						return toolkit.Keep(), err
					}
				}
			case "name":
				if text, ok := event.Text(); ok {
					state.name = text
				}
			case "status":
				// A pick is the event change, as leaving a field changed is.
				picked, ok := event.Text()
				if !ok || !isStatus(picked) {
					return toolkit.Keep(), nil
				}
				state.status = picked
				if _, err := state.showStatus(app); err != nil {
					return toolkit.Keep(), err
				}
			case "words":
				picked, ok := event.Text()
				if !ok || !isWords(picked) {
					return toolkit.Keep(), nil
				}
				state.words = picked
				if picked == "seconds" {
					state.since = time.Now()
				}
				if _, err := state.showStatus(app); err != nil {
					return toolkit.Keep(), err
				}
			default:
				return toolkit.Keep(), nil
			}
			return toolkit.Page(state.page(app)), nil
		})
```

```go file=samples/hello-panel-go/main.go
	tool.Command("addOne", func(ctx context.Context, app *toolkit.App) error {
		state.count += state.step()
		island.Render(state.page(app))
		if state.words == "count" {
			_, err := state.showStatus(app)
			return err
		}
		return nil
	})
```

A web panel's `OnCall` is `panel.OnCall = func(app *toolkit.App, method
string, params any) (any, error) { ... }`; return a `*toolkit.Error` to
refuse a call. A handler's error refuses what the app asked: a
`*toolkit.Error` as it is, anything else as an internal error with its
words.

### In Rust, with the kit

[`../samples/hello-panel-rust`](../samples/hello-panel-rust) is the same
counter. A page is `tree!` of its blocks, one function for each kind; what
a block may carry beyond its words is set with a method, and an item that
is `None` is left out:

```rust file=samples/hello-panel-rust/src/main.rs
    /// The island page: what it says now.
    fn page(&self, app: &App<'_>) -> UiTree {
        tree![
            heading("Counter"),
            text(format!("Pressed {} times", self.count)),
            button("add", format!("Add {}", self.step())).style("prominent"),
            field("name")
                .title("Your name")
                .value(&self.name)
                .placeholder("Type it and press Return"),
            (!self.name.is_empty())
                .then(|| text(format!("Hello, {}", self.name)).style("secondary")),
            self.status_picker(app),
            app.supports(features::STATUS_ACTIVITY)
                .then(|| self.words_picker()),
        ]
    }
```

`tool.panel` takes the two handlers: the first gives `Some` page, or `None`
for a web panel; the second answers what the person did with one of
`PanelAnswer`'s four: `Page(tree)`, `Keep`, `Open(panel)` with one of your
window panels, or `Reply(value)` for a web page's call. `event.text()` and
`event.is_on()` are what a field and a switch carry, and `event.row()` the
row of a list that was tapped. The handle it returns is cheap to clone and
is the same panel: it sends a page unprompted, with `render`, and sets the
tool's badge in the island, with `badge`, each given the `app` of the
handler it is called from:

```rust file=samples/hello-panel-rust/src/main.rs
    let opened = counter.clone();
    let acted = counter.clone();
    let island = tool.panel(
        "counter",
        move |app, _panel| Ok(Some(opened.borrow().page(app))),
        move |app, panel, event| {
            let mut counter = acted.borrow_mut();
            match event.block.as_deref() {
                Some("add") => {
                    let step = counter.step();
                    counter.count += step;
                    panel.badge(app, Some(counter.count), false)?;
                    if counter.words == "count" {
                        counter.show_status(app)?;
                    }
                }
                Some("name") => {
                    if let Some(name) = event.text() {
                        counter.name = name.to_string();
                    }
                }
                Some("status") => {
                    // A pick is the event `change`, as leaving a field
                    // changed is.
                    let picked = event
                        .text()
                        .filter(|word| STATUSES.iter().any(|(state, _, _)| state == word));
                    let Some(picked) = picked else {
                        return Ok(PanelAnswer::Keep);
                    };
                    counter.status = picked.to_string();
                    counter.show_status(app)?;
                }
                Some("words") => {
                    let picked = event
                        .text()
                        .filter(|word| WORDS.iter().any(|(value, _)| value == word));
                    let Some(picked) = picked else {
                        return Ok(PanelAnswer::Keep);
                    };
                    counter.words = picked.to_string();
                    if picked == "seconds" {
                        counter.since = SystemTime::now();
                    }
                    counter.show_status(app)?;
                }
                _ => return Ok(PanelAnswer::Keep),
            }
            Ok(PanelAnswer::Page(counter.page(app)))
        },
    );
```

```rust file=samples/hello-panel-rust/src/main.rs
    let counted = counter.clone();
    tool.command("addOne", move |app| {
        let mut counter = counted.borrow_mut();
        let step = counter.step();
        counter.count += step;
        island.render(app, &counter.page(app));
        if counter.words == "count" {
            counter.show_status(app)?;
        }
        Ok(())
    });
```

A web panel's `on_call` is `panel.on_call(|app, method, params| ...)`;
return `Err(ToolError::App(...))` to refuse a call. A handler's error
refuses what the app asked: the app's failure as it is, anything else as an
internal error with its words.

### A web page

A `web` panel shows `entry`, a page in your folder. It may load what else is
in your folder, and use the network itself; it may not go to another page
outside the folder, or open a window. Before its scripts run the app gives
it `window.vitruvian`:

```text
const saved = await window.vitruvian.call("notify/hud", { icon: "checkmark", message: "Saved" });
const count = await window.vitruvian.call("tool/count", { by: 2 });
window.vitruvian.on("language/changed", (params) => draw(params.language));
document.body.dataset.appearance = window.vitruvian.appearance;
```

A call goes to your program as a `ui/event` whose event is `bridge`, and
the answer's `reply` is what the page gets back. A request the app does,
such as `notify/hud`, is checked against your `uses` first; the kit then
asks the app for it as your tool's own. A method that starts with `tool/` is
yours, and the kit hands it to the panel's `onCall`. Anything else is
refused, and a refusal rejects the page's promise with its code and words.
`on` hears `preferences/changed` and `language/changed`, with the params
your program is sent.

### A status on the closed island

A tool can show a small mark on the closed island, beside the agent mark: a
green tick, an orange mark that breathes, a yellow one, a red warning. It is
how a tool says "all is well" or "look at this" without the person opening
anything. The app draws the mark, in its own style. The tool only says which.

First the manifest says the tool has a status, under `contributes`. It is
protocol 2's, and it needs nothing in `uses`:

```json manifest
{
  "id": "com.acme.deploys",
  "name": { "en": "Deploys" },
  "version": "2.1.0",
  "protocol": "2",
  "publisher": "Acme",
  "contributes": {
    "panels": [
      { "id": "deploys", "title": { "en": "Deploys" }, "placement": "island" }
    ],
    "status": { "placement": "island" }
  },
  "activation": ["onLaunch"],
  "runtime": { "kind": "external", "exec": "bin/deploys" }
}
```

Then the tool sets it with `ui/status`, whenever it changes. Each one
replaces the last.

| `state` | What the person sees | Say it when |
|---|---|---|
| `none` | no mark | there is nothing to say |
| `ok` | a green tick, still | all is well |
| `busy` | an orange mark that breathes; still with Reduce Motion on | something is under way |
| `attention` | a yellow mark in a circle, still | something waits for the person |
| `failure` | a red warning triangle, still | something failed |

`text` is one short line that says what the status means. VoiceOver reads it
after the tool's name, as part of the closed island's button, and it is the
tooltip. Leave it out and the app says
its own word for the state. `icon` is an SF Symbol name that replaces the
state's glyph; the colour, the size and the breathing stay the app's.

- **There is one mark, and the worst one wins**: `failure`, then
  `attention`, then `busy`, then `ok`. Every tool's status competes for it.
  On a tie the tool that was added first wins. So a quiet `ok` may not be
  the mark the person sees.
- **It is shown where the island rests on its agent wings**: with "While
  inactive" set to Agents, and no activity such as music in their place.
  While an agent session is running, the closed island shows that agent's
  activity in place of its resting wings, so a tool's mark is not visible
  until the session ends.
- **A click on it opens your island page**, unless the mark is green or you
  have no island page the island lists. Then the click does what it always
  did.
- **It goes when your program ends**, for any reason: it crashed, was
  stopped, switched off, updated or removed, or it rested after two idle
  minutes. A tool that wants its status to last starts with the app,
  `"activation": ["onLaunch"]`, and sets its status each time it starts.
- **The person can switch it off**, in the tool's detail in Settings. You are
  not told: your `ui/status` is answered with `{}` all the same.
- **The app shows at most one change a second** for each tool, the newest
  one. Send a status when it changes, not on a timer.

Each kit has one call for it. It sends nothing, and says so, to an app that
does not have a status: "What an older app does", below.

```swift file=samples/hello-panel-swift/main.swift
    /// Sets the mark on the closed island. Nothing is sent to an app that
    /// has no status, and the call says so.
    func showStatus(_ app: App) throws {
        let says = Counter.statuses.first { $0.state == status }?.says
        // An app before 3.50 is sent the status without the words.
        try app.status(status, text: says.map(UIText.plain),
                       activity: words == "count" ? .plain("\(count)") : nil,
                       since: words == "seconds" ? since : nil)
    }
```

```javascript file=samples/hello-panel-typescript/bin/tool.mjs
function showStatus(app) {
  const says = STATUSES.find(({ state }) => state === counter.status)?.says;
  const options = says === undefined ? {} : { text: says };
  // An app before 3.50 is sent the status without the words.
  if (counter.words === "count") options.activity = String(counter.count);
  if (counter.words === "seconds") options.since = counter.since;
  return app.status(counter.status, options);
}
```

```python file=samples/hello-panel-python/bin/tool.py
    def show_status(self, app):
        """Sets the mark on the closed island. Nothing is sent to an app that
        has no status, and the call says so."""
        # An app before 3.50 is sent the status without the words.
        return app.status(
            self.status,
            text=STATUSES[self.status][1],
            activity=str(self.count) if self.words == "count" else None,
            since=self.since if self.words == "seconds" else None,
        )
```

```go file=samples/hello-panel-go/main.go
func (c *counter) showStatus(app *toolkit.App) (bool, error) {
	options := toolkit.StatusOptions{}
	for _, status := range statuses {
		if status.state == c.status && status.says != "" {
			options.Text = status.says
		}
	}
	// An app before 3.50 is sent the status without the words.
	switch c.words {
	case "count":
		options.Activity = strconv.Itoa(c.count)
	case "seconds":
		options.Since = c.since
	}
	return app.UI.Status(c.status, options)
}
```

```rust file=samples/hello-panel-rust/src/main.rs
    fn show_status(&self, app: &mut App<'_>) -> Result<bool, ToolError> {
        let says = STATUSES
            .iter()
            .find(|(state, _, _)| *state == self.status)
            .and_then(|(_, _, says)| *says);
        // An app before 3.50 is sent the status without the words.
        app.ui().status_with(
            &self.status,
            StatusOptions {
                text: says.map(Into::into),
                activity: (self.words == "count").then(|| self.count.to_string().into()),
                since: (self.words == "seconds").then_some(self.since),
                ..StatusOptions::default()
            },
        )
    }
```

The samples set it when the program starts, since that is when it is gone:

```swift file=samples/hello-panel-swift/main.swift
// The status goes when the program ends, so it is set each time the program
// starts. The app may refuse any request: the tool carries on without.
tool.onStart = { app in
    do {
        try counter.showStatus(app)
    } catch {
        app.log("no status: \(error)")
    }
}
```

#### A few words with it

From Vitruvian Atrium 3.50 a status can carry a few words, drawn beside the mark
on the closed island, in place of the allowance percent: "3", "push",
"754s". The mark keeps its place and its colour on the left, so the person
still sees whose words they are. The manifest's status says so first:

```json manifest
{
  "id": "com.acme.deploys",
  "name": { "en": "Deploys" },
  "version": "2.2.0",
  "protocol": "2",
  "publisher": "Acme",
  "contributes": {
    "status": { "placement": "island", "activity": true }
  },
  "activation": ["onLaunch"],
  "runtime": { "kind": "external", "exec": "bin/deploys" }
}
```

Then a status sends `activity`, the words, or `since`, a start time the app
counts the seconds from itself: "1s", "2s", "3s", with no message from you
each second. When both are sent the words win. The kits take your
language's own time (a `Date`, a `datetime`, a `time.Time`, a
`SystemTime`) and write Unix seconds.

- **Six characters or fewer, and a number is best.** The words are drawn in
  about 30 points, in the look of Vitruvian Code's text: about six characters
  at full size, eight once shrunk, and then cut with "…". The app keeps at
  most 12. Digits need no translation; `activity` may be a map of languages
  for words that do. Some scripts are wider: three or four characters there.
- **Only the shown mark's words are drawn.** If the mark that wins has none,
  the percent is drawn, never another tool's words.
- **A Vitruvian Code session outranks every tool**, as it does for the mark.
  Your words come back when it ends.
- **VoiceOver hears the words** after the status's own, as part of the
  closed island's button: "GitHub: Checks are running, 3". It does not hear
  the seconds, which would rename the button every second.
- **They go with the status.** Each `ui/status` replaces all of the last, so
  one without `activity` or `since` takes them away and keeps the mark.
  They also go with `none` and when your program ends. The switch that
  hides your mark in Settings hides them too.
- **Undeclared words are left out.** A status with words from a tool whose
  manifest does not say `"activity": true` still draws its mark and is
  answered with `{}`; the words are dropped, and your tool's log says so.
  The conformance script fails it, so you learn before you ship.
- **Ask first.** `supports("ui.status.activity")` says whether the app
  draws them. Each kit sends the status without them to an app that does
  not, so the mark still shows there.

The samples offer a second menu on their island page, when the app has the
feature: None, the count, or seconds since it was picked. Picking "Seconds"
keeps the moment, and the status is sent again:

```swift file=samples/hello-panel-swift/main.swift
    case "words"?:
        guard let picked = event.text, Counter.wordsOptions.contains(where: { $0.value == picked }) else {
            return .keep
        }
        counter.words = picked
        if picked == "seconds" { counter.since = Date() }
        try counter.showStatus(app)
```

```javascript file=samples/hello-panel-typescript/bin/tool.mjs
      case "words":
        if (!WORDS.some(({ value }) => value === event.text))
          return { keep: true };
        counter.words = event.text;
        if (event.text === "seconds") counter.since = new Date();
        showStatus(app);
        break;
```

```python file=samples/hello-panel-python/bin/tool.py
    elif event.block == "words":
        if event.text not in WORDS:
            return PanelAnswer.keep()
        counter.words = event.text
        if event.text == "seconds":
            counter.since = datetime.now(timezone.utc)
        counter.show_status(app)
```

```go file=samples/hello-panel-go/main.go
			case "words":
				picked, ok := event.Text()
				if !ok || !isWords(picked) {
					return toolkit.Keep(), nil
				}
				state.words = picked
				if picked == "seconds" {
					state.since = time.Now()
				}
				if _, err := state.showStatus(app); err != nil {
					return toolkit.Keep(), err
				}
```

```rust file=samples/hello-panel-rust/src/main.rs
                Some("words") => {
                    let picked = event
                        .text()
                        .filter(|word| WORDS.iter().any(|(value, _)| value == word));
                    let Some(picked) = picked else {
                        return Ok(PanelAnswer::Keep);
                    };
                    counter.words = picked.to_string();
                    if picked == "seconds" {
                        counter.since = SystemTime::now();
                    }
                    counter.show_status(app)?;
                }
```

### A choice among fixed options

Where the person picks one of a few fixed values, the app draws a pop-up
menu. There are two places for one.

**A setting.** A `string` preference with `options` is drawn as a menu in the
tool's detail in Settings, in place of a text field:

```json manifest
{
  "id": "com.acme.deploys",
  "name": { "en": "Deploys" },
  "version": "2.1.0",
  "protocol": "2",
  "publisher": "Acme",
  "uses": ["storage"],
  "preferences": [
    {
      "id": "light",
      "title": { "en": "Mouse when green" },
      "type": "string",
      "default": "green",
      "options": [
        { "value": "green", "title": { "en": "Green", "fr": "Vert" } },
        { "value": "breathe green", "title": { "en": "Pulsing green", "fr": "Vert pulsé" } }
      ]
    }
  ],
  "runtime": { "kind": "external", "exec": "bin/deploys" }
}
```

A pick is saved at once, and a running tool is sent `preferences/changed`,
as for any setting. The value is text: the tool reads and writes it with
`storage/get` and `storage/set` exactly as before.

- **The options are how the app draws the setting. They are no rule on the
  value.** The app never refuses a value that is none of them, and never
  changes one. A value saved before the tool had options, or one the tool
  wrote itself, is shown as the menu's first row, as written, until the
  person picks another.
- **So read the value as text that may be anything**, and fall back when it
  is none you know. `hello-swift` and `hello-python-kit` do, for their
  setting "Count by".
- **From 1 to 64 options**, no two with one `value`, and the default is one
  of them. A `value` is at most 128 characters and may be empty. A `title`
  is a map of languages, at most 60 characters each.

**A block on a page.** `choice` is a menu among a page's blocks:

```json message
{"jsonrpc":"2.0","method":"ui/render","params":{"panel":"deploys","tree":{"blocks":[{"type":"choice","id":"light","title":"Mouse when green","value":"green","options":[{"value":"green","title":"Green"},{"value":"breathe green","title":{"en":"Pulsing green","de":"Pulsierendes Grün"}}],"fallback":"Mouse when green: Green"}]}}}
{"jsonrpc":"2.0","id":31,"method":"ui/event","params":{"panel":"deploys","block":"light","event":"change","value":"breathe green"}}
{"jsonrpc":"2.0","id":31,"result":{"keep":true}}
```

Picking an option is the event `change`, with the option's `value`: the event
a field sends when it is left with other text, so a tool that reads a
field's events reads a choice's. `value` is what is selected; one that is no
option's is drawn as an extra first row, as for a setting.

A `choice` is a kind of block an app before 3.48 does not know. There it is
drawn as its `fallback`, plain words nobody can change. So a tool asks first
and sends a `field` in its place. Each kit's builder writes a fallback when
you give none: the title, a colon and the selected option's title.

```swift file=samples/hello-panel-swift/main.swift
    /// The status, to pick: a pop-up menu where the app has one. An app
    /// before 3.48 draws a `choice` as plain words nobody can change, so
    /// there it is a field to type the word in.
    func statusPicker(_ app: App) -> UIBlock {
        guard app.supports(.choice) else {
            return field("status", title: "Status: none, ok, busy, attention or failure", value: status.rawValue)
        }
        let options = Counter.statuses.map { UIChoiceOption(value: $0.state.rawValue, title: .plain($0.title)) }
        return choice("status", title: "Status on the closed island", value: status.rawValue, options: options)
    }
```

```javascript file=samples/hello-panel-typescript/bin/tool.mjs
function statusPicker(app) {
  if (!app.supports(Feature.choice)) {
    return field("status", {
      title: "Status: none, ok, busy, attention or failure",
      value: counter.status,
    });
  }
  const options = STATUSES.map(({ state, title }) => ({ value: state, title }));
  return choice("status", counter.status, options, {
    title: "Status on the closed island",
  });
}
```

```python file=samples/hello-panel-python/bin/tool.py
    def status_picker(self, app):
        """The status, to pick: a pop-up menu where the app has one. An app
        before 3.48 draws a `choice` as plain words nobody can change, so
        there it is a field to type the word in."""
        if not app.supports(Feature.CHOICE):
            return field(
                "status",
                title="Status: none, ok, busy, attention or failure",
                value=self.status,
            )
        options = [
            UIChoiceOption(value=state, title=title)
            for state, (title, _) in STATUSES.items()
        ]
        return choice(
            "status", self.status, options, title="Status on the closed island"
        )
```

```go file=samples/hello-panel-go/main.go
func (c *counter) statusPicker(app *toolkit.App) toolkit.UIBlock {
	if !app.Supports(toolkit.FeatureChoice) {
		return ui.Field("status", ui.FieldOptions{Title: "Status: none, ok, busy, attention or failure", Value: c.status})
	}
	options := make([]toolkit.UIChoiceOption, 0, len(statuses))
	for _, status := range statuses {
		options = append(options, toolkit.UIChoiceOption{Value: status.state, Title: status.title})
	}
	return ui.Choice("status", c.status, options, ui.ChoiceOptions{Title: "Status on the closed island"})
}
```

```rust file=samples/hello-panel-rust/src/main.rs
    fn status_picker(&self, app: &App<'_>) -> UiBlock {
        if !app.supports(features::CHOICE) {
            return field("status")
                .title("Status: none, ok, busy, attention or failure")
                .value(&self.status)
                .into();
        }
        let options = STATUSES
            .iter()
            .map(|(state, title, _)| UiChoiceOption {
                value: state.to_string(),
                title: (*title).into(),
            })
            .collect();
        choice("status", &self.status, options)
            .title("Status on the closed island")
            .into()
    }
```

### Chips, sections and help

**Chips** are a fixed list of options, each on or off, any number of them at
once: the networks a tool reads, the days it runs on. A chip that cannot be
turned says why, with `enabled: false` and a `reason`:

```json message
{"jsonrpc":"2.0","method":"ui/render","params":{"panel":"deploys","tree":{"blocks":[{"type":"chips","id":"networks","title":"Networks","options":[{"value":"whatsapp","title":"WhatsApp","on":true},{"value":"signal","title":{"en":"Signal","de":"Signal"},"on":false},{"value":"slack","title":"Slack","on":false,"enabled":false,"reason":"Slack has its own switch"}],"help":"Messages from a muted network are not announced.","fallback":"Networks: WhatsApp"}]}}}
{"jsonrpc":"2.0","id":32,"method":"ui/event","params":{"panel":"deploys","block":"networks","event":"change","value":["whatsapp","signal"]}}
{"jsonrpc":"2.0","id":32,"result":{"keep":true}}
```

Turning a chip is the event `change`, whose value is an array: the `value`
of every option now on, in the options' order, and an empty array when the
last was turned off. Each kit reads it for you: `event.values` in Swift,
TypeScript and Python, `event.values()` in Rust, `event.Values()` in Go.

**A section** starts at a heading with `section: true`. The app may list a
page's sections for the person to jump to; a heading without it is a
sub-heading within one. **Help** is a line or two under a `toggle`, a
`field`, a `choice` or `chips` that says what it does:

```json message
{"jsonrpc":"2.0","method":"ui/render","params":{"panel":"deploys","tree":{"blocks":[{"type":"heading","text":"Chats","section":true},{"type":"toggle","id":"pause","title":"Pause media","value":true,"help":"Pauses what is playing while a message is spoken."}]}}}
```

An app that does not name `ui.chips` draws chips as their `fallback`, plain
words nobody can change; each kit's builder writes one when you give none:
the title, a colon and the titles of the options that are on. An app that
does not name `ui.sections` draws a heading's `section` as a plain heading
and leaves `help` out. So a tool asks first, and sends a `toggle` for each
option and its help as a `text`. The samples' Settings page does that:

```swift file=samples/hello-panel-swift/main.swift
    func settings(_ app: App) -> UITree {
        let help: UIText = "The island's counter adds this much each time."
        guard app.supports(.sections) else {
            return UITree {
                toggle("byTwo", "Count by two", isOn: byTwo)
                text(help, style: .caption)
            }
        }
        return UITree {
            heading("Counting", section: true)
            toggle("byTwo", "Count by two", isOn: byTwo, help: help)
        }
    }
```

### What an older app does

The status, the `choice` block and a preference's `options` were added to
protocol 2 in Vitruvian Atrium 3.48, with no new version. A tool that uses them
still installs and runs on 3.46 and 3.47. There it shows less, and nothing
breaks.

The app says what it has. `initialize` carries `features`, a list of names,
and an app before 3.48 sends none. Each kit keeps the list and answers
`supports`:

| What your tool does | Vitruvian Atrium 3.46 and 3.47 | Vitruvian Atrium 3.48 and later |
|---|---|---|
| Its manifest has `contributes.status` | The key is ignored. The tool is added and runs. | The sheet that asks before the tool is added says so, and the tool's detail has a switch for it. |
| It sets a status with a kit | The kit sends nothing, and the call says the status is not shown. | The mark is drawn. |
| It sends `ui/status` with no kit | Answered with failure -32601, "unknown method". Harmless. Stop asking. | The mark is drawn. |
| A preference has `options` | A text field, holding the same text. | A pop-up menu. |
| A page has a `choice` block | Its `fallback`, as plain words. So check `supports` and send a `field`. | A pop-up menu. |
| A preference has a `type` the table of the manifest does not list | **The tool is refused.** | **The tool is refused.** |

A status's words came later, in Vitruvian Atrium 3.50, the same way. 3.48 and 3.49
read the new key and fields and ignore them, so the mark is drawn there:

| What your tool does | Vitruvian Atrium 3.46 and 3.47 | Vitruvian Atrium 3.48 and 3.49 | Vitruvian Atrium 3.50 and later |
|---|---|---|---|
| Its status says `"activity": true` | The key is ignored. | The key is ignored. The sheet says the tool shows a status mark. | The sheet says the tool shows a status mark and a few words. |
| It sends words with a kit | Nothing is sent. | The status is sent without them. The mark is drawn. | The mark and the words are drawn. |
| It sends words with no kit | Failure -32601 for the whole request. | `{}`. The mark is drawn; the words are ignored. | The mark and the words are drawn. |
| It sends a `since` below 0, or not a number, with no kit | Failure -32601. | `{}`. Ignored. | Failure -32602, and the status stays as it was. |
| It asks `supports("ui.status.activity")` | false | false | true |

Opening your own settings came in Vitruvian Atrium 3.58, with no new version and
no new field: only what the app does with `open` changed.

| What your tool does | Vitruvian Atrium 3.57 and before | Vitruvian Atrium 3.58 and later |
|---|---|---|
| An answer's `open` names your settings panel | Nothing opens. Your tool's log says the window was not opened. A `tree` in the same answer is still drawn. | Settings comes to the front on your tool's detail. |
| It asks `supports("ui.open.settings")` | false | true |

A notice, a slot and a folder picker came after those, with no new version.
An app that does not name them ignores the new keys:

| What your tool does | An app without `notify.notice`, `ui.slot` and `preferences.folder` | An app that names them |
|---|---|---|
| It shows a notice with a kit | The kit sends `notify/hud` with the title: a short message, no detail, no macOS notification. | The notice, and a macOS notification when `system` is true. |
| It sends `notify/notice` with no kit | Failure -32601. Send `notify/hud`. | The notice. |
| Its manifest has `contributes.slot` | The key is ignored. The tool runs, with no slot. | The app keeps the slot and says where it is with `ui/slot`. |
| It docks with a kit | The kit sends nothing, and the call says so. | The island opens on the slot. |
| A preference has `"picker": "folder"` | A plain text field. | A text field with a Choose… button. |
| It asks `supports("notify.notice")`, `supports("ui.slot")` or `supports("preferences.folder")` | false | true |

Chips, sections and help came later still, with no new version and no
release of the app that draws them yet. An app that does not name them reads
the new kind and fields and ignores them:

| What your tool does | An app without `ui.chips` and `ui.sections` | An app that names them |
|---|---|---|
| A page has a `chips` block | Its `fallback`, as plain words. So check `supports` and send a `toggle` for each option. | Chips, each on or off. |
| A heading has `section` | A plain heading. | A heading that starts a section, which the app may list to jump to. |
| A `toggle`, `field`, `choice` or `chips` has `help` | Nothing under the control. So send the help as a `text` after it. | A line or two under the control. |
| It asks `supports("ui.chips")` or `supports("ui.sections")` | false | true |

Action rows, message bubbles, rich inbox rows, and composer fields came next,
with no new version:

| What your tool does | An app without `ui.actions`, `ui.messages`, `ui.richRows`, `ui.composer` | An app that names them |
|---|---|---|
| A page has an `actions` block | Its `fallback`, as plain words. Send individual `button` blocks if you support older apps. | A compact row of action buttons (`id`s identify clicks in `ui/event`). |
| A page has a `message` block or `scrollToBottom` | Its `fallback`, as plain words, scrolled at the top. | Incoming/outgoing message bubbles, anchored to the bottom when `scrollToBottom` is true. |
| A `row` or list row has `avatar`, `badge`, or `emphasis` | Ignored; draws `title` and `subtitle`. | Circular avatar, count badge pill, and emphasized title with unread indicator. |
| A `field` has `submitTitle`, `submitIcon`, or `clearOnSubmit` | Plain Return-to-send field without clearing. | Inline send button beside the field, clearing the draft after submit when `clearOnSubmit` is true. |

Pinned bars and Markdown in messages came after them, again with no new
version:

| What your tool does | An app without `ui.pinnedBars`, `ui.messageMarkdown` | An app that names them |
|---|---|---|
| A page has `header` or `footer` | The header's blocks above the page's blocks and the footer's below them, all scrolling together. | The header pinned at the top and the footer at the bottom, with only `blocks` scrolling between them. `header`, `blocks` and `footer` together hold at most 200 blocks. |
| A `message` has `markdown: true` | The text as written, asterisks and backticks included. So send plain text to an app without it. | Inline Markdown drawn styled: bold, italic, code, links and strikethrough. |

In each kit: Swift `UITree(blocks:header:footer:)`, or `UITree { … } header: { … } footer: { … }`, and
`message(text:markdown:)`; Go `ui.Pinned(tree, header, footer)` and `ui.MessageOptions{Markdown: true}`;
Python `tree(..., header=[...], footer=[...])` and `message(..., markdown=True)`; TypeScript
`tree(blocks, { header, footer })` and `message(text, { markdown: true })`; Rust
`tree![...].with_header(...).with_footer(...)` and `message(...).markdown(true)`.

Pictures in messages and a large preview came next, again with no new version:

| What your tool does | An app without `ui.imagePreview` | An app that names it |
|---|---|---|
| A `message` has `image` (and `imageAlt`) | No picture: the bubble's text alone. So say what the picture is in `text` too. | The picture in the bubble, with `imageAlt` read by VoiceOver. A path inside your tool's folder, or a `data:` PNG, JPEG, WebP or GIF; it counts toward the page's 256 KB. |
| A `message` with `image`, or an `image` block, has an `id` | Nothing to press. | Pressing the picture sends `tap` with the block's `id`. `id` stays optional: without one the picture is drawn but cannot be pressed. |
| An answer to `ui/event` has `preview` | Ignored; the page stays as it is. | The picture shown large over the panel, with its `title` above and `caption` below, until the person closes it. |

In each kit: Swift `message(id:text:image:imageAlt:)`, `image(_:id:)` and the answer
`.preview(UIImagePreview(source:title:caption:))`; Go `ui.MessageOptions{ID, Image, ImageAlt}`,
`ui.ImageOptions{ID}` and `toolkit.Preview(toolkit.UIImagePreview{...})`; Python
`message(..., id=, image=, image_alt=)`, `image(..., id=)` and `PanelAnswer.preview(UIImagePreview(...))`;
TypeScript `message(text, { id, image, imageAlt })`, `image(source, { id })` and the answer
`{ preview: { source, title, caption } }`; Rust `message(...).id(...).image(...).image_alt(...)`,
`image(...).id(...)` and `PanelAnswer::Preview(UiImagePreview { ... })`.

A click on a notice's macOS notification came next, again with no new version:

| What your tool does | An app without `notify.notice.tap` | An app that names it |
|---|---|---|
| A notice has `tap` | Ignored. The notification is posted; a click on it tells your tool nothing. | A click on the notification sends `ui/event` with the tap's `panel` and `block` and the event `tap`, open panel or not. |

In each kit, `tap` is sent only to an app that names it: Swift
`showNotice(_:detail:icon:system:tap: NoticeTap(panel:block:))`; Go
`app.Notify.ShowNoticeWithTap(title, detail, icon, system, &toolkit.NoticeTap{Panel, Block})`;
Python `app.show_notice(..., tap=NoticeTap(panel=, block=))`; TypeScript
`app.showNotice(title, { icon, tap: { panel, block } })`; Rust
`app.show_notice_with_tap(title, detail, icon, system, Some(NoticeTap { panel, block }))`.

- **Never write a preference `type` the manifest's table does not list**,
  such as `"type": "choice"`. Every app refuses the whole tool for a type it
  does not know, and tells the person the tool's author made a mistake. A
  list of choices is `"type": "string"` with `options`.
- **The same goes for a `uses` entry, a surface, a panel's placement and an
  activation**: a name the app does not know refuses the tool. A key it does
  not know is ignored. That is why a status is a key under `contributes` and
  not an entry of `uses`.
- **`vitruvian-tool run` and the conformance script say hello with every
  name this SDK knows.** The script then starts your tool once more as an
  older app would, with no `features`, and answers `ui/status` with -32601. A
  tool that stops there, or keeps asking, fails that step, and so does one
  that sends that app chips, a heading with `section: true` or a control's
  `help` on the page of any panel it draws, or that sends it `notify/notice`
  or `ui/dock`.

## Limits, and what happens when a tool crosses them

The limits keep the app responsive. They are not there to protect anyone from
the tool.

| What a tool does | What the app does |
|---|---|
| Exits or crashes | Its commands grey out. The person is told once, in the app's short on-screen message. It is started again at the next need, after a wait that doubles from 1 second to 5 minutes. |
| Crashes three times within a minute | It stays stopped until the person clicks Start Again in Settings. |
| Does not answer `initialize` within 10 seconds, or anything else within 2 | The request fails. Three in a row, and the tool is treated as crashed. |
| Closes its output and keeps running | Nothing, at first. The app notices only when three requests in a row have gone unanswered. |
| Sends a line over 1,048,576 bytes (1 MB) | Stopped, and treated as crashed. |
| Sends more than 200 lines in one second | Each request past the 200th in that second is refused with -32004, and the app does no work for it. |
| Does that for 5 seconds in a row | Stopped, and treated as crashed. |
| Sends a line that is not a message | The line is dropped. Twenty in a minute, and the tool is stopped. |
| Writes to standard error | Kept as its log, up to 256 KB. Never shown as a message. |
| Ends its last line with no line break | That line is never read. |
| Is told `shutdown` and stays | Asked to end after 2 seconds, killed 1 second after that. |
| Is still running when the person removes it | The same, faster: asked to end after half a second, killed a quarter of a second later. Do not count on time to tidy up. |
| Starts a program of its own and leaves it running | The program is ended with the tool: asked to end when the tool is, killed when the tool is, and killed when the tool exits by itself, crashes or is stopped for being idle. Only a program that left the tool's process group is not. |
| Sends more than four pages a second for one panel | The ones between are not drawn: the last one is, when the second allows. |
| Sends more than forty pages in one second for one panel | Stopped, and treated as crashed. |
| Sends a page over 262,144 bytes or 200 blocks, or one a block of which is not well formed | Not drawn. The panel keeps the page it had, and the log says why. |
| Its web page makes more than 200 calls in one second, for 5 seconds | The same as the lines above: refused, then stopped. |
| Ends while a panel is open | The panel closes: the island goes back to its tiles, a window closes. |

A folder is refused, before anything is copied, when it holds more than
256 MB or more than 10,000 files, folders and links together. Keep build
output and dependencies you do not ship out of it.

## Adding it to the app

1. Open Vitruvian Atrium's Settings, then **Extensions**.
2. Click **Add from Folder…**, at the top right, and choose the tool's folder.
3. Read the sheet. It names the tool, its publisher and its commands, and
   says that the tool can do anything Vitruvian Atrium can. Click **Add Tool**.

The app copies the folder and runs the copy, so the original may move. The
copy is in
`~/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/<id>/`.
What the tool saves goes in `ToolData/<id>/` beside it, which is also the
folder the program is started in.

- **To update a tool**, open its row, click **Update from Folder…**, and
  choose the folder again. The sheet shows the old and the new version.
- **A changed copy is not run.** If the manifest in the app's copy is not,
  byte for byte, the one the person agreed to, the tool is listed and never
  started, until it is updated from its folder.
- **"Changed" means the manifest, and only the manifest.** The app compares
  that one file. A program or any other file that changed, with the manifest
  as it was, is not noticed: not in the app's copy, and not on the sheet when
  a tool is updated.
- **A downloaded tool** carries macOS's quarantine mark, and the app refuses
  it. The app never clears the mark. The person can:
  `xattr -dr com.apple.quarantine <the folder>`.
- **A tool's settings** are in its detail: open its row. Each preference
  with a title is listed there under "Settings", and a change is saved at
  once and sent to the tool if it is running.
- **Removing a tool** deletes the app's copy. What the tool saved is deleted
  too when the person picks that, unless the tool's program will not stop:
  then it is kept, and the person is told so and where it is. A folder that
  cannot be deleted, such as one the tool made read-only, is left, and the
  person is told that too. The tool's preferences go only together with
  the folder of what it saved: while that folder is kept, so are they.

For the two Swift samples, build their folders first:

```sh
bazel build --config=macos-app //packages/vitruvian-sdk:sample-folders
```

They are then in `bazel-bin/packages/vitruvian-sdk/built/`.

## Finding out why it does not work

Start with the command line. Neither command needs the app.

```sh
vitruvian-tool validate ~/my-tool
vitruvian-tool run ~/my-tool --command hello
vitruvian-tool run ~/my-tool --command hello --refuse
vitruvian-tool run ~/my-tool --command hello --app-path
```

- `validate` says what the app would refuse the folder for, every problem at
  once, the app's own reason first. It exits with 0 for a folder the app
  would take, 1 for one it would refuse, and 2 when it could not read what
  you typed. A pass ends by saying what it cannot promise:

  ```text said=Sources/VitruvianToolCLI/Words.swift
  This is what the app checks before it asks the person. It cannot promise the rest: an older app may not know a service or a surface this one does; the app refuses an id another tool already has, and a folder inside its own support folder; and nothing here started the program.
  ```

- `run` starts the tool and prints everything it asks for. It answers each
  request as done and **does nothing on your Mac**: no message is shown, no
  link opened, nothing pasted or pressed, no process ended, and the clipboard
  it reads and writes is its own, not yours. It gives the tool a folder of its
  own and deletes it afterwards. Control-C ends the tool. However the run
  ends, a program the tool started is ended with it, as in the app.
- `run` is one run, not the app. It grants every service the manifest lists,
  where the app may refuse one at any time. It does not stop an idle tool,
  does not start a crashed one again, and does not count lines a second. A
  tool that passes here can still be stopped by the app for those.
- `--refuse` refuses every request, to see that your commands still answer.
- `--app-path` starts the tool with the short `PATH` the app has. Use it when
  the tool works in a terminal and not in the app.
- `cargo run --manifest-path verification/Cargo.toml --bin conformance -- <folder>`,
  in the vitruvian-sdk repository, runs seven scripted checks and exits with
  0 when they pass. It needs Rust and nothing else.

In the app, open the tool's row in Settings. The detail view shows the tool's
log: what it wrote to standard error, what it sent as `log`, and what the app
noted about it. It shows the newest 200 lines as they were when the view was
opened; close it and open it again to see more.

## What a tool must not assume

- **Not the `PATH` of a terminal.** The app starts a tool with the
  environment the app has. Opened from the Finder, that is the short `PATH`
  macOS gives an app: `/usr/bin:/bin:/usr/sbin:/sbin`. A first line of
  `#!/usr/bin/env node` finds nothing there, which is why the TypeScript
  template starts Node from `bin/tool`. `#!/usr/bin/env python3` finds
  `/usr/bin/python3`, which is Apple's and is there only once the Command
  Line Tools are installed; it does not find a Python from Homebrew, or the
  packages installed for one. Name the interpreter by its full path, or ship
  it, or put what it needs inside the tool's folder, as the Python kit
  template puts the kit in `lib/`. `vitruvian-tool run --app-path` shows what
  the app will find.
- **Not that a request succeeds.** Any one can be refused.
- **Not that standard output is yours.** One stray `print` is a line that is
  not a message.
- **Not where it runs.** It is started in its data folder, not its own. Find
  your own files from the program's path, not from the current folder.
- **Not that it is alone.** After an update, the new program may start while
  the old one is still leaving.
- **Not that it keeps running.** An `onCommand` tool is stopped after two
  minutes with nothing asked of it. Keep what matters in a preference or in
  the data folder.
- **Not that a program it starts outlives it.** Whatever your tool starts
  is ended with it, however the tool ends: at goodbye, when it is removed
  or switched off, when the app quits, after two idle minutes, and when it
  crashes. The app does that by the tool's process group, which a program
  you start is in unless it leaves: Python's `subprocess`, Node's
  `child_process` and a shell's `&` all stay in it. A program that must
  outlive the tool has to leave the group, with a new session
  (`start_new_session=True`, `detached: true`, `setsid`), and is then
  yours to end. Foundation's `Process`, in a Swift tool, puts each program
  it starts in a group of its own, so the app does not reach those: end
  them yourself. Nothing is ended if the app itself crashes: your tool
  still ends when its input closes, and should take its helpers with it.
- **Not that the data folder outlives it.** Removing the tool may delete it.
- **Not a permission.** A tool has what Vitruvian Atrium has, and nothing more. A
  prompt your tool causes says Vitruvian Atrium is asking. Vitruvian Atrium's permissions
  reset when the app is updated, and the tool's with them.
- **Not a shortcut of its own.** Give a command the `shortcut` surface and
  let the person record one, so the app can check it against every other.
- **Not that the person sees every preference.** Only one with a `title` is
  shown, in the tool's detail in Settings, and can be changed there. One
  without is a value your tool keeps with `storage/set`, and yours alone.
- **Not that a preference is as you left it.** The person may change a titled
  one at any time, also while your tool is not running. Read it when you
  need it, or hear `preferences/changed`.
- **Not that the language stays.** The person may change it while your
  tool runs. Hear `language/changed`, or read `app.language` each time you
  need it. An older app never sends the notice.
- **Not that its last words arrive.** A final line with no line break at its
  end is dropped.
- **Not an argument.** A command is run by its id, with nothing else.
