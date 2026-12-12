# Vitruvian Code

A macOS menu bar app and Telegram bot that bridges your messages to locally-installed AI coding CLI tools, giving you remote access to full coding agent capabilities (file editing, terminal commands, MCP tools, multi-provider support) from any device with Telegram or directly from your Mac's Quick Prompt.

> **Deep dive:** [One Native Mac App, Any Coding Agent: How We Wired ACP and Live Mid-Chat Handoffs](https://vitruviansoftware.dev/blog/2026/12/01/one-native-mac-app-any-coding-agent-acp-and-live-handoff/)

---

## System Architecture

### Overview

The bot acts as a thin bridge between the Telegram Bot API and a locally-running AI CLI process. Every message you send on Telegram is forwarded as a headless prompt to your configured CLI tool (e.g. `agy -p`, or a custom provider), and the CLI's JSON response is parsed, formatted, and sent back as a Telegram reply.

```mermaid
flowchart LR
    A[Telegram API] <-->|long-poll| B[Bundled Rust Bot\nbot-engine]
    B -->|child process| C[AI CLI\nagy/Custom]
    B <--> D[(Session Store\nin-mem)]
    C <--> E[(Local File System)]
    C <--> F[Terminal, MCP, Git]

    subgraph "Your Machine"
        B
        C
        D
        E
        F
    end
```

### Key Design Decisions

| Decision | Rationale |
|----------|-----------|
| **Bundled Rust binary (`Contents/Helpers/bot-engine`)** | Self-contained native executable — no external Node.js or runtime dependencies needed |
| **Long polling** (not webhooks) | No public URL or TLS certificate required — runs entirely on your local machine |
| **Child process per prompt** | The CLI is stateless per invocation; session continuity is handled via CLI flags (`--resume`) |
| **In-memory session store** | Simple per-chat session store persisted on disk — no database needed for single-user use |
| **JSON output format** | Structured parsing of CLI responses instead of fragile text scraping |
| **`yolo` approval mode** | Auto-approves all tool actions for unattended operation (configurable) |

---

## Software Architecture

### Module Dependency Graph

```mermaid
graph TD
    M[src/rs/main.rs<br>CLI entry point, --dry-run] --> B[src/rs/bot.rs<br>Telegram polling & orchestration]
    B --> C[src/rs/agy.rs<br>CLI Process & Provider Logic]
    B --> D[src/rs/formatter.rs<br>Telegram Message Formatting]
    B --> E[src/rs/sessions.rs<br>Session Management]
    M --> L[src/rs/lib.rs<br>Shared config & JSON helpers]
```

### Module Details

#### `src/rs/main.rs` & `src/rs/bot.rs` — Rust Bot Engine & Orchestration

The compiled `bot-engine` binary entry point (`//apps/desktop/vitruvian-code/src:bot-engine`), bundled directly inside `Vitruvian Code.app/Contents/Helpers/bot-engine`.

**Responsibilities:**
- Load configuration from `.env` in the bot working directory (`~/.config/vitruvian-code/.env`) overlaid with process environment variables (`src/rs/lib.rs`)
- Authenticate with Telegram Bot API via long polling (`src/rs/bot.rs`)
- Apply user ID whitelist middleware (`ALLOWED_USER_IDS`)
- Register bot commands (`/start`, `/new`, `/session`, `/help`, etc.)
- Forward incoming text messages to the AI CLI runner (`src/rs/agy.rs`)
- Format and split long responses for Telegram (`src/rs/formatter.rs`)
- Support `--dry-run` config validation and graceful shutdown on `SIGINT`/`SIGTERM`

**Middleware pipeline:**

```mermaid
flowchart TD
    A[Incoming Update] --> B{Auth Middleware}
    B -->|Reject| C["Not authorized message"]
    B -->|Pass| D[Command or Text Handler]
```

#### `src/rs/agy.rs` — AI CLI Interface & Pluggable Provider Management

Manages spawning of AI CLI child processes and tracking sessions per chat.

**Responsibilities:**
- Spawn `agy -p "<prompt>"` or custom provider using `CLI_COMMAND_TEMPLATE`
- Tokenize and inject `{prompt}` and `{model}` into custom provider arguments
- Set working directory to `AGY_WORKING_DIR`
- If a session exists for the chat, pass it for context continuity (e.g., via `--resume`)
- Collect stdout/stderr and parse JSON output on process completion
- Track active running processes to allow prompt cancellation

**CLI invocation example:**
```bash
agy -p "explain this function" \
  --output-format json \
  --dangerously-skip-permissions \
  --conversation 910c55f0-f6a2-450e-9129-215a4e07abe2
```

#### `src/rs/formatter.rs` — Response Formatting

Handles Telegram's message constraints and format conversion.

**Responsibilities:**
- Split responses exceeding Telegram's 4096-character limit into multiple messages
- Intelligent splitting at paragraph boundaries → newlines → spaces → hard break
- MarkdownV2 escaping utility (for future use)
- Format selection (currently sends as plain text for maximum compatibility)

---

## Request Lifecycle

A full request-response cycle for a text message:

```mermaid
sequenceDiagram
    participant U as User (Telegram)
    participant T as Telegram API
    participant B as Bot Server
    participant C as AI CLI Process

    U->>T: Send message
    T->>B: Deliver update via long-poll
    B->>B: Auth middleware check
    B->>T: Send "typing" action
    B->>C: Spawn process (e.g. agy -p "message")
    Note over C: Executes shell, reads files, runs MCP
    C-->>B: Return JSON to stdout
    B->>B: Parse JSON & extract session ID
    B->>B: Split response via formatter if > 4096 chars
    B->>T: Send reply message(s)
```

---

## Session Management

Sessions provide conversation continuity so follow-up messages have context.

```mermaid
flowchart LR
    C1[Chat 1] --> S1[sessions.get] --> U1[session-uuid-abc] --> G1[CLI --resume session-uuid-abc]
    C2[Chat 2] --> S2[sessions.get] --> U2[session-uuid-xyz] --> G2[CLI --resume session-uuid-xyz]
```

- **First message** in a chat: no resume flag is passed. The CLI starts a new session and returns a `sessionId` in its JSON output.
- **Subsequent messages**: the stored `sessionId` is passed (via `--resume`), giving the CLI full conversation history.
- **`/new` command**: deletes the stored session ID, so the next message starts fresh.
- **Storage**: persisted across restarts using `.bot-sessions.json`.

---

## Security Model

```mermaid
flowchart TD
    A["1. Telegram Bot Token (only you know it)"] --> B["2. User ID Whitelist (ALLOWED_USER_IDS)"]
    B --> C["3. Local-only execution (no public server)"]
    C --> D["4. Process-level sandboxing (optional -s)"]
```

| Layer | Protection |
|-------|------------|
| **Bot token** | Only someone with the token can receive updates. Keep it secret. |
| **User ID whitelist** | Even if someone finds your bot, they can't interact unless their Telegram user ID is in `ALLOWED_USER_IDS`. Unauthorized attempts are logged. |
| **Local execution** | The bot uses long-polling, not webhooks — no ports are exposed to the internet. |
| **Sandbox mode** | Pass `AGY_APPROVAL_MODE=default` or use agy's `--sandbox` flag for restricted execution. |

> ⚠️ **Warning**: `AGY_APPROVAL_MODE=yolo` auto-approves all tool actions (file writes, command execution). Only use this when you trust all messages will come from you.

---

## Quick Start

### 1. Create a Telegram Bot

1. Message [@BotFather](https://t.me/BotFather) on Telegram
2. Send `/newbot` and follow the prompts
3. Copy the bot token

### 2. Get Your Telegram User ID

Message [@userinfobot](https://t.me/userinfobot) on Telegram — it will reply with your user ID.

### 3. Install & Run the Vitruvian Code App

Download the latest DMG from the [Releases page](https://github.com/VitruvianSoftware/vitruvian-code/releases), drag **Vitruvian Code** to **Applications**, and open it.

Vitruvian Code bundles the native Rust bot (`Contents/Helpers/bot-engine`) inside the app bundle — no Node.js or external package installation is required.

1. Open **Settings** from the menu bar icon.
2. Paste your `TELEGRAM_BOT_TOKEN`, `ALLOWED_USER_IDS`, and working directory, then click **Save** (writes `~/.config/vitruvian-code/.env`).
3. Click **Start** in the menu bar popover to start or stop the bot and view logs.

See [macOS Menu Bar App](#macos-menu-bar-app) below for installation and release signing details.

### 4. Contributor Development Path (Monorepo)

Contributors developing the Rust bot engine directly from `vitruvian-core` can run it via Bazel in their bot directory (where `.env` lives):

```bash
bazel run //apps/desktop/vitruvian-code/src:bot
```

Or validate configuration without contacting Telegram:

```bash
bazel run //apps/desktop/vitruvian-code/src:bot -- --dry-run
```

### Optional: Antigravity plugin

```bash
agy plugin install https://github.com/VitruvianSoftware/vitruvian-code
```

Clones this repository into Antigravity's plugin folder (`~/.gemini/config/plugins/vitruvian-code`) and loads its setup guide (`rules/AGENTS.md`) into every session so agy can walk you through configuring the **Vitruvian Code** app.

---

## macOS Menu Bar App

A native SwiftUI companion app that manages the bot daemon from the menu bar.

### Features

| Feature | Description |
|---------|-------------|
| **Status icon** | ✈️ filled = running, outline = stopped |
| **Controls** | Start / Stop / Restart from the dropdown |
| **Logs** | Recent log lines inline + open full log |
| **Settings** | GUI for bot token, user IDs, working dir, model, approval mode |
| **Auto-start** | Optionally start the bot when the app launches |
| **No dock icon** | `LSUIElement=true` — menu bar only |
| **Permissions** | A first-run step and a Settings tab that show what Code and its agents may need, with live status |

### Permissions

Vitruvian Code starts AI agents as its own child processes, so macOS asks on
Code's behalf for anything an agent touches, and names Code in the dialog. The
first time Code opens it shows the permissions agents most often need, so a
task doesn't stop at a dialog nobody is there to answer. The step blocks
nothing ("Skip for now" is always there), and the same rows are in
**Settings → Permissions**. It shows again only when a new version adds a
permission. Checking a status never shows a dialog; only a click on a row's
button does. Code's own notification request waits until the step closes, so
the two never ask at once, and someone who skips the step is still asked once.
When the step does not show (someone who has already been through it), Code
asks at launch, as it always has.

| Permission | Why | Optional |
|---|---|---|
| Full Disk Access | Lets agents open files anywhere on your Mac without macOS asking each time | Yes |
| Desktop, Documents and Downloads folders | Lets agents read and write files you keep there | No |
| Automation (System Events, Finder) | Lets agents control other apps with AppleScript when a task asks for it | No |
| Notifications | Tells you when an agent finishes or needs you | No |
| Screen Recording | Lets agents take screenshots when a task asks for it | Yes |
| Local Network | Lets agents reach dev servers and devices on your network. Code can't check this one from inside the app, so the row says so | Yes |

An agent may touch more than these rows: the camera, the microphone, contacts,
calendars, reminders, photos, location, Bluetooth, system audio, speech
recognition, and network or removable volumes. The app's `Info.plist` has a
usage string for each, worded so the dialog says it is for the agents Code
runs and that Code does not use it on its own. The strings for the rows the
step itself can ask for (the three folders and Automation) say what agents
may need, so they stay true when you allow them before any agent runs. The
app also carries the matching hardened-runtime entitlements (below). Without
them macOS refuses an agent silently. The
[Atrium tool](./macos/atrium-extension/) form of Code runs under Vitruvian
Atrium's permissions instead, so it has no step of its own.

### Installation

Releases are signed with the Apple Developer ID Application certificate and notarized by Apple so macOS Gatekeeper opens them directly:

1. **Download** the latest `VitruvianCode-x.x.x-macos.dmg` (universal) — or `-arm64.dmg` / `-x86_64.dmg` — from the [GitHub Releases page](https://github.com/VitruvianSoftware/vitruvian-code/releases).
2. **Mount the DMG** by double-clicking it.
3. **Install** by dragging `Vitruvian Code.app` into the `Applications` folder shortcut, then open it from `/Applications`.

### Release Signing

Every standalone release signs and notarizes all shipped macOS binaries and disk images via [`scripts/sign-and-notarize.sh`](./scripts/sign-and-notarize.sh) before generating `.zip` archives and `.sha256` checksums:

- **What is signed:** `Vitruvian Code.app` (`com.vitruviansoftware.code`, universal + `arm64` + `x86_64`, including the helpers in `Contents/Helpers` (`bot-engine` and `node` in the single-architecture apps; in the universal app a thin `bot-engine-arm64`, `bot-engine-x86_64`, `node-arm64` and `node-x86_64`, picked at run time, because XProtect refuses a universal app that holds a fat helper) signed inside-out before `Contents/Resources/claude-helper/claude-helper.mjs`), the standalone `bin/tool` and `bin/node` Mach-Os inside `vitruvian-code-tool-<version>.zip` (beside `bin/claude-helper/claude-helper.mjs`), and all three `.dmg` disk images (`-macos.dmg`, `-arm64.dmg`, `-x86_64.dmg`). App bundles and `.dmg` images have notarization tickets stapled via `xcrun stapler`.
- **Entitlements:** `Vitruvian Code.app` carries `com.apple.security.automation.apple-events`, `com.apple.security.device.camera`, `com.apple.security.device.audio-input`, `com.apple.security.personal-information.addressbook`, `com.apple.security.personal-information.calendars`, `com.apple.security.personal-information.location` and `com.apple.security.personal-information.photos-library` ([`macos/Resources/VitruvianCode.entitlements`](./macos/Resources/VitruvianCode.entitlements)) because it launches AI coding tools (`claude`, `gemini`, and others) as child processes that may run `osascript` or use the camera, microphone, contacts, calendars, location or photos; TCC treats Vitruvian Code as the responsible process, and the Hardened Runtime refuses those to its children, without asking, unless the app holds the matching entitlement. `sign_and_notarize_test` signs an app with the file and reads the entitlements back. Bundled `node` (`Contents/Helpers/node`, the universal app's `Contents/Helpers/node-arm64` and `node-x86_64`, and `bin/node`) carries only `com.apple.security.cs.allow-jit` and `com.apple.security.cs.allow-unsigned-executable-memory` ([`macos/Resources/node.entitlements`](./macos/Resources/node.entitlements)). `vitruvian-code-tool` carries no entitlements.
- **Where secrets live:** the `vitruvian-code-release` GitHub Environment on `VitruvianSoftware/vitruvian-code` (declared in monorepo `repo-config`, restricted to branch `main` only), holding `VITRUVIAN_SIGNING_CERT_P12`, `VITRUVIAN_SIGNING_CERT_PASSWORD`, `VITRUVIAN_NOTARY_API_KEY_P8`, `VITRUVIAN_NOTARY_KEY_ID`, and `VITRUVIAN_NOTARY_ISSUER_ID`.
- **Loading secrets from `vitruvian-core`:**
  ```sh
  REPO=VitruvianSoftware/vitruvian-code bazel run //tools/sync-env-secrets:apply -- vitruvian-code-release
  ```

### Auto-Update

The app includes a built-in auto-updater. It will periodically check the GitHub Releases page for new versions. When an update is available:
1. An "Update available" banner will appear in the menu bar dropdown.
2. Click the **Update** button.
3. The app will download the new version, replace itself in the `Applications` folder, and automatically relaunch.

### Agent connections

A chat talks to its agent over one of three connections. The two live ones keep
one session open for the whole chat, so the app sees every tool call, approval
request, plan step and usage update as it happens.

| Connection | What it is | Default for |
|---|---|---|
| **ACP** | The [Agent Client Protocol](https://agentclientprotocol.com): the app starts the agent's ACP server and talks JSON-RPC to it | Antigravity (`agy`), and every agent added from the ACP registry |
| **Claude SDK** | A helper bundled in the app (Node and Anthropic's Claude Agent SDK) that runs your own `claude` and speaks ACP to the app | Claude Code |
| **Command line** | The older way: one `-p` process per prompt, its output read as it prints | Ollama (claude), OpenCode, and custom commands |

Scheduled runs use the same connection as a chat with that provider.
Change it per provider in **Settings > Providers > Connection**. "Default"
follows the table above, and a connection you chose is kept. Claude Code can
also run on the **Claude ACP** adapter from the registry: choosing it there
installs the adapter. If a live connection fails to start, the chat's error card
offers **Use command line for this chat**.

**Approvals.** Each chat has its own approval mode, picked in the chat header:

| Mode | What it does |
|---|---|
| **Full access** (default) | Nothing asks |
| **Auto-accept edits** | Edits go through; everything else asks |
| **Approval required** | Reads and searches go through; everything else asks |
| **Auto** (Claude only) | Claude decides for itself what is safe to run |

The **plan switch** is separate: the agent plans and doesn't act until you
switch it off. New chats start from the global default (`AGY_APPROVAL_MODE`,
which the Telegram bot reads too). Over ACP the app answers agy's permission
requests itself and never starts agy in its own bypass modes. Claude can still
ask in full access when its own settings or safety checks require it.

**Sign-in.** The app never handles your credentials. Claude Code runs your
installed `claude` with its own sign-in (`claude` then `/login`, or
`ANTHROPIC_API_KEY` in your environment), and a provider can point at another
Claude config folder (`CLAUDE_CONFIG_DIR`). agy uses its own Antigravity
sign-in. When an ACP agent reports that it needs signing in, the chat's error
card offers the agent's own sign-in methods.

**Agents from the ACP registry.** **Settings > Providers > + Add from ACP
Registry** lists the public [ACP registry](https://agentclientprotocol.com/registry).
Adding an agent downloads the exact version listed into the app's own folder,
checking its SHA-256 when the registry publishes one. Nothing is installed until
you add it, a chat never installs, and removing the provider removes its copy.
When Vitruvian Code runs as a tool in the Vitruvian app, the tool's settings
page has the same list under **Agents**: pick an agent, then Add, Update or
Remove it. Both save the same provider through the same code.
The agent's own model, effort and mode appear in the settings row under the
composer.

**MCP servers.** Each agent keeps its own MCP configuration; the app passes it
none. A live chat's **MCP servers** panel shows the servers the agent loaded,
their state and where each is configured.

The design of record is [docs/designs/vitruvian-code-acp.md](docs/designs/vitruvian-code-acp.md).

---

## Bot Commands

### Core

| Command | Description |
|---------|-------------|
| `/start` | Welcome message and info |
| `/help` | Show all available commands |

### Session Management

| Command | Description |
|---------|-------------|
| `/new` | Clear session and start fresh |
| `/session` | Show current session info |
| `/sessions` | List agy conversations for this workspace |
| `/resume <n>` | Resume a session by index (e.g. `/resume 5` or `/resume latest`) |
| `/delete_session <n>` | Delete a session by index |

### CLI Management

| Command | Description |
|---------|-------------|
| `/extensions` | List installed agy plugins |
| `/skills` | List available agent skills |
| `/mcp` | List configured MCP servers |

### Settings (per-chat)

| Command | Description |
|---------|-------------|
| `/model [id]` | Pick a model from a tap list, or set one by id |
| `/effort <low\|medium\|high>` | Reasoning effort (`--effort`); high extends the wait to 10 min |
| `/mode <mode>` | Approval mode: `yolo`, `accept-edits`, `plan`, `default` (headless `default` denies tools that need approval) |
| `/sandbox` | Toggle sandbox mode (Docker/Podman) |
| `/workdir <path>` | Set working directory for agy |
| `/settings` | Show all current settings |


## Configuration Reference

| Variable | Description | Default |
|----------|-------------|---------|
| `TELEGRAM_BOT_TOKEN` | Bot token from BotFather | *required* |
| `ALLOWED_USER_IDS` | Comma-separated Telegram user IDs | *empty = all allowed* |
| `AGY_WORKING_DIR` | Working directory for the AI CLI | Current directory |
| `AGY_TIMEOUT_MS` | Max execution time per prompt (ms) | `300000` (5 min) |
| `AGY_APPROVAL_MODE` | Tool approval mode (`yolo`, `accept-edits`, `plan`, `default`) | `yolo` |
| `AGY_MODEL` | Default model to use | CLI default |
| `AGY_BIN` | Path to the `agy` binary | `~/.local/bin/agy`, Homebrew, or PATH |
| `CLI_PROVIDER` | Provider selection (`agy`, `custom`) | `agy` |
| `CLI_COMMAND_TEMPLATE` | Custom CLI template (e.g. `ollama run {model} "{prompt}"`) | *empty* |
| `AGY_EFFORT` | Reasoning effort (`low`, `medium`, `high`); `high` also extends the timeout | CLI default |

The pre-migration `GEMINI_*` names are still read as fallbacks.

## Requirements

- macOS 14.0+ (for **Vitruvian Code.app** — the Rust `bot-engine` helper is bundled inside)
- [Antigravity CLI](https://antigravity.google) (`agy`) installed and signed in — Google retired Gemini CLI for individual accounts
- For Claude Code: [Claude Code](https://code.claude.com) (`claude`) installed and signed in. The app bundles its own Node for the Claude helper, so no Node install is needed
- A Telegram bot token from [@BotFather](https://t.me/BotFather)

## Subdirectories & Boundaries
- [macos](./macos/README.md): Component package providing implementation for apps/desktop/vitruvian-code/macos.
- [scripts](./scripts/README.md): Release code-signing and notarization scripts for Vitruvian Code macOS bundles and disk images.
- [src](./src/README.md): Component package providing implementation for apps/desktop/vitruvian-code/src.

