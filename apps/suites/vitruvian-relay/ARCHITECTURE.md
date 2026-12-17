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


# How Vitruvian Desktop Relay works

Vitruvian Desktop Relay lets Claude, on the web or your phone, work on your own
Mac: read and edit files, search, and run terminal commands. Claude never
connects to your Mac. It talks to our relay server, and your Mac keeps its own
connection open to that server. Your Mac decides what actually runs. By
default it asks you before anything that changes something; you can turn some
or all of that asking off ([Limits](#limits-worth-knowing)).

This page is the overview for people who use it or work on it. The full
reasoning is in [the design spec](../../../docs/superpowers/specs/2026-11-07-vitruvian-relay-design.md).

## The pieces

```mermaid
flowchart LR
  AI["Claude or Gemini<br/>web or phone"] -- "MCP over HTTPS,<br/>your sign-in" --> R["Relay server<br/>relay.vitruviansoftware.dev"]
  R -- "the Mac's own connection,<br/>opened by the Mac" --> V
  subgraph mac["Your Mac"]
    V["vrelay<br/>checks your rules"] -- "stdio" --> DC["desktop-commander<br/>files, search, terminal"]
    V -- "stdio, read tools only" --> CO["Vitruvian Courier<br/>mcp-stdio (optional)"]
    V -- "Allow / Deny" --> YOU(["You"])
  end
  R -.- Z["Zitadel<br/>sign-in, invites"]
  R -.- P["Postgres<br/>devices, call history"]
```

- **The relay server** ([`relay/`](./relay/README.md)) is our code, written
  in Rust. It runs on the homelab cluster. AI apps send it tool calls, and it
  passes each one to the right Mac. It checks who you are and that the Mac is
  yours. It stores only tool names, sizes, times and outcomes, never what was
  in a call.
- **vrelay** ([`connector/`](./connector/README.md)) is our code too, written
  in Rust. It runs on your Mac in the background. It signs in once and keeps a
  connection to the relay. It applies your rules, shows the Allow / Deny
  dialog, and hands allowed calls to desktop-commander.
- **desktop-commander** is an open-source tool (MIT licence) that does the
  actual file, search and terminal work. vrelay runs it unchanged, at a pinned
  version ([`connector/dc/`](./connector/dc)).
- **Vitruvian Courier** (optional) is our chat app. Once you connect it
  (`vrelay courier connect`), vrelay runs Courier's own stdio bridge too and
  passes on its read tools, named `courier_*`. Its send, archive, reminder
  and focus tools are refused in vrelay ([Vitruvian
  Courier](./connector/README.md#vitruvian-courier)).
- **The protocol** ([`protocol/`](./protocol/README.md)) is the set of
  messages the relay and vrelay send each other.

Your Mac always dials out, so nothing has to be opened on your router and it
works behind office firewalls. Everything travels over the normal HTTPS port.

## What we built, and what we borrow

Desktop Commander already sells a paid way to use your computer from an AI app
(`mcp.desktopcommander.app`). Its tools are open source. Its server is not.

| Part | Ours or borrowed | Why |
|---|---|---|
| Relay server | Ours, written from scratch | Their server is closed. We copied none of their server, website or branding. |
| vrelay (connection, sign-in, rules, Allow dialog, pause) | Ours | The safety decisions have to be ours, and they have to run on your Mac. |
| File, search and terminal tools | Borrowed: desktop-commander, unchanged | We get their tool improvements for free and never maintain a fork. |

We don't patch desktop-commander and we don't use its own "remote" mode. vrelay
starts it as a local program and talks to it over its standard input and
output, so it never opens a network port.

## When to use it, and what it is for

**A relay is for AI apps that can't reach your Mac on their own.** Claude
Desktop, Claude Code and other desktop apps can start a local tool server such
as desktop-commander themselves. Claude on the web, the Claude phone app and
Gemini on the web can't start anything on your computer; they can only call a
web address.
The relay gives them one. (Claude and Gemini are the AI apps it supports today.)

| You are... | Use |
|---|---|
| At your Mac, in a desktop app that runs local tool servers | desktop-commander directly, no relay needed |
| On your phone or in a browser, away from your Mac | Vitruvian Desktop Relay |
| In Claude or Gemini on the web, with no local tool support | Vitruvian Desktop Relay |

**What it aims to be: any tool on your Mac, from any AI app.** Desktop Commander
also offers a hosted way to reach your computer. Vitruvian Desktop Relay is not
meant as a copy of that service. Its aim is to be a bridge to whatever tool
servers you run on your Mac, with desktop-commander as the first. Today:

- **Your Mac makes the safety decisions.** Your rules, hidden tools and the
  Allow dialog run in vrelay, and the relay cannot edit them. Every
  desktop-commander tool is listed, settings tools and call history
  included; they ask first like any tool that is more than a read.
- **The relay keeps no call content**, only tool names, sizes, times and
  outcomes.
- **Calls arrive straight away** over the connection your Mac keeps open, with
  no queue in between.
- **Your coding agents can check on and pause it** through vrelay's plugins.

Planned: Cua Driver for using Mac apps in the background, and other local tool
servers you choose ([Where it is heading](#where-it-is-heading)).

## One request, start to finish

```mermaid
sequenceDiagram
  participant AI as Claude
  participant R as Relay server
  participant V as vrelay on your Mac
  participant Y as You
  participant DC as desktop-commander
  AI->>R: tool call for this Mac, with your sign-in
  R->>R: check sign-in, invite, owner, Mac online
  R->>V: the call, over the Mac's connection
  V->>V: check rules.toml
  V->>Y: Allow or Deny? (only if the rules say ask)
  Y-->>V: Allow
  V->>DC: run the tool
  DC-->>V: result
  V-->>R: result
  R-->>AI: result
```

1. Claude sends the call to your Mac's own address on the relay
   (`/mcp/d/<device id>`). Gemini uses a similar address per Mac
   (`/mcp/app/<device id>`) and signs in through the relay instead; one Allow
   there covers every Mac on your account
   ([Connecting Gemini](./relay/deploy/README.md#connecting-gemini)).
   The address is the *default* computer, not the only one: the relay's own
   `list_devices` tool lists your computers, and an optional `device`
   argument (an id or an exact name) on any tool sends that one call to
   another of your Macs from the same chat. `relay_help` explains this to the
   AI app ([the relay's own tools](./relay/README.md#the-relays-own-tools)).
2. The relay checks your sign-in, that you were invited, that the Mac is yours
   and that it is online (the Mac named by `device`, if the call names one).
   If any check fails, Claude gets a clear error, such as
   "your computer is offline".
3. vrelay checks your rules. By default, reads run straight away and anything
   else, such as a terminal command, a write or a move, shows the Allow / Deny
   dialog. Your rules can ask less often
   ([Fewer Allow dialogs](./connector/README.md#fewer-allow-dialogs)).
4. If you allow it, desktop-commander runs it and the result goes back the same
   way.

A command that may run longer than a call's 90 seconds can run as a background
job instead (`job_start`): vrelay answers at once with a job id, and Claude
reads the output and exit code later with `job_output`, even after the relay
connection has dropped. Your rules decide `job_start` exactly as they decide a
terminal command ([Background jobs](./connector/README.md#background-jobs)).

If you take a while to answer the dialog, Claude can come back for the result
later with the relay's own tool, `get_tool_result` (or the older
`check_request`). AI apps that can show MCP App cards also get a live approval
card while it waits; others just see the text answer.

A call that is simply slow works the same way. If it has not finished after
12 seconds (Claude gives up on a call at about 15 and sends it again), the
relay answers "still running" with the call's id, the call carries on, and
Claude reads it later with `get_tool_result`; `list_remote_tool_calls` lists
the ones still held. The relay keeps a finished result in memory for 5
minutes, or 30 when a tool panel asks it to (`keep_tool_result`), then drops
it.

## Who decides what

Every safety decision has one place where it is made.

| Question | Decided by | Where |
|---|---|---|
| Is this person signed in and invited? | Relay | Zitadel token and the `relay-user` role ([relay README](./relay/README.md)) |
| Is this Mac theirs? | Relay | One ownership check for every route, and one for a Mac named in a `device` argument or listed by `list_devices` (only your own are ever looked at). Someone else's Mac looks exactly like one that doesn't exist. |
| Which tools Claude sees, which folders it reaches, what needs asking | Your Mac | `rules.toml` ([Rules](./connector/README.md#rules)) |
| Stop everything now | Your Mac | `vrelay pause` |

Nothing from the relay can change your rules. A relay that was broken into
still could not widen what your Mac allows. A full copy of each call,
arguments included, is kept only on your Mac, in `~/Library/Logs/vrelay/calls.log`.

On the Mac, vrelay runs inside an app called Vitruvian Desktop Relay. macOS permissions
(your folders, AppleScript, the screen) are asked up front during setup, with
`vrelay permissions`, and the dialogs name that app. On the Mac's screen that
opens a small setup window (an app inside the vrelay app, also opened by
opening Vitruvian Desktop Relay itself); over SSH, or with `--terminal`, it asks in
the terminal. Anything skipped is asked
the first time a call needs it.

### Limits worth knowing

- **Asking is a default, not a guarantee.** `prompts = "off"`,
  `no_prompt_commands` and "Allow for session" all let calls run without a
  dialog. Turn them on only for work you trust. `strict_commands = true`
  narrows `no_prompt_commands` to listed flags and unchanged programs.
- **Folder limits don't contain a terminal command.** A command you allow can
  reach anything your user account can. That is why terminal commands ask first
  by default.
- **vrelay's own folders are guarded, not walled off.** Calls that name them
  (sign-in, rules, logs, and desktop-commander's own log) are refused, and a
  search rooted above them asks. But a search or terminal command you approve
  can still read them ([Files](./connector/README.md#files)).
- **The AI can change desktop-commander's own settings.** `get_config` and
  `set_config_value` are listed like any other tool, and an approved
  `set_config_value` can change what desktop-commander blocks or allows. That
  does not reach vrelay's own rules or folders, which are checked first on your
  Mac, but read each settings change before you allow it.
- **A panel can only do what the AI app's calls can.** Tools such as
  desktop-commander's command review come with a page (an MCP App) that the AI
  app shows. The relay fetches the page from your Mac, but the page's buttons
  are ordinary tool calls from the AI app, so your rules and Allow dialogs
  decide each one. Only a page a listed tool names is ever read.
- **Text the AI reads can steer it.** A web page or file can tell the AI to run
  a command. The rules and the Allow dialog are the defence, so read what you
  approve.

## Two kinds of vrelay tools

These are easy to mix up.

```mermaid
flowchart LR
  subgraph local["Local control tools: managing vrelay itself"]
    A2["Claude Code, Claude Desktop,<br/>Codex, Antigravity, OpenCode"] -- "stdio" --> V2["vrelay mcp"]
  end
  subgraph remote["Remote tools: what Claude uses through the relay"]
    A1["Claude, web or phone"] --> R1["Relay"] --> V1["vrelay"] --> D1["desktop-commander"]
  end
```

- **Remote tools** are the file, search and terminal tools. Claude reaches them
  through the relay. You add your Mac's relay address to Claude as a connector.
- **Local control tools** are `status`, `pause`, `recent_calls`,
  `check_for_update`, `list_tools` and `reload_rules`. They come from
  `vrelay agents install`, which adds vrelay as a plugin to the coding agents
  on your Mac. They check on and control vrelay; they never go through the
  relay and can't run files or commands
  ([Agent plugins](./connector/README.md#agent-plugins)).

## Help centre

The relay carries its own help articles ([`relay/src/support/articles/`](./relay/src/support/articles)). Anyone
can read them at `/help` on the relay, and an AI app can search and read them
with three tools of the relay's own (`search_remote_support`,
`read_remote_support_article`, `report_remote_support_outcome`). They never
reach your Mac, so they work while it is offline. The relay does not keep the
search words or the outcome's note, only which articles were returned or read
and how a case ended ([details](./relay/README.md#the-help-centre)).

## Status pushes

GitHub can tell the relay when a CI run or a release finishes. The relay keeps
that per person, in memory, and two tools of its own (`wait_for_status`,
`recent_status`) hand it to the AI app. They are read-only, need no approval and
never reach your Mac. They are tools rather than MCP notifications because
Claude's web, desktop and phone apps do nothing with an unasked push today
([details](./relay/README.md#status-pushes-ci-runs-and-releases)).

```mermaid
flowchart LR
  G["GitHub"] -- "signed POST /hooks/github" --> R["Relay: status feed"]
  A["Claude"] -- "wait_for_status" --> R
```

## Where it is heading

The design makes vrelay a bridge to any tool server on your Mac, not just
desktop-commander. Today it bridges desktop-commander and, read tools only,
Vitruvian Courier. Planned next:

- **Cua Driver** (`cua.ai`), for using Mac apps in the background through the
  accessibility tree, without taking over your screen.
- **Courier's write tools** (sending, archiving, reminders), behind an
  approval step of their own.
- **Other local tool servers you choose.**
- Paid plans through the Stripe stack, and installers for Linux and Windows.
  The relay is invite-only until the launch checklist in the design spec is
  done.

## Where things live

| What | Where |
|---|---|
| Relay server code | [`relay/`](./relay/README.md) |
| Running the relay (image, Helm chart, database) | [`relay/deploy/`](./relay/deploy/README.md), [`gitops/argocd/platform/relay/`](../../../gitops/argocd/platform/relay) |
| vrelay code, install, rules, updates | [`connector/`](./connector/README.md) |
| Messages between relay and vrelay | [`protocol/`](./protocol/README.md) |
| Design and reasoning | [Design spec](../../../docs/superpowers/specs/2026-11-07-vitruvian-relay-design.md) |
