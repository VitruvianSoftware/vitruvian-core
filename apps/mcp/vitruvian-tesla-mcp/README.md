# Vitruvian Tesla MCP

> Check on and control a Tesla from a terminal (`teslactl`), from an AI agent
> (Claude Code, Antigravity, OpenCode, Codex, Claude Desktop, Gemini CLI), or from Vitruvian Atrium, through Tesla's official Fleet API.

Ask "is the car charging?", "warm it up to 70", "lock it", or "send it to the
airport", and the agent does it. Commands are signed on your machine with your
own key, the same way the Tesla app signs them.

> **Deep dive:** [Control Your Tesla from Claude with One Go Binary (Zero Proxy Server)](https://vitruviansoftware.dev/blog/2026/12/02/control-your-tesla-from-claude-with-one-go-binary/)

## How it works

```mermaid
flowchart LR
    agent["Agent (MCP client)"] -- stdio --> teslactl["teslactl mcp"]
    teslactl -- "reads, wake, navigation (REST)" --> fleet["Tesla Fleet API"]
    teslactl -- "commands signed with private-key.pem" --> fleet
    fleet --> car["Car"]
    domain["https://your-domain/.well-known/.../public-key.pem"] -. "Tesla reads the public key" .-> fleet
```

- **One binary, nothing else to run.** `teslactl` signs commands in-process
  with Tesla's Go library ([vehicle-command](https://github.com/teslamotors/vehicle-command)
  v0.4.1), so there is no separate signing proxy.
- **It does not wake the car to read it.** A sleeping car's status comes from
  Tesla's cache (no location, possibly hours old). Waking happens only for a
  command or when asked for, at most twice a minute per car across every
  `teslactl` on the machine (Tesla allows three, shared with your phone).
- **Every command is logged** to `audit.log` before it is sent and again with
  its result. If the log cannot be written, the command is refused.
- **Setup changes apply without a restart.** The server re-reads the config on
  every call, so an agent session started before `teslactl setup` just works.

## Install

In this monorepo:

```bash
bazel build //apps/mcp/vitruvian-tesla-mcp/cmd/teslactl
cp bazel-bin/apps/mcp/vitruvian-tesla-mcp/cmd/teslactl/teslactl_/teslactl ~/.local/bin/
```

