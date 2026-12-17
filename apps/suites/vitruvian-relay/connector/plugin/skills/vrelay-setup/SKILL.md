---
name: vrelay-setup
description: Install vrelay (the connector of Vitruvian Desktop Relay on a Mac), sign it in, add its URL to Claude, and understand the rules that limit what a remote call may do. Use when the user wants to set up, install, sign in to or fix vrelay, or when a vrelay tool says it is not installed, signed out, or not connected.
---

# vrelay setup

`vrelay` lets Claude, running somewhere else, use this Mac: read files, run
commands, search. It runs in the background as a LaunchAgent and keeps one link
open to the relay. This plugin does not move that work into the agent. It only
helps you check on `vrelay` and walk the person through setup.

Never ask for a password, a token or a client secret in the chat. Signing in
happens in the person's browser, started by `vrelay login` in a terminal.

## Is it installed?

Call the `status` tool. If the vrelay tools are missing, or the MCP server
"failed to connect", `vrelay` is not installed (or is not at
`~/.local/share/vrelay/vrelay`). Install it from a release. It needs an Apple
silicon Mac and Node.js 22.12 or newer (`brew install node`).

1. Find the newest version on the
   [releases page](https://github.com/VitruvianSoftware/vitruvian-core/releases?q=vitruvian-relay-connector)
   (tags are `vitruvian-relay-connector-v<version>`).
2. In a terminal, with that version in `v`:

```
v=0.1.1; base=https://github.com/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v$v
cd "$(mktemp -d)" && curl -fL --remote-name-all "$base/vrelay-$v-darwin-arm64.tar.gz" "$base/vrelay-$v-darwin-arm64.tar.gz.sha256"
shasum -a 256 -c "vrelay-$v-darwin-arm64.tar.gz.sha256" && tar -xzf "vrelay-$v-darwin-arm64.tar.gz"
"vrelay-$v/install" --from "vrelay-$v"
```

The install also sets this plugin up in the agents it finds
(`vrelay agents install`: Claude Code, Claude Desktop, Codex, Antigravity
and OpenCode; `--agents codex,opencode` picks some). Each is set up
through its own tools and points at the installed vrelay by its full path.
Restart the agent session afterwards so the tools appear; Claude Desktop needs
to be quit and reopened. `vrelay agents uninstall` takes it all out again.

Claude Desktop can also take the `vitruvian-desktop-relay-mcp-<version>.mcpb` extension from the
same release (open it in Claude Desktop). It runs the installed vrelay too, so
install vrelay first. Use either that or `agents install`, not both: both are
called `vitruvian-desktop-relay-mcp`.

## Sign in

The person runs `~/.local/share/vrelay/vrelay login` in a terminal. It opens
a browser to sign in, registers this Mac with the relay, and prints the MCP URL
and client ID. Then call `status`: it should say "signed in" and the link
should become "connected" within a minute.

Do not run `login` or `logout` for them: the plugin deliberately has no tool
for either.

Over SSH this works too: macOS keeps the login Keychain from an SSH session, so
`vrelay login`, `logout` and `status` run themselves in the person's desktop
session (the same user, logged in at the Mac) and show the output as it comes.
If nobody is logged in at the Mac's desktop they say so: the person logs in
there (or with Screen Sharing) and runs the command again.

## Add the URL in Claude

In Claude, add a custom connector with the MCP URL and client ID that `login`
printed (`status` shows the URL again). For Gemini, `login` prints a second URL
that needs no client ID. Claude then sees this Mac's tools whenever the link is
connected.

## macOS permission dialogs

Best to set these up once, now. Tell the person to run this in a terminal on
the Mac (with vrelay running):

```
~/.local/share/vrelay/vrelay permissions
```

On the Mac's own screen that opens the setup window (the app "Vitruvian Desktop
Relay Setup") and prints how to do it in the terminal instead. Opening the
Vitruvian Desktop Relay app does the same. Over SSH, with
`vrelay permissions --terminal`, or when this release has no setup app, it asks
in the terminal, as follows.

The terminal flow asks about Desktop, Documents and Downloads (the ones
`allowed_folders` reaches into), then makes macOS show its dialogs on the Mac's
screen. The dialogs name "Vitruvian Desktop Relay". Tell the person to click
Allow if they want remote calls to use that folder. It then asks about
AppleScript, Accessibility and Screen Recording, each defaulting to no. Skipped items and other folders
still ask later, the first time a remote call needs them. The call waits for
an answer, and fails if nobody answers in time (90 seconds at most).
Accessibility and Screen Recording (and Full Disk Access, if chosen) are
switched on in System Settings, not in a dialog: the command opens each pane in
turn, with the app shown in Finder, and waits up to three minutes for each.

The `status` tool shows where each one stands. To change one later: System
Settings → Privacy & Security → the item's pane → Vitruvian Desktop Relay. Don't Allow
sticks: the call keeps failing until the person turns it on there.

Do not suggest Full Disk Access unless the person asks for it: it opens every
folder and every app's data to remote calls. `vrelay permissions` offers it,
defaulting to no; leave that question to the person.

## Rules

`~/Library/Application Support/vrelay/rules.toml` decides what a remote call
can do. By default, reads (`read_file`, `list_directory`, searches) run without
asking, everything else shows an Allow / Deny dialog on the Mac
(desktop-commander's settings and call-history tools included: they are
listed, and ask first; nothing is hidden by default), and the file tools may only touch `allowed_folders`
(the home folder by default). `paused = true` turns everything off.

The person edits that file themselves, in a terminal or editor, and reads the
change before saving: a rule that widens what the relay may do is not something
for an agent to write for them. After an edit, the `reload_rules` tool (or
`vrelay reload`) makes the running vrelay use it; until then it keeps the rules
it loaded, and `status` says when the file has changed since.

## Troubleshooting

| What `status` says | What to do |
|---|---|
| signed out | `vrelay login` in a terminal. |
| Sign-in: unknown (this session can't read the login Keychain) | The session that ran `status` (this tool's, or a terminal's) is one macOS keeps the login Keychain from, such as an SSH session, so it cannot tell. It is not signed out. In a terminal, `vrelay status` runs itself in the desktop session; with nobody logged in at the Mac's desktop it cannot, so log in there (or with Screen Sharing) and run it again. "Link: connected" means the running vrelay is signed in. |
| Link: waiting for sign-in, with a reason | The sign-in was revoked or expired: `vrelay login` again. |
| Link: connecting, with "Refused" | The relay refused the link; the reason is shown. |
| Link: stopped | The LaunchAgent is not running. Run the install again (`install --from`), or `launchctl print gui/$(id -u)/com.vitruvian.vrelay` to see why. |
| rules.toml has changed since vrelay loaded it | `reload_rules`. |
