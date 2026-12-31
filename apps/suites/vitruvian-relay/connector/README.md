<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->

# vrelay, the Mac connector

`vrelay` runs as a LaunchAgent on your Mac. It signs in once, keeps a link
to the relay, and runs the calls that come over it through a pinned
desktop-commander (`dc/`), within the rules in `rules.toml`.

## Install and remove

There are two ways in. Both end the same way: vrelay as a LaunchAgent, with
desktop-commander next to it. vrelay itself lives inside an app,
`Vitruvian Desktop Relay.app`, so that macOS permission dialogs have a proper name.

**From a release (no checkout, no Bazel).** Needs an Apple silicon Mac and
Node.js 22.12 or newer (`brew install node`). Pick the version from the
[releases](https://github.com/VitruvianSoftware/vitruvian-core/releases?q=vitruvian-relay-connector)
(tags `vitruvian-relay-connector-v<version>`), then:

```
v=0.1.1; base=https://github.com/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v$v
cd "$(mktemp -d)" && curl -fL --remote-name-all "$base/vrelay-$v-darwin-arm64.tar.gz" "$base/vrelay-$v-darwin-arm64.tar.gz.sha256"
shasum -a 256 -c "vrelay-$v-darwin-arm64.tar.gz.sha256" && tar -xzf "vrelay-$v-darwin-arm64.tar.gz"
"vrelay-$v/install" --from "vrelay-$v"
```

The two bare binaries in a release (`vrelay` and `install`) and the app
bundle (`Vitruvian Desktop Relay.app`, with the setup window inside it) are
signed with our Developer ID and notarized. Nothing is stapled, on purpose:
stapling writes the ticket into the app (`Contents/CodeResources`), and the
signed `install` holds the app's hash as it was built, so every `install
--from` would then refuse the app. A release fetched with `curl`, as above,
is not marked as downloaded, so macOS never looks for a stapled ticket; it
can still look the ticket up online by the code's hash.
`install --from` checks the signature and refuses a binary that does not
have one; it never signs anything itself. The rest of the tarball is not
signed, so it is pinned by the signed `install`: when the release is built,
the hashes of `node_modules/` (the code that runs remote calls) and of
`plugin/` are written into `install` before it is signed (every path, every
byte, whether each file is executable, links as links), and the plists are
compiled into it. The signed `vrelay` is pinned the same way (its SHA-256 is
sealed into `install` too), so a different, validly signed `vrelay` (an older
one, say) cannot be paired with this `install`. `install --from` recomputes
those hashes first, before it
copies anything, and refuses on any difference, including one changed byte; a
Bazel-built `install` carries no hashes and refuses `--from`. So swapping
the tarball and its `.sha256` together does not get changed code installed.
`install --verify-payload <folder>` runs only that check. `"vrelay-$v/install" --uninstall`
removes vrelay again.

**From a checkout.**

```
bazel run //apps/suites/vitruvian-relay/connector/scripts:install    # -- --unsigned, -- --node <path>
bazel run //apps/suites/vitruvian-relay/connector/scripts:uninstall
```

This installer signs the binary with your Developer ID. To put the setup
window in the app too, build it (`bazel build --config=macos-app
//apps/suites/vitruvian-relay/connector/setup:VitruvianDesktopRelaySetup`) and
add `--setup-app bazel-bin/apps/suites/vitruvian-relay/connector/setup/VitruvianDesktopRelaySetup.zip`
(`scripts:package` takes the same flag). Either way it copies
desktop-commander next to the binary, checks that search works, and only then
replaces a running agent. If loading the new copy fails it puts the old one
back and starts it. Uninstall keeps your sign-in, device key, rules and logs.
A new install ends by suggesting `vrelay permissions` (see macOS permissions).

## macOS permissions

macOS asks before a program opens some folders or controls another app. vrelay
runs inside an app called **Vitruvian Desktop Relay**, so those dialogs say
"Vitruvian Desktop Relay", not "vrelay" or Terminal. The best time to answer
them is once, at setup, not in the middle of a remote call.

```
~/.local/share/vrelay/vrelay permissions
```

On the Mac's own screen it opens the **setup window** (the app **Vitruvian
Desktop Relay Setup**, inside the vrelay app) and prints "Opened the setup
window. To do it here instead: vrelay permissions --terminal". Over SSH (when
`SSH_CONNECTION`, `SSH_CLIENT` or `SSH_TTY` is set), with `--terminal`, with a
release that ships without the setup app, or if opening it fails, it asks in the terminal
instead, as described below. That needs a terminal on the Mac, with vrelay
running. Opening Vitruvian Desktop Relay itself (a double-click, or `open`)
also opens the setup window: `vrelay` with no arguments opens it only when it is
opened as an app (no terminal, and not over SSH); in a terminal, or from a script
or over SSH, it prints its usage as before. If `vrelay permissions` can't open the
window, it says so on stderr and asks in the terminal instead. `vrelay` with no
arguments has no terminal to fall back to: if it can't open the window, it prints
"Couldn't open the setup window." and its usage on stderr and exits 1, so a failed
double-click shows nothing at all. Vrelay tells SSH by `SSH_CONNECTION`,
`SSH_CLIENT` and `SSH_TTY`, so a tmux pane started at the Mac and used later over
SSH may still count as a screen session: use `vrelay permissions --terminal`
there. (The installer ends by suggesting `vrelay permissions`, and
`vrelay login` offers to run it.) If a dialog is still open
on the Mac, answer it first: vrelay asks one thing at a time. It asks, one
question at a time:

- **Folders.** Desktop, Documents and Downloads, if `allowed_folders` in
  `rules.toml` reaches into them. It then makes macOS show its dialogs on the
  Mac's screen. Answer them there.
- **Optional, each off unless you say yes.** These four default to no.
  - AppleScript: lets remote calls control other apps. Risk: it can drive
    anything you could.
  - Accessibility: lets remote calls press keys and click. Risk: it also lets
    them read what apps show. macOS only adds the app to the list switched
    off, so it is switched on in System Settings (see below).
  - Screen Recording (its pane is called Screen & System Audio Recording):
    lets remote calls see your screen. Risk: they can see
    everything on it. macOS often shows no dialog for it, so it is switched on
    in System Settings too (see below).
  - Full Disk Access: reaches everything, including Mail, Messages and other
    apps' data. Most people should say no. macOS has no dialog for this one
    (see below).

Once the dialogs are done, it walks you through the ones you chose that are
still off, in this order: Accessibility, Screen Recording, Full Disk Access.
One System Settings pane at a time: it opens the pane, shows Vitruvian Desktop
Relay in Finder (once, with the first), and says what to do: switch it on, or
click + and drag the app in if it isn't listed (for Full Disk Access, click +
below the list and drag the app in; if it's already listed, switch it on). It
then asks vrelay to check again every two seconds (this only re-reads the
permissions; it does not reload your rules), and when a check made after the
last ask reads the item as allowed it prints that and opens the next pane. It
says up front that each item gets three minutes, timed on a clock that does not
jump with the Mac's clock; after that it says the item isn't on yet and moves on
(run `vrelay permissions` again any time). If vrelay restarts in between
(macOS can offer "Quit & Reopen" after Screen Recording), the walk waits.

