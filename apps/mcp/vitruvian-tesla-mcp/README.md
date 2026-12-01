# Vitruvian Tesla MCP

> Check on and control a Tesla from a terminal (`teslactl`) or from an AI agent
> (Claude Code, Antigravity), through Tesla's official Fleet API.

Ask "is the car charging?", "warm it up to 70", "lock it", or "send it to the
airport", and the agent does it. Commands are signed on your machine with your
own key, the same way the Tesla app signs them.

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

Or with Go: `go install github.com/VitruvianSoftware/vitruvian-core/apps/mcp/vitruvian-tesla-mcp/cmd/teslactl@latest`.

Then add the plugin to Claude Code from its own marketplace in this folder:

```bash
claude plugin marketplace add ./apps/mcp/vitruvian-tesla-mcp
claude plugin install vitruvian-tesla-mcp
```

Or point any MCP client at `teslactl mcp`. (It is not on the public
vitruviansoftware.dev catalog yet: that comes with a standalone mirror and
release binaries.)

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
   - scopes: vehicle information, vehicle location, vehicle commands, vehicle charging management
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

To revoke access: remove the key in the car under Controls → Locks, and
revoke the app at [accounts.tesla.com](https://accounts.tesla.com) → Security
→ Third Party Apps.

## Development

```bash
bazel test //apps/mcp/vitruvian-tesla-mcp/...
```

It is part of the root Go module. `//:gazelle` excludes `apps/mcp`, so its
`BUILD` files are hand-written: list new files in them. After adding an import,
update the root `go.mod`/`go.sum` and run `bazel mod tidy`.