From a GitHub release (macOS universal and Linux x86_64): download an archive from [Releases](https://github.com/VitruvianSoftware/vitruvian-tesla-mcp/releases), verify its `.sha256`, and place `teslactl` on your `PATH`.

Or with Go: `go install github.com/VitruvianSoftware/vitruvian-tesla-mcp/cmd/teslactl@latest`.

Then add the plugin to your agents (`teslactl install`), or install the plugin directly:
- **Claude Code:** `claude plugin marketplace add VitruvianSoftware/vitruvian-tesla-mcp && claude plugin install vitruvian-tesla-mcp`
- **Antigravity:** `agy plugin install https://github.com/VitruvianSoftware/vitruvian-tesla-mcp`
- **Gemini CLI:** `gemini extensions install https://github.com/VitruvianSoftware/vitruvian-tesla-mcp`

```bash
teslactl install
```

It finds Claude Code, Antigravity, OpenCode, Codex, Claude Desktop, and Gemini CLI on the machine and gives each
one the skills and an MCP server (plus the Antigravity sidecar control panel) that runs this `teslactl` by its full path, so
nothing depends on `PATH`. Run it again after moving or upgrading `teslactl`;
it is safe to repeat. `--agents codex,opencode` limits it to some agents, and
`teslactl uninstall` takes it all out again.

| Agent | What install does |
|---|---|
| Claude Code | Writes a one-plugin marketplace to `~/.config/vitruvian/tesla-mcp/agents/claude-code` and installs it with `claude plugin` (user scope). |
| Antigravity | Writes the plugin folder `~/.gemini/config/plugins/vitruvian-tesla-mcp` with the `tesla` MCP server and the **Tesla** sidecar panel (`sidecars/panel`). |
| OpenCode | Adds the server with `opencode mcp add --global`, and copies the skills to `~/.config/opencode/skills`. |
| Codex | Writes a one-plugin marketplace to `~/.config/vitruvian/tesla-mcp/agents/codex` and installs it with `codex plugin`. |
| Claude Desktop | Adds `mcpServers.vitruvian-tesla-mcp` to `claude_desktop_config.json` without disturbing existing entries or comments. |
| Gemini CLI | Writes the extension to `~/.config/vitruvian/tesla-mcp/agents/gemini` and links it with `gemini extensions link`. |

It never overwrites a folder, entry, or link that is not this plugin's, and uninstall edits
OpenCode's and Claude Desktop's configs without disturbing their comments. Any other MCP client can run
`teslactl mcp` directly, or install the `.mcpb` bundle attached to each GitHub release. You can also invoke any MCP tool directly from the shell with `teslactl call <tool> [json]`.

## Vitruvian Atrium extension

The [atrium-extension](./atrium-extension/README.md) (`dev.vitruvian.tesla`) brings glanceable closed-island battery status, a Dynamic Island control panel, and Command Bar shortcuts (`refreshStatus`, `startClimate`, `stopClimate`, `lockDoors`, `startCharging`, `stopCharging`, `flashLights`, `sendClipboardNav`) to Vitruvian Atrium using your existing `teslactl` keys and audit log:

```bash
bazel build //apps/mcp/vitruvian-tesla-mcp/atrium-extension:tool-folder
```

Add the built folder (`bazel-bin/apps/mcp/vitruvian-tesla-mcp/atrium-extension/built/vitruvian-tesla`) in Vitruvian Atrium via **Settings -> Extensions -> Add from Folder…**.

## One-time setup

Tesla requires all of these before the first call works.

1. **Make the key and host it:** `teslactl keygen` creates `private-key.pem`
   and `public-key.pem`. Publish `public-key.pem`, never `private-key.pem`, at
   `https://<your-domain>/.well-known/appspecific/com.tesla.3p.public-key.pem`.
   It must stay up: Tesla and the car fetch it.
2. **Create an app** at [developer.tesla.com](https://developer.tesla.com)
   (the Tesla account needs multi-factor auth). Set:
   - allowed origin `https://<your-domain>`
   - redirect URI `http://localhost:8787/callback`
   - scopes: profile information, vehicle information, vehicle location,
     vehicle commands, vehicle charging management (login asks for all five)
3. **Save settings:**
   `teslactl setup --client-id <id> --domain <your-domain>` (add `--region eu`
   in Europe, `--vin` to pick a default car). It keeps the key from step 1, or
   makes one if you skipped it.
4. **Register and sign in:** `export TESLA_CLIENT_SECRET=...` (from the app
   page; read once, never saved), then `teslactl register` and `teslactl login`.
5. **Pair the key:** `teslactl pair` prints `https://tesla.com/_ak/<your-domain>`.
   Open it on your phone with the Tesla app, near the car, and approve.
6. **Check:** `teslactl doctor`.

## Tools

| Kind | Tools |
|---|---|
| Read (no side effects) | `get_setup_status`, `list_vehicles`, `get_vehicle_status` |
| Climate | `start_climate`, `stop_climate`, `set_cabin_temperature` |
| Charging | `start_charging`, `stop_charging`, `set_charge_limit`, `set_charging_amps`, `close_charge_port`, `open_charge_port`⚠ |
| Locks and openings | `lock_doors`, `unlock_doors`⚠, `close_trunk`, `open_trunk`⚠, `open_frunk`⚠, `close_windows`, `vent_windows`⚠ |
| Other | `honk_horn`, `flash_lights`, `set_sentry_mode`⚠ (when turning it off), `send_navigation` |

⚠ makes the car easier to get into. These carry MCP's `destructiveHint`, and
the agent is told to call them only when you asked for that exact action. In
Claude Code, leave them off your allow-list so each one asks you first.

### Interactive MCP App (`ui://tesla/vehicle`)

`get_vehicle_status` also exposes an embedded MCP App resource at `ui://tesla/vehicle` (`text/html;profile=mcp-app`). In MCP Apps-capable clients, it renders an interactive vehicle card with battery level and charge limit controls, cabin temperature controls, lock/sentry/trunk/frunk/charge-port actions (with two-tap confirmation for sensitive actions), and non-waking or explicit-wake status refresh.

## Costs (Tesla's, as of 2026-11)

Tesla bills Fleet API use: about $0.002 per data read, $0.001 per command and
$0.02 per wake, with a $10 monthly credit for individual developers, which
covers far more than personal use. New developer accounts start with a $0
billing limit; if access is suspended, add a payment method and raise the
limit on developer.tesla.com. See
[billing and limits](https://developer.tesla.com/docs/fleet-api/billing-and-limits).

## Files

All in `~/.config/vitruvian/tesla-mcp/` (or `$TESLA_MCP_HOME`), directory
`0700`, files `0600`:

| File | What |
|---|---|
| `config.json` | client id, region, domain, default VIN |
| `tokens.json` | OAuth tokens. Tesla rotates the refresh token on every use; it is saved each time. |
| `private-key.pem` | the command key. Anyone with it can unlock a paired car. |
| `public-key.pem` | the half you host |
| `sessions.json` | cached signed sessions, so commands skip a handshake |
| `audit.log` | every command sent |
| `wakes.json` | recent wakes, so every `teslactl` process shares one wake budget |
| `agents/claude-code/` | the plugin as Claude Code reads it, written by `teslactl install` |

To revoke access: remove the key in the car under Controls → Locks, and
revoke the app at [accounts.tesla.com](https://accounts.tesla.com) → Security
→ Third Party Apps.

## Development

```bash
bazel test //apps/mcp/vitruvian-tesla-mcp/...
```

It is a standalone Go module (`github.com/VitruvianSoftware/vitruvian-tesla-mcp`)
included in the root `go.work`. `//:gazelle` excludes `apps/mcp`, so its `BUILD`
files are hand-written: list new files in them. After adding a dependency, run
`go mod tidy` in this directory and `bazel mod tidy` at the repo root.