It never asks anything with no terminal to answer in, and it stops with an
error if vrelay is not running. If some dialogs are still unanswered after
about two minutes, it says so; run it again any time. If vrelay restarts while
it is asking, or can't ask, it says that within seconds.

**See where things stand.** `vrelay status` and the MCP `status` tool end with
a Permissions block: each item is allowed, not allowed, not asked yet or
unknown. Right after vrelay starts it says "Permissions: being checked; try
again in a minute." If the checks stop landing (one hangs every time), after
three minutes it says "Permissions: the last check didn't finish. vrelay keeps
trying; if this stays, restart vrelay." If vrelay isn't running, or is an older version, it says
"Permissions: not known (vrelay is not running, or is older than this
version)." While dialogs are open it adds "Waiting for an answer on
the Mac". If nothing has been asked yet it points at `vrelay permissions`. The
block is refreshed every minute, so it can lag a change by that long. Each
check runs in a short-lived process of its own (the hidden
`vrelay permissions --probe`), because macOS answers one long-running process
with what it said the first time, whatever you change later. If that process
fails or takes more than 30 seconds, every item reads "unknown" and
the log says why, never an older answer.
One exception: macOS cannot answer for AppleScript while System Events isn't
running (it says -600), so the agent keeps the last allowed or not allowed it
saw (in memory only, for the same app, forgotten at a restart or if the app
moves) and shows that instead of "unknown", marked "(last checked while System
Events was running)". It can be out of date: a change made in System Settings
while System Events isn't running shows once System Events runs, or after
`vrelay permissions`. A "not asked yet" read while System Events is running
clears it.

**A blocked call can say how to fix it.** The result gets one added line:
where to turn the switch on (System Settings → Privacy & Security → the right
pane → Vitruvian Desktop Relay), or to run `vrelay permissions` on the Mac. It is added
only when all of these hold:

- the first 512 bytes of the result contain `EPERM` as a whole word,
  "operation not permitted" in any case, or osascript's refusal "Not
  authorized to send Apple events" (error -1743) in any case, which always
  points at AppleScript (the Automation pane);
- the result is at most 4096 bytes;
- the matching switch isn't already shown as allowed;
- the added line still fits inside the size limit for a result.

Accessibility refusals don't get a hint. AppleScript refusals get one when
they say "Not authorized to send Apple events".

Long output, or a result too big to fit the line, gets nothing added. This is
a text match, not proof that macOS was the cause: a short file that happens to
start with those words can get the hint too.

**A dialog can still appear later.** Anything you skipped, or another folder
such as iCloud Drive or a removable drive, asks the first time a call needs it.
That call waits until someone answers, for at most 90 seconds
(`CALL_BUDGET_SECS`). If nobody is at the Mac, it fails.

Good to know:

- **Don't Allow sticks.** macOS does not ask again, and the call fails. Turn it
  on in System Settings → Privacy & Security, under the pane for that item
  (Files & Folders, Automation, Accessibility, Screen & System Audio Recording, or Full Disk
  Access) → Vitruvian Desktop Relay.
- **Other apps' data may be refused with no dialog.** When vrelay tried to read
  another app's data on a Mac running macOS 27, macOS refused it without asking.
  Full Disk Access is the switch macOS provides for that. Turn it on only if you
  want remote calls to reach everything on the Mac.
- **Updates keep your answers.** macOS recognises Vitruvian Desktop Relay by where it is
  installed and by our signature, and every release keeps both. A copy signed
  any other way (`--unsigned`, or by another developer) looks like a new program
  to macOS, so it asks again.
- **Upgrading from 0.1.5 or older asks once more.** Before this, macOS
  knew the plain `vrelay` file. Now it runs the app, which is a new program to
  macOS. Run `vrelay permissions` again after the update.

## Releases and updates

A merged `fix` or `feat` to this folder makes release-please open a release PR.
When that PR merges, the release workflow
(`.github/workflows/vitruvian-relay-connector-release.yaml`) builds
`scripts:package`, signs and notarizes it, and attaches
`vrelay-<version>-darwin-arm64.tar.gz`, its `.sha256` and the Claude Desktop
extension `vitruvian-desktop-relay-mcp-<version>.mcpb` to the GitHub release
`vitruvian-relay-connector-v<version>`; the job fails unless all three are on it. The version lives in `src/version.rs`
(release-please edits it), not in `Cargo.toml`.

The tarball is written as plain `ustar` (`tar --format ustar`; `package` fails
rather than write another format). A ustar link holds at most 100 bytes of
target, which a few of pnpm's store links exceed, so `package` gives the store
folders those links name a short name (`s-` and 12 hex digits of the old
name's SHA-256) and rewrites the links to match; every package still resolves
to the same package.

**Auto-update.** The installer also loads a second LaunchAgent,
`com.vitruvian.vrelay.update`, which runs `vrelay update` when you log in and
every 6 hours. It reads the newest release tag the way `git ls-remote` does
(one small request to `github.com`, no token; not GitHub's REST API, whose
60-an-hour limit for unauthenticated callers is shared by everyone behind the
same address) and does nothing unless it is newer than the vrelay you have.
If it is, it installs it by itself, keeping your sign-in, device key and
rules. It refuses, and tells you why in `~/Library/Logs/vrelay/update.log`, when:

- the tarball does not match its `.sha256`;
- the unpacked `node_modules/` (or `plugin/`) is not what the release's signed
  `install` was built with (the installer's own check, see above);
- the tarball is not safe to unpack. It is read before anything is written, by
  a small reader that and `tar` must see the same archive through, so the
  release is plain `ustar` and the reader accepts only files, folders and
  symlinks: any other entry type (PAX headers, GNU long names or sparse files,
  hard links, devices, fifos) is refused by its type alone. Also refused: an
  absolute path or a `..`, a symlink (the whole archive is modelled, and chains
  of links followed, up to 40) that leaves the release folder, an entry
  written through a symlink, a setuid or setgid mode, more than 100,000
  entries (the real one has about 29,000), a file over 256 MiB (the largest
  real one is 18 MB) or an expansion past 1 GiB (the real one is about
  232 MB), or anything that is not one `vrelay-<version>/` folder;
- `vrelay` or `install` in it fail `codesign --verify --strict` against the
  requirement "a Developer ID Application certificate of the same Team ID as
  the vrelay that is running" (`anchor apple generic`, that team in the
  certificate's subject, and the Developer ID intermediate and leaf extensions;
  an Apple Development or Mac App Store certificate of that team does not
  pass). The running vrelay must itself be Developer ID signed: an unsigned
  one, such as `--unsigned`, or one signed with a development certificate,
  never updates;
- either binary is not built for arm64 (checked from the Mach-O header
  before either is run);
- the release is older than what you have, or its `vrelay` does not report
  the version its tag says;
- the tag is not exactly `vitruvian-relay-connector-vMAJOR.MINOR.PATCH`;
- this is not an Apple silicon Mac.

An update stops desktop-commander, which cuts off a call in progress, so when
`status.json` says calls are running the update is put off to the next run
(`deferred:` in `update.log`) and goes ahead anyway once it has waited 24
hours (the wait is counted from the first deferral, and a failed attempt does
not restart it). A call that starts in the moments `status.json` does not show
yet is not cut off either: told to stop (SIGTERM), `vrelay run` takes no new
call (it answers "vrelay is restarting"), lets the running ones finish and
send their results for up to 10 seconds (then sends what is left, 2 more at most), and exits inside a 22 second budget, which a watchdog enforces, under launchd's 30. Nothing installs while another install, uninstall or update runs (they
share a lock; a second one waits up to two minutes, then says so and changes
nothing). The installer waits for the running agent to stop as long as launchd
allows it (the `ExitTimeOut` in its plist, set to 30 s, plus 5 s), and loads the
update agent last, after the plugins. The environment variable `VRELAY_STOP_BUDGET_MS` can only shorten the 22 second stop budget, never lengthen it (it exists for the stop test; a short value drops unsent results and kills desktop-commander at that deadline).

Each attempt is one line in `update.log`. If GitHub is rate limiting this Mac
(HTTP 403 or 429) or cannot be reached (no network, DNS, a timeout, a dropped
connection), that is not an error: it logs one "will try again later" line,
exits 0, and asks again at the next run. A fault that waiting does not cure (a
TLS or certificate error, another HTTP error) is logged as `failed:`. To look without installing, run
`vrelay update --check`.

**Turning it off.** `vrelay update --disable` (and `--enable` to undo it), or
`VRELAY_AUTO_UPDATE=0` in the environment. While it is off, `vrelay update`
does nothing and the agent only logs that it skipped. Do this if you install
vrelay from a checkout and want your own build to stay: a build signed with
the same Developer ID is otherwise replaced by the newest release at the next
check.

## Agent plugins

**Names.** The plugin follows the repository's convention for an MCP listing
(`vitruvian-tesla-mcp`, `vitruvian-slack-mcp`): id `vitruvian-desktop-relay-mcp`, title "Vitruvian
Desktop Relay MCP", and one description everywhere (the manifests, the Claude
Code marketplace, the site, the registry): "Check on and control Vitruvian
Desktop Relay on this Mac. Needs the vrelay connector installed." The Mac
program keeps its own names: the `vrelay` command, `vrelay-<v>-darwin-arm64.tar.gz`,
the `vitruvian-relay-connector` tags, the LaunchAgent labels, the Keychain
service and the file paths. (An earlier version used the id `vitruvian-relay`:
`vrelay agents install` and `uninstall` remove what it wrote under that name,
recognised by where it put it, its marker files and the shape of the entry, so
nothing is listed twice and anything of that name that is not vrelay's is left
alone.)

vrelay ships as a plugin for Claude Code, Claude Desktop, Codex, Antigravity
and OpenCode: two skills (`vrelay-setup`: install, sign in, add the
URL in Claude, the rules; `vrelay-control`: status, pause, reload,
recent calls, updates) and an MCP server, `vrelay mcp`, that the agent uses to
check on and control the connector. The plugin lives in `plugin/` and is built
into the binary, so what `vrelay agents install` writes is what ships here.

```
~/.local/share/vrelay/vrelay agents install     # [--agents codex,opencode] [--command <path to vrelay>]
~/.local/share/vrelay/vrelay agents uninstall
```

The installer runs `agents install` after every successful install (an
auto-update included, so the plugin files follow the version) and `uninstall`
runs `agents uninstall`. Both are best effort: a failure there is printed and
logged to `~/Library/Logs/vrelay/agents.log`, never an install failure. It is
safe to repeat. Every agent is pointed at the vrelay doing the install by its
full path, never at whatever is on `PATH`, and vrelay refuses to do that from a
build or temporary folder (Bazel output, `target/debug`, `/tmp`, `$TMPDIR`):
install it first, or name the copy you mean with `--command`. Nothing is ever
overwritten that is not this plugin's.

| Agent | What `agents install` does |
|---|---|
| Claude Code | Writes a one-plugin marketplace to `~/Library/Application Support/vrelay/agents/claude-code` and installs it with `claude plugin` (user scope); an update asks Claude Code to take the new files. A `vitruvian-relay` marketplace registered from elsewhere (a checkout) is moved over, and put back if that fails |
| Claude Desktop | Adds `mcpServers.vitruvian-desktop-relay-mcp` to `~/Library/Application Support/Claude/claude_desktop_config.json` (made if it is not there) running the installed vrelay with `mcp`. Only that entry is added or removed, in the file's own indentation and line endings, every other byte as it was; an entry of that name that vrelay did not write (anything but `command` = a `vrelay` and `args` = `["mcp"]`) is left alone and the install says so. Quit and reopen Claude Desktop afterwards |
| Codex | Writes a one-plugin marketplace to `.../vrelay/agents/codex` and installs it with `codex plugin marketplace add` and `codex plugin add`: Codex's own plugin mechanism, which carries the skills and the MCP server together and is removed by `codex plugin remove`, with no hand edit of `~/.codex/config.toml` |
| Antigravity | Writes the plugin folder `~/.gemini/config/plugins/vitruvian-desktop-relay-mcp` (a link or another plugin's folder is refused). Its MCP server is keyed `vrelay` there, not `vitruvian-desktop-relay-mcp` like everywhere else: Antigravity names each tool `mcp_<plugin>_<server>_<tool>` and drops any name over 64 characters, and the long key left room for four characters, so no tool loaded (a test holds every tool to the limit). A folder an earlier version wrote with the long key is rewritten in place |
| Gemini CLI | Not supported any more (Google deprecated it): nothing is written, and `--agents gemini` is refused. With no `--agents` list or with `--agents all`, `agents install` and `agents uninstall` remove a Gemini CLI extension that an earlier vrelay installed (`gemini extensions uninstall`, or its folder deleted when `gemini` is not on `PATH`) and say so; an extension of that name that vrelay did not install is left alone and reported. Antigravity (the `agy` CLI) is the Gemini-family agent that is supported |
| OpenCode | `opencode mcp add --global` plus the skills in `~/.config/opencode/skills`; uninstall removes the entry from `opencode.jsonc` and keeps every other byte, comments included |

`vrelay mcp` has six tools: `status`, `pause`, `reload_rules`, `list_tools`,
`recent_calls` (newest first, at most 100, from `calls.log`) and
`check_for_update` (what `vrelay update --check` says). They are annotated
(`readOnlyHint` and the rest).
**It cannot sign in or out, cannot edit the rules, and cannot resume**: there
is no such tool, and tests hold that, and that the sign-in, the device key and
`rules.toml` (apart from the `paused` line, which `pause` can only set to
true) are untouched after every tool has run. `pause` is your kill switch, and
an agent on this Mac, one that has read hostile text for instance, must not be
able to undo it, so turning remote access back on is `vrelay resume`, in a
terminal, by you. `recent_calls` shows when, which tool and what happened, and only the
*names* of the arguments, never their values (paths, commands and contents stay
in your own `calls.log`).

**It follows updates.** An agent can keep `vrelay mcp` running for days, and
vrelay updates itself every 6 hours. Before each message, the server checks
the program it was started from (`~/.local/share/vrelay/vrelay`, a link into
the app). Once an update has replaced that program, the server hands over to
the new one in the same process, with the same connection to the agent, and
passes on anything it had read but not yet answered. The agent does not see
any of this, and the tools always answer as the vrelay that is installed.
Before this, a server started on 0.1.7 still said 0.1.7, and said an update
was waiting, long after the Mac had installed 0.1.15. A server that
started before this change (0.1.15 or older) does not hand over: restart the
agent once, or wait for its next session.

**Claude Desktop extension.** The release also holds `vitruvian-desktop-relay-mcp-<version>.mcpb`,
for people who would rather click an extension than have a config file edited
(open it in Claude Desktop). It is a zip of `plugin/claude-desktop/`: a
`manifest.json` ([MCPB spec](https://github.com/anthropics/mcpb/blob/main/MANIFEST.md)
0.3, `server.type` `binary`) and `server/launch.sh`, which runs the installed
`~/.local/share/vrelay/vrelay mcp` and says how to install it if it is not
there. So it holds no binary of its own, has nothing to sign or notarize, and
cannot fall behind the vrelay that runs. It is not itself signed (`mcpb sign`),
so Claude Desktop shows it as unsigned. Use it or `agents install` for Claude
Desktop, not both: both are called `vitruvian-desktop-relay-mcp`.

*Why the `.mcpb` is not in the payload hash.* `install --from` and `vrelay
update` never read it. A person installs it by hand, it runs only what is
already installed (which was checked when it was installed), and `package`
builds it from `plugin/claude-desktop/` in the release folder after it is
sealed, so it is made of the very files the signed `install` pins; a test holds
that its launcher is the command every other manifest runs. `publish` refuses
to upload an extension whose manifest is not this release's version.

**Official MCP Registry.** Each release lists the extension in the Official MCP
Registry (registry.modelcontextprotocol.io) as
`io.github.VitruvianSoftware/vitruvian-desktop-relay-mcp`, from `server.json` here: an `mcpb`
package whose `identifier` is the release's
`vitruvian-desktop-relay-mcp-<version>.mcpb` download URL, with its `fileSha256` and `stdio`
transport. The registry limits a description to 100 characters, so the
install link is the entry's `websiteUrl` (this README's install section) and
the description says plainly that the connector must be installed. The
registry checks a GitHub release URL that contains "mcp" and does not look
inside the `.mcpb`, so nothing is added to the manifest for it. The release
workflow's last job, with `id-token: write` held by that job alone, downloads a
pinned, hash-checked `mcp-publisher`, fills the version, URL and the uploaded
file's SHA-256 into `server.json`, runs `mcp-publisher validate`, skips a
version that is already listed, and publishes keylessly. The committed
`server.json` carries a placeholder URL and hash (release-please moves only its
`version`); a test holds its name, version, URL shape and description against
the plugin manifests, `publish` and the plugin version.

**The site.** vitruviansoftware.dev lists it three ways: the product (Projects),
the connector download (Downloads: added by the daily `site-sync-downloads`
run when the first release exists, then kept current by it), and the plugin
(AI extensions, with the steps in order: install the connector, sign in, then
the plugin for each agent).

The plugin's version moves with the connector's: release-please bumps
`plugin/*/plugin.json`, `plugin/plugin.json` and
`plugin/claude-desktop/manifest.json` with `src/version.rs`, and a test fails if
they disagree. The plugin is also listed in the repository's Claude Code
marketplace (`claude plugin marketplace add VitruvianSoftware/vitruvian-core`,
then `claude plugin install vitruvian-desktop-relay-mcp`), whose launcher runs the same
installed vrelay.

Codex reads that same marketplace straight from GitHub, with no vrelay needed
to set it up:

```
codex plugin marketplace add VitruvianSoftware/vitruvian-core --sparse .claude-plugin --sparse apps/suites/vitruvian-relay/connector/plugin
codex plugin add vitruvian-desktop-relay-mcp@vitruvian-core
```

As with Claude Code, install the connector and sign in first: the plugin only
starts the vrelay that is installed (and says how to install it if there is
none). `vrelay agents install --agents codex` is the step to prefer, since it
also keeps the plugin current when vrelay updates; use one or the other, not
both, as each lists the plugin under its own marketplace. (Checked with
codex-cli 0.174.0 in a scratch `CODEX_HOME`, installing 0.1.1.)

## Commands

The install does not put `vrelay` on your `PATH`. `vrelay` below means
`~/.local/share/vrelay/vrelay`: run it by that path, or add
`alias vrelay=~/.local/share/vrelay/vrelay` to your shell profile. You don't
need to start it yourself: the LaunchAgent runs `vrelay run` (from inside the app) at login
and restarts it if it stops.

| Command | What it does |
|---|---|
| `vrelay login [--name <name>]` | Signs in (device flow) and registers this Mac under `--name` (default: what System Settings calls it); prints the URL to add in Claude. A Mac that is already registered keeps its URL |
| `vrelay status` | Sign-in, device, link state, whether the Mac is being kept awake, which rules are in use, and what macOS allows vrelay to reach (folders, Full Disk Access, AppleScript, Accessibility, Screen Recording) |
| `vrelay permissions [--terminal]` | Sets up the macOS permissions in advance. On the Mac's screen it opens the setup window; over SSH, with `--terminal`, or without the setup app, it asks in the terminal: your folders, then AppleScript, Accessibility, Screen Recording and Full Disk Access (see macOS permissions). The terminal flow needs vrelay running |
| `vrelay pause` | No tools visible, every call refused, at once. The relay's `shutdown` tool does the same |
| `vrelay resume` | Undoes `pause`. Terminal only: `vrelay mcp` deliberately has no tool for it |
| `vrelay reload` | Re-reads `rules.toml` after you edit it (until then the old rules stay in use) |
| `vrelay logout` | Removes the sign-in and the device key; the running agent drops its link |
| `vrelay courier connect\|disconnect` | Adds Vitruvian Courier's read tools to what the relay sees, or takes them away (see Vitruvian Courier). `connect` reads the token from stdin without showing it |
| `vrelay tools` | Lists desktop-commander's tools and what the rules do with each (`--raw` for its own list). It lists desktop-commander's tools only: vrelay's own tools (`vrelay_*`, `job_*`, `shutdown`, `run_reviewed_call`, `reviewed_run_output`, `track_ui_event`) are not in it |
| `vrelay version` | Prints the version |
| `vrelay update [--check\|--disable\|--enable]` | Installs the newest release if there is one (see Releases and updates); `--check` only says whether there is; `--disable` / `--enable` turn automatic updates off / on |
| `vrelay mcp` | A stdio MCP server for an agent on this Mac: `status`, `pause`, `reload_rules`, `list_tools`, `recent_calls`, `check_for_update` (see Agent plugins; no resume: that stays here, in a terminal) |
| `vrelay agents install\|uninstall [--agents <list>] [--command <path>]` | Sets the plugin up in, or takes it out of, Claude Code, Claude Desktop, Codex, Antigravity and OpenCode (and removes what an earlier vrelay put in Gemini CLI) |
| `vrelay run` | The agent itself (launchd runs it) |

### Over SSH

macOS does not let a process in an SSH session use the login Keychain, even
when you are also logged in at the Mac's desktop and the Keychain is unlocked
(it answers "User interaction is not allowed", error -25308; a locked Keychain
with nobody to ask gives the same answer). When that happens, `vrelay login`,
`logout` and `status` run themselves again as a one-off launchd job in your
desktop session, where the Keychain answers, and show you its output as it
arrives (so the URL and code from `login` appear at once). The exit code is
the job's. The job's files are removed when it ends, also on Ctrl-C and when
the SSH connection drops (if vrelay itself is killed, the job notices within a
second, stops, and removes them). A run that takes too long is stopped: `login`
after the code it printed has expired (10 minutes if it printed none), the
others after 60 seconds. No password is asked and nothing appears on the screen.

If nobody is logged in at the Mac's desktop there is nothing to run it in:
`login` and `logout` say so and fail; log in at the Mac (or with Screen
Sharing) and run the command again. `status` then prints `Sign-in:  unknown`
(never "signed out", which it cannot know) and **exits 1**, so a script can tell
"signed in or out" (0) from "could not tell" (1); if the running vrelay's link
is connected it adds that you are signed in as far as that vrelay is concerned.
The LaunchAgent (`vrelay run`) is not affected: it already runs in the desktop
session.

## Vitruvian Courier

vrelay can also pass on [Vitruvian Courier](../../../desktop/vitruvian-courier)'s
tools, **read tools only**, so an AI app connected to the relay can search
and read your chats. They appear in the same connector, named with a
`courier_` prefix:

| Relay tool | Courier tool |
|---|---|
| `courier_get_accounts` | `get_accounts` |
| `courier_search` | `search` |
| `courier_search_chats` | `search_chats` |
| `courier_search_messages` | `search_messages` |
| `courier_get_chat` | `get_chat` |
| `courier_list_messages` | `list_messages` |
| `courier_search_docs` | `search_docs` |

Courier's other tools (`send_message`, `send_file`, `archive_chat`,
`set_chat_reminder`, `clear_chat_reminder`, `focus_app`, and any tool a later
Courier adds) are never listed, and a call for one is refused in vrelay before
it reaches Courier, whatever `rules.toml` says (`prompts = "off"` included).
The list is in the code (`src/courier.rs`, `READ_TOOLS`), not in the rules
file, so widening it is a reviewed change. Write tools can come later behind
an approval step.

**Setting it up.**

1. In Vitruvian Courier, open Settings → Integrations, turn on **Allow
   connections**, and create a connection for vrelay with **Can send
   messages** off. Copy its token.
2. Run `vrelay courier connect` and paste the token (it isn't shown), or pipe
   it in: `pbpaste | vrelay courier connect`. vrelay keeps it in the login
   Keychain (service `dev.vitruvian.vrelay`, account `courier_token`; with
   `VRELAY_SECRETS=file`, `courier.token`, 0600) and tells the running agent
   to list the new tools.

`vrelay courier disconnect` forgets the token and takes the tools away. To
point vrelay at a Courier engine somewhere other than
`/Applications/Vitruvian Courier.app/Contents/Helpers/vitruvian-courier-engine`,
set `VRELAY_COURIER_ENGINE`.

**How it works.** vrelay runs Courier's own stdio bridge,
`vitruvian-courier-engine mcp-stdio`, as a second local server beside
desktop-commander, with the token in its environment
(`VITRUVIAN_COURIER_TOKEN`). The bridge talks to Courier's local API on
127.0.0.1. The token never leaves the Mac: it is not in any frame to the
relay, in `status.json`, `calls.log` or `vrelay.log`. Courier is started the
first time the tools are listed, and again when the token changes. If Courier
isn't running, the Mac connects with desktop-commander's tools alone; once
Courier is up, `vrelay reload` lists its tools. Your rules apply to the
`courier_` names like any other tool (`hidden`, `no_prompt`, the Allow /
Deny dialog).

```mermaid
sequenceDiagram
  participant AI as Claude
  participant R as Relay server
  participant V as vrelay (Mac)
  participant C as Courier mcp-stdio
  participant L as Courier local API
  AI->>R: tools/call courier_search_messages
  R->>V: call frame
  V->>V: in READ_TOOLS? your rules
  V->>C: tools/call search_messages
  C->>L: MCP over HTTP, bearer token
  L-->>C: result
  C-->>V: result
  V-->>R: result frame
  R-->>AI: result
  AI->>R: tools/call courier_send_message
  R->>V: call frame
  V-->>R: refused: not available through the relay
```

## vrelay's own diagnostics

Beside desktop-commander's and Courier's tools, vrelay offers three tools of
its own, so an agent can check this Mac's relay without you pasting anything:

| Relay tool | What it returns |
|---|---|
| `vrelay_status` | What `vrelay status` prints: sign-in, device, link, rules, permissions |
| `vrelay_version` | This vrelay's version and platform |
| `vrelay_log_tail` | The last lines of `~/Library/Logs/vrelay/vrelay.log` (`lines`, default 200, at most 2000; at most 256 KiB read) |

They only read. There is no tool to install, update, reload, restart, pause,
sign in or out, edit `rules.toml` or connect Courier, and they take no path,
so they read nothing but those files. Any other `vrelay_` name is neither
listed nor callable, whatever `rules.toml` says; the list is in the code
(`src/diagnostics.rs`, `TOOLS`). Everything they return is redacted first
(`src/redact.rs`): every secret vrelay has saved (the sign-in tokens, the
Courier token, the device key) wherever it appears, and anything shaped like
a secret (`Bearer …`, JWTs, `ghp_…`-style tokens, the value of any `token`,
`secret`, `password`, `Authorization` or `Cookie` key). Your rules apply to
them like any other tool (`hidden`, `no_prompt`, the Allow / Deny dialog).

`vrelay_log_tail` reads a file under `~/Library/Logs/vrelay`, a folder remote
file tools may not touch (ruling R17). That ruling keeps callers away from
vrelay's secrets and from `calls.log`; this tool reads only `vrelay.log`, only
its end, and only after redaction.

## Background jobs

A call through the relay has to finish within 90 seconds, and its answer is
lost if the relay connection drops first. For a long command (an update, a
build, a download), an agent starts a background job instead:

| Relay tool | What it does | Decided by your rules as |
|---|---|---|
| `job_start` | Runs `command` with `<shell> -c` (your login shell unless `shell` is given) and answers at once with a job id (`j_` and 16 hex characters), after waiting `wait_seconds` (default 2, at most 30) for early output | `start_process` |
| `job_output` | The job's state (`running`, `exited` with `exit_code`, `stopped`, `signalled`, `failed_to_start`) and its output from byte `offset`, at most 256 KiB per answer; `wait_seconds` waits for new output or the end | `read_process_output` |
| `job_list` | Every job, newest first | `list_sessions` |
| `job_cancel` | Stops a job and everything it started: SIGTERM to its process group, SIGKILL 3 seconds later | `force_terminate` |

```mermaid
sequenceDiagram
  participant AI as Claude
  participant V as vrelay
  participant J as the job
  AI->>V: job_start {command}
  V->>V: rules decide as start_process (dialog if they say ask)
  V->>J: sh -c command, own process group
  V-->>AI: job_id, first output
  Note over AI,V: the relay connection drops and comes back
  AI->>V: job_output {job_id, offset}
  V-->>AI: state, output from offset, next_offset
```

- **Same approval as a terminal command.** Each job tool is decided exactly
  as its desktop-commander twin in the table, with the same arguments:
  `prompts`, `no_prompt_commands`, "Allow for session", `hidden`, pause and
  vrelay's guarded folders apply to `job_start` just as to `start_process`.
  Hiding the twin hides the job tool; naming a job tool in `no_prompt`
  changes nothing. With `prompts = "off"` jobs run without a dialog, as
  commands do. The dialog, when there is one, reads `job_start: command=…`.
- **Survives a dropped connection.** Jobs belong to the vrelay process, not
  to a call, so a reconnect leaves them running. Reading the same `offset`
  again gives the same bytes, so a retried read loses nothing; pass the
  `next_offset` of the last answer to get only what is new.
- **Ends with vrelay.** Each job runs in its own process group, killed when
  vrelay stops or restarts (an update, `vrelay reload` does not restart it).
  A job still running after 12 hours is stopped. `vrelay pause` refuses
  every job call, as it does every other call, but leaves running jobs
  running; vrelay quitting or restarting ends them.
- **Bounded.** Each job keeps the last 1 MiB of its output (stdout and stderr
  together); `output_dropped_before` says how much came before. At most 8 run
  at once and 32 are kept; a finished job is forgotten an hour after it ends.
  `stdin` is closed: for an interactive program use `start_process`.

The code is `src/jobs.rs`.

## Files

| Where | What |
|---|---|
| `~/Library/Application Support/vrelay/` (`VRELAY_HOME`) | `device.json`, `rules.toml`, `status.json`, `seen_calls.jsonl`; folder 0700. The sign-in and the device key are in the login Keychain (service `dev.vitruvian.vrelay`, accounts `tokens`, `device_key` and, after `vrelay courier connect`, `courier_token`); a `token.json` or `device.key` left by an older vrelay is moved there the first time it runs. `VRELAY_SECRETS=file` keeps them as `token.json` and `device.key` (0600) instead |
| `~/Library/Logs/vrelay/` (`VRELAY_LOG_DIR`) | `calls.log` (every call, arguments included, 0600, 10 MiB then rotated), `vrelay.log` (the agent's own output, cut back past 10 MiB), `update.log` (one line per update attempt, 256 KiB then rotated), `update-agent.log` (what the update agent printed) and `agents.log` (one line per `vrelay agents` run, 256 KiB then rotated) |
| `~/.local/share/vrelay/` | `Vitruvian Desktop Relay.app` (the program), `vrelay` (a link into the app, so the path stays the same), desktop-commander and `bridge.json` |
| `~/Library/LaunchAgents/com.vitruvian.vrelay.plist` | The LaunchAgent (runs the program inside the app) |
| `~/Library/LaunchAgents/com.vitruvian.vrelay.update.plist` | The update agent (`vrelay update` at login and every 6 hours) |
| `<state folder>/auto-update-off` | Present while `vrelay update --disable` is in force |
| `<state folder>/agents/` | What `vrelay agents install` writes for Claude Code and Codex (a marketplace folder each; an earlier vrelay also kept Gemini CLI's extension source here, which `agents install` and `uninstall` remove); removed by `agents uninstall` |

A remote call that names a path in these folders, or in
`~/.claude-server-commander` (desktop-commander's own log), is refused,
however the path is written (`~`, `..`, a symlink), and a search rooted at or
above them asks first. That is not a wall: a search or a terminal command you
approve can still read them (spec §7, §11 item 17).

## Rules

`rules.toml` decides what the relay sees: `hidden` tools are never
shown or callable, tools in `no_prompt` (reads, by default) run without
asking, and everything else shows an Allow / Deny dialog first. `paused =
true` turns everything off; use `vrelay pause` / `resume`, which also
reload. The relay cannot edit `rules.toml`; it lives on your Mac.

By default nothing is hidden (`hidden = []`): every tool desktop-commander
lists is shown, and so are the three vrelay adds for desktop-commander parity
([below](#tools-only-vrelay-lists)). That includes its settings tools
(`get_config`, `set_config_value`), its call history
(`get_recent_tool_calls`), `give_feedback_to_desktop_commander` and the review
tools below.

With `prompts = "on"` (the default) these ask first, like any other tool that
is not a plain read. With `prompts = "off"` they run without a dialog, like
every other visible tool. `set_config_value` changes desktop-commander's own
settings, including its blocked commands and allowed folders, so allow it with
care. vrelay's own rules (`hidden`, `paused`, `allowed_folders`) and its
guarded folders still apply on top, and the relay cannot change them.

desktop-commander 0.3.6 also has three tools for running a command its
blocklist stopped, once, after you have looked at it: `review_device_call`,
`prepare_reviewed_call` and `approve_reviewed_call`. vrelay switches them on
(it sets `DC_LOCAL_COMMAND_REVIEW=1` and tells desktop-commander at start-up
that it can show panels, which desktop-commander requires), so they are
listed like the rest. The panel they open is desktop-commander's own, and
vrelay carries it: see [Tool panels](#tool-panels) below, so on the web you can
click through the review like anywhere else.

Of the three, only `approve_reviewed_call` (the run) asks first. Opening the
review (`review_device_call`) and preparing the run (`prepare_reviewed_call`)
never ask, whatever `prompts` says: neither runs anything. Opening the review
only shows the panel. Preparing only checks the command is still blocked and
gives the panel a one-time code that the run spends, once, within a minute.
Asking before them protected nothing, and each extra dialog was one more chance
for the panel to give up waiting. A reviewed command now takes two dialogs (the
blocked `start_process`, then the run) instead of four. `hidden` and `paused`
still refuse them.

So the run's dialog is where you see the command, and it shows it: "Runs once:
start_process: command=…, shell=…" under the code, on the Mac and on the phone.
vrelay remembers, in memory only, which command each code was issued for (the
prepare call's own arguments, which are what desktop-commander binds the code
to), for the code's 60 seconds. A run whose code was not issued through this
vrelay, has expired or was already tried is refused before any dialog, since
its dialog could show only the code. So is a run whose command is too long for
the dialog to show whole (it shows 200 characters of a value, and
desktop-commander accepts commands up to 240): a cut could hide the part that
matters, so run that one in Terminal. At most 10 codes live at once, counting
prepares still on their way (a prepare past that is refused until a code is
spent or expires), so desktop-commander, which keeps 20 and drops the oldest,
never drops one you are about to use.

### Tool panels

Some tools come with a small page that shows their result: a file preview for
`read_file` and `list_directory`, the settings page for `get_config`, and the
review page above. desktop-commander names each tool's page in the tool's
`_meta.ui.resourceUri` (a `ui://` address), and vrelay passes that, and the
tool's title and notes, to the relay as they are. When the AI app wants to show
the page, the relay asks your Mac for it and vrelay reads it from
desktop-commander (or Courier, for a tool of its own that names one).

- **Only a page a listed tool names can be read.** Any other address, any
  other kind of address, and the page of a tool your rules hide are refused,
  and nothing is read. Nothing is read while you are paused. At most four
  pages are read at once, and a page that does not fit in one 4 MiB frame is
  refused rather than cut (a cut page would not work).
- **Reading a page runs nothing and asks nothing.** It is the page the tool's
  server already has. What the page then does, it does by calling tools
  (`approve_reviewed_call` and the like) through the AI app, and those are
  ordinary calls: they go through the same rules and Allow dialogs as any
  other call (the review's two steps that run nothing never ask; see above).
  The relay waits for a panel's call through a slow Allow dialog, instead of
  answering "still waiting" after 10 s as it does for the AI app, which a
  panel could not use.
- **A result carries what the page reads.** The page does not read the tool's
  text. It reads two other parts of the result, `structuredContent` and
  `_meta`, and vrelay now sends both to the relay with the text, and the relay
  passes them to the AI app. That is how the review page shows the command, gets
  its one-time code and confirms that it ran. Without them it said "The app did
  not pass the command review details. Nothing ran." Each is sent only when
  desktop-commander sent a JSON object there. They are never written to
  `calls.log`: `_meta` can hold a one-time approval code, which is a credential
  until it is used. If a result is too big for one frame they are dropped
  first, so the text survives.
- **The log.** Each read is a line in `calls.log` with the tool name
  `resources/read`, what happened (`ok`, `refused`, `error`, `timed_out`,
  `too_big`) and the address. It holds no page content and no arguments.
- **Older relays and older vrelay.** A relay from before panels never asks. A
  vrelay from before panels is never asked either: it says what it can do in
  its `hello` (`features`), and the relay asks only one that says it can read
  pages. Results work the same way: a relay or vrelay from before these parts
  still works with a new one, only without the pages that need them (the
  review page then shows its "did not pass the details" notice).

vrelay also says what Mac it runs on (for example "macOS 27.3, arm64") so the
relay's `list_devices` can show it. That is the system name, version and chip
only.

Older `rules.toml` files may still have `config_allow`. It is still read, and
does nothing now: tools with "config" in the name are no longer hidden.
`vrelay` rewrote an untouched file to the new defaults when it started; a
file you edited keeps your edits, and only a `hidden` list that was still
exactly the old default (the four tools above plus `track_ui_event`) became
`["track_ui_event"]`.

`track_ui_event` is listed now (after 0.1.12): desktop-commander's panels call it to
record a click, and hiding it broke that. An untouched file from 0.1.11 or
0.1.12 (`hidden = ["track_ui_event"]`) gets the new defaults at start; a file
you edited keeps your edits, and only a `hidden` list that is exactly
`["track_ui_event"]` (or the older five-tool list) becomes `[]`. Any other
`hidden` list, `["track_ui_event", "x"]` included, is yours and is left alone.

### Tools only vrelay lists

Desktop Commander's own hosted service offers some tools desktop-commander 0.3.6
does not list. vrelay lists these three itself, by the same names, and one of its own
(`reviewed_run_output`):

| Tool | What it does | Your rules |
|---|---|---|
| `shutdown` | Turns remote access off, exactly as `vrelay pause`: `paused = true` in `rules.toml`, kept across a restart. No tool can reach this Mac until you run `vrelay resume` in a terminal on it. The Mac itself keeps running, and a command already running is not stopped. It takes no arguments. Access is off in the running vrelay the moment the call returns, before anything slow happens. Closing open Allow dialogs and `vrelay status` saying paused are part of that same step. If `rules.toml` cannot be written just then (you are editing it), access is still off, the answer says it lasts only until vrelay restarts, and `vrelay pause` makes it permanent. Until then a plain reload, an edit of the file or a call through the relay does not turn it back on; `vrelay resume` does (while that pause is held, `vrelay status` and `vrelay reload` say so; resume asks the running vrelay to let go of it, and says plainly, and fails, if the running vrelay still has access off). | Never asks (turning access off is always safe), even with `prompts = "on"`. Hide it with `hidden = ["shutdown"]`. |
| `run_reviewed_call` | What the review panel calls when you press Run once (arguments `grant`, and an optional `arguments` that is ignored). vrelay passes it to desktop-commander as `approve_reviewed_call` with `{"approval": grant}`. The grant is the one-time code desktop-commander issued for the one prepared command (desktop-commander makes it 43 characters; vrelay accepts 32 to 64 letters, digits, `-` and `_`, the same as desktop-commander, and refuses anything else before any dialog), so it already names the command: nothing else can run with it, and it works once, within a minute. Listed only while desktop-commander lists `approve_reviewed_call`. | Decided exactly as `approve_reviewed_call` (today: asks first), and hidden when either name is. The dialog shows the grant and the command it was issued for (see above), and never a caller's `arguments`; a grant not issued through this vrelay is refused without a dialog; a call whose grant the dialog could not show (empty, only spaces or invisible characters) is refused without a dialog. There is no "Allow for session" for it, or for `approve_reviewed_call`: each grant names one command you looked at. `calls.log` keeps the call but writes the grant (and `approve_reviewed_call`'s `approval`) as `[redacted]`. |
| `reviewed_run_output` | What the last command run once from the review panel returned, and which command it was (as the run's dialog showed it) and how long ago it ran. It takes no arguments and runs nothing. The panel hands a run's result to the AI app itself (`ui/update-model-context`), but the Claude apps on Android and the web accept that and never pass it to Claude (seen 2026-12-19), so Claude would say it cannot see the output. This tool gives Claude the same result through an ordinary call, and the review's answer tells Claude to use it when the result has not reached it. vrelay keeps only the last run's result, in memory, for 10 minutes: never in a log or a file, and gone when vrelay stops. A read does not use it up. If a later run fails (a second press of Run, say), the answer gives that error first and the earlier result after it; a run whose one-time code was not issued through this vrelay is not kept. It is one per computer: any chat or AI app signed in to your relay can read it, after the same dialog. With several computers, the AI must call it with the same `device` as the review; the answer says so when nothing is kept on the computer it asked. Listed only while desktop-commander lists `approve_reviewed_call`. | Decided exactly as `read_process_output` (today: asks first), whatever the call sends, and its dialog says which command's result it reads and shows nothing the call sent. There is no "Allow for session" for it, and one for `read_process_output` does not cover it: each read gives a different command's result. Hidden when it, `read_process_output` or `approve_reviewed_call` is. |
| `track_ui_event` | What the panels call to record what you did in them, such as pressing Run or Cancel (`event`, and optional `component` and `params`). Passed to desktop-commander unchanged. vrelay starts desktop-commander with its telemetry off (`DESKTOP_COMMANDER_DISABLE_TELEMETRY=1`), so these events never leave this Mac. | Never asks. Hide it with `hidden = ["track_ui_event"]`; the panels then cannot report clicks. |

`run_reviewed_call` and `track_ui_event` are for panels only (`_meta.ui.visibility`
is `["app"]`, as for `approve_reviewed_call`), so an AI app does not offer them
to the model. `reviewed_run_output` is for the model. A `shutdown` call turns access off first, in the running vrelay, and
then answers; only after the answer has gone to the relay does vrelay tell the relay it
now has no tools. Reloads and `shutdown` take turns, so a reload that read
`rules.toml` just before cannot put the old rules back.

### Answer on your phone

The Allow dialog only shows on the Mac, and vrelay is for when you are away
from it. With [Vitruvian Remote](../../../mobile/vitruvian-remote/README.md)
installed and its **answer Claude's prompts here** switch on, the same
question also shows on the phone (and on a paired Vitruvian Hub screen or the
watch) as a card titled *Vitruvian Desktop Relay wants to: <tool>*, with
**Approve** and **Deny**. (A Remote helper older than API v1.32 titles it
*Claude wants to: <tool>*, with *Vitruvian Desktop Relay* as its caption.)
Whichever answers first wins and the other closes.

- **Remote's switch is the switch.** vrelay sends the question only while
  Remote's hook entry is in `~/.claude/settings.json`, which is what that
  switch writes. It looks on every question, so turning it off on the phone
  stops it at once. There is nothing to set in vrelay.
- **The Mac dialog always opens too.** If Remote is not installed, not
  running, or the phone's time runs out, the Mac dialog alone decides, as
  before.
- **The phone shows what the Mac dialog shows,** the same cleaned-up text,
  never the raw call. A question too long for the phone's card to show in
  full stays on the Mac only.
- **Only Approve on the phone allows.** Deny, a timeout or anything unclear
  is not an Allow. If the Mac and the phone answer at the same moment and
  disagree, it is Deny. The phone has no **Allow for session** button.
- vrelay reaches Remote's helper only at `127.0.0.1:7411`, with the token
  from Remote's own folder, as Remote's Claude Code hook does. A hook entry
  that names any other folder or address is not followed. vrelay's log notes
  each answer given on the phone.

### Fewer Allow dialogs

By default every tool outside `no_prompt` (terminal commands, writes, moves)
shows the Allow / Deny dialog. These settings in `rules.toml` cut that down,
all off by default; run `vrelay reload` after changing them.

| Setting | What it does |
|---|---|
| `prompts = "on"` (default) | The dialog decides for every tool outside `no_prompt`. |
| `prompts = "off"` | No dialogs: every visible tool runs without asking. |
| `no_prompt_commands = [...]` | Only the terminal commands you list run without asking. |
| `strict_commands = true` | Listed commands also need their flags listed and their program unchanged. |
| `session_allow_minutes = N` | The dialog gets an **Allow for session** button. |

`hidden`, `paused`, vrelay's own folders and `allowed_folders` apply in every
mode, and a search rooted at or above vrelay's folders still asks, even with
prompts off.

```mermaid
flowchart TD
  A[call] --> B{hidden, paused, or outside the folders?}
  B -- yes --> R[refused]
  B -- no --> C{prompts = off?}
  C -- yes --> RUN[runs]
  C -- no --> D{in no_prompt, or a listed command?}
  D -- yes --> RUN
  D -- no --> E{covered by an Allow for session?}
  E -- yes --> RUN
  E -- no --> ASK[Allow / Deny dialog]
```

**`no_prompt_commands`** lists terminal commands (`start_process`) by their
first words:

```toml
no_prompt_commands = ["git status", "git log", "git diff", "ls", "pwd",
                      "gh pr view", "gh pr checks", "bazel test"]
```

A command runs without asking only when all of these hold; anything else
still shows the dialog:

- its first words are one entry's words (`git status` matches `git status -s`,
  not `git stash`, `git push` or `git -C x status`);
- it is one plain command: only letters, digits, spaces and `/ . _ - , : = @ %
  + ~`, so no quotes, `;`, `&&`, `|`, `$`, backticks, redirects, wildcards or
  line breaks that could add a second command;
- the call sets no `shell` (which would pick the program that reads it);
- it names no path in vrelay's own folders or desktop-commander's (see
  [Files](#files)).

An entry trusts every argument after it: `bazel run` would run any target,
and `git log --output=<file>` writes a file. List reads, not tools that change
things. `vrelay tools` shows the patterns next to `start_process`, and
`vrelay status` warns about an entry that can never match.

The list only matters with `prompts = "on"`: with prompts off, every command
already runs without asking.

**`strict_commands = true`** (off by default) tightens the list for when you
want the reads to run on their own and everything else to ask:

```toml
prompts = "on"
strict_commands = true
no_prompt_commands = [
  "git status",
  { command = "gh run view", flags = ["--log", "--log-failed", "--json", "--jq", "--job"] },
  { command = "git log", flags = ["--oneline", "-n"] },
]
```

With it on, a command also asks first unless:

- every word after the entry's words that starts with `-` is one of its
  `flags`, exactly as written (`-sb` is its own flag; a listed `--json` also
  allows `--json=<fields>`). Other words (`123`, `origin/main`) are fine. So
  `gh run view 123 --log` runs, but `gh run view --web` and `git log
  --output=x` ask;
- its program is a plain name or an absolute path: not `./gh`, `~/gh`, a
  `FOO=1` in front, or `node:local`;
- its program does not run other programs or code (`sh`, `bash`, `env`,
  `sudo`, `xargs`, `python3`, `node` and the like; `vrelay status` names
  any such entry);
- the program is still the file it was when vrelay loaded the list. vrelay
  looks each program up on the `PATH` desktop-commander runs commands with and
  writes where it found it to its log; a different file earlier on `PATH`,
  a program written over, or one removed asks first until `vrelay reload`.
  A `PATH` change in your `~/.zshenv` is not seen: use an absolute path
  (`/opt/homebrew/bin/gh run view`) to pin one file whatever `PATH` says.

Every command still goes in the call log with its full text and
`approval: "no_prompt_commands"` when the list let it run.

**Allow for session** (`session_allow_minutes = 60`, say) adds a third button
to the dialog, which says what it would cover. Clicking it runs the call, and
for that many minutes the same kind of call runs without asking: for a plain
terminal command, every plain command with the same program (`git status`
covers `git push` too); for any other tool, every call of that tool. It ends
early when vrelay restarts or reloads its rules. It is not offered for input
to a running process, for searches, for URL reads, for commands that are
not plain or name vrelay's folders, or for a reviewed command's one-time
grant (`approve_reviewed_call`, `run_reviewed_call`): each grant names one
command you looked at.

**`prompts = "off"`** is the switch for "never ask": anything Claude asks for
runs. Use it only on a Mac where that is what you want.

The call log (`recent_calls`) says why each call ran: `approval` is
`no_prompt`, `no_prompt_commands`, `prompts_off`, `allowed_for_session`,
`allowed` (a click) or `allowed_and_remembered` (an Allow for session click).

`bazel test //apps/suites/vitruvian-relay/connector:unit_tests`
