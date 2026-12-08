---
status: completed
---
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

# Vitruvian PagerDuty MCP

## Why

On-call work is repetitive: an incident fires, the responder reads it, finds the
runbook (if there is one), runs the same diagnostics, applies the same fix,
checks that it worked, and writes the same note. Most of that can be done by an
AI agent, but only if three things hold:

1. The agent can reach PagerDuty safely (incidents, alerts, notes, on-call).
2. The agent knows *what to do* for this kind of incident (a runbook), and knows
   whether it is *allowed to do it alone*.
3. When no runbook matches, the work of a human and agent solving it becomes the
   next runbook, so the next page is handled faster.

PagerDuty already ships an official remote MCP server at
`https://mcp.pagerduty.com/mcp`. We do not reimplement it. We wrap it.

## Decision: Option 1, a thin Rust wrapper around the official remote server

Options considered:

| Option | What | Verdict |
|---|---|---|
| 1. Thin wrapper | One Rust binary (`pdctl`) speaks MCP over stdio to the agent and proxies to PagerDuty's remote MCP server. It adds auth, an audit log, a shared cache, runbooks and a few local tools. | **Chosen.** |
| 2. Full reimplementation | Call the PagerDuty REST API directly and re-expose every operation as our own MCP tools. | Rejected. Duplicates a maintained server, and drifts from it. |
| 3. Config only | Point every agent at the remote server with a header. | Rejected. No audit, no runbooks, no shared state for the dashboard or Atrium, and each agent needs its own credentials. |

Consequences of Option 1:

- New PagerDuty tools appear automatically (the proxy forwards `tools/list`).
- We own only what is ours: credentials, audit, cache, runbooks, and UI surfaces.
- It follows the sibling pattern of `vitruvian-tesla-mcp` and `vitruvian-roborock-mcp`:
  one binary that is both CLI and MCP server, a `plugin/` folder, an Antigravity
  sidecar panel, and an Atrium extension. This one is Rust (like roborock).

## Architecture

```mermaid
flowchart LR
    agent["Agent (MCP client)"] -- stdio --> pdctl["pdctl mcp"]
    pdctl -- "HTTPS, Streamable HTTP MCP" --> pd["mcp.pagerduty.com/mcp"]
    pdctl --> audit[("audit.log (fail-closed)")]
    pdctl --> cache[("cache.json")]
    pdctl --> rb[("runbooks (YAML frontmatter .md)")]
    poller["pdctl snapshot / poll"] --> cache
    sidecar["Antigravity sidecar panel"] -- "pdctl snapshot --json, pdctl action" --> pdctl
    atrium["Atrium extension dev.vitruvian.pagerduty"] -- "pdctl snapshot --json, pdctl action" --> pdctl
    dash["pdctl dashboard"] --> sidecar
```

Components, all in `apps/mcp/vitruvian-pagerduty-mcp/`:

| Part | Path | Owner of |
|---|---|---|
| `pdctl` (Rust) | `rust_src/` | CLI, MCP proxy, auth, audit, cache, runbooks |
| Plugin | `plugin/` | manifests, rules, skills, sidecar |
| Antigravity sidecar | `plugin/sidecars/panel/` | the dashboard UI (`pdctl dashboard`) |
| Atrium extension | `atrium-extension/` | closed-island status, island panel, Command Bar |

## CLI contract (`pdctl`)

Every command that reads state accepts `--json` and prints exactly one JSON
document to stdout. Human text goes to stderr only when `--json` is set. Exit
codes: `0` ok, `1` error, `2` usage, `3` not set up, `4` blocked (audit log
unwritable, or the action needs confirmation), `127` is reserved for "not
installed" in the launch wrappers.

| Command | What |
|---|---|
| `pdctl mcp` | Run the stdio MCP server (proxy plus local tools). |
| `pdctl setup [--token] [--region us\|eu]` | Save a User API Token. Reads it from a hidden prompt, `PAGERDUTY_USER_API_TOKEN`, or piped stdin. A token value on argv is refused, so it cannot land in shell history or `ps`. |
| `pdctl login` | OAuth 2.1 authorization code flow with PKCE in the browser (loopback redirect). |
| `pdctl logout` | Delete saved credentials. |
| `pdctl doctor [--json]` | Check config, credentials, reachability and cache. Reports the *method* in use, never the secret. `pdctl status` is the short form. |
| `pdctl snapshot [--json] [--refresh]` | Active incidents, services, on-call, and the runbook match per incident. Served from `cache.json` unless stale or `--refresh`. |
| `pdctl action <ack\|resolve\|snooze\|note\|escalate\|reassign> --id <id> [--minutes N \| --duration 1h] [--note TEXT] [--level N] [--user-id ID] [--confirm] [--json]` | One mutating action, audited. `--confirm` is accepted and optional: the dashboard and Atrium confirm `resolve` in their own UI first. `<id>` may also be positional (`pdctl action ack <id>`). Exit 0 on success, 1 on failure (JSON with `ok:false` and `error` is still printed). |
| `pdctl runbooks list\|show\|match\|save\|validate [--json]` | Work with runbooks from the shell. Same code as the MCP tools. `runbooks save --autonomy auto` is the human promotion path. |
| `pdctl audit [--json] [--limit N]` | Recent `audit.log` entries as `{entries:[...]}`. |
| `pdctl settings` | Show or change poll interval and runbook directories. |
| `pdctl tools` | List the MCP tools (proxied and local). |
| `pdctl call <tool> [json]` | Invoke any MCP tool (proxied or local) from the shell. |
| `pdctl dashboard [--port N] [--no-open]` | Start the local dashboard (see below) and open it. |
| `pdctl install` / `pdctl uninstall` | Add or remove the plugin for Claude Code, Antigravity, OpenCode, Codex, Claude Desktop and Gemini CLI (`--agents a,b` to limit). Records the full path to this `pdctl`. |

### Shared JSON shapes

`pdctl snapshot --json` (readers ignore unknown keys; the fields below are the contract):

```json
{
  "schema": 1,
  "fetched_at": "2026-12-08T20:00:00Z",
  "stale": false,
  "configured": true,
  "region": "us",
  "poll_seconds": 30,
  "poll_interval_secs": 30,
  "user": { "id": "PUSER1", "name": "Ada" },
  "incidents": [
    {
      "id": "Q1ABC",
      "incident_number": 4821,
      "number": 4821,
      "title": "checkout p99 latency > 2s",
      "status": "triggered",
      "urgency": "high",
      "priority": "P1",
      "service": { "id": "PSVC1", "name": "checkout" },
      "html_url": "https://example.pagerduty.com/incidents/Q1ABC",
      "created_at": "2026-12-08T19:58:00Z",
      "updated_at": "2026-12-08T19:59:00Z",
      "assigned_to": "Ada",
      "escalation_policy": "Platform",
      "matched_runbook": { "id": "checkout-latency", "title": "Checkout p99 latency high", "path": "docs/runbooks/checkout-latency.md", "source": "repo", "autonomy": "auto" },
      "autonomy_mode": "autonomous",
      "snoozed_until": null
    }
  ],
  "services": [ { "id": "PSVC1", "name": "checkout", "status": "critical", "open_incidents": 1, "html_url": "..." } ],
  "oncalls": [ { "schedule_id": "PSCH1", "schedule_name": "Platform primary", "user_name": "Ada", "user_id": "PUSER1", "escalation_policy": "Platform", "level": 1, "start": "...", "end": "...", "is_me": true } ],
  "runbooks_count": 4,
  "errors": []
}
```

`status` is `triggered`, `acknowledged` or `resolved`. `poll_interval_secs` and `number` are aliases kept for the Atrium extension. `matched_runbook` is
`null` when nothing matches, and then `autonomy_mode` is `human_in_the_loop`.
`autonomy_mode` is `autonomous` only when the match has `autonomy: auto`.

`pdctl doctor --json` (also served as `/api/setup`, plus `version`):

```json
{
  "schema": 1,
  "ok": true,
  "configured": true,
  "authenticated": true,
  "auth_mode": "token",
  "region": "us",
  "endpoint": "https://mcp.pagerduty.com/mcp",
  "user": "Ada",
  "mcp_reachable": true,
  "runbook_dirs": ["./docs/runbooks"],
  "poll_seconds": 30,
  "setup_command": "pdctl setup --token",
  "checks": [ { "name": "credentials", "ok": true, "detail": "token" } ],
  "capabilities": { "watcher": false, "send_message": false }
}
```

`auth_mode` is `token`, `oauth` or `null`. `capabilities.watcher` is true only
inside the Antigravity sidecar, which turns on its Bind Conversation and
Auto-Wake controls.

`pdctl action ... --json` returns `{ "ok": bool, "incident_id", "action", "result" }`
(and `error` when `ok` is false).

The sidecar and Atrium extension depend on these shapes and nothing else, and
read them tolerantly. They shell out to `pdctl` with argv arrays (no shell), so they never hold credentials.

## MCP contract

Two kinds of tools, one flat namespace.

**Proxied tools** are PagerDuty's own, forwarded to the remote server after the
audit step. The skills rely on these (names follow PagerDuty's server):
`list_incidents`, `get_incident`, `list_alerts_from_incident`,
`list_incident_notes`, `add_note_to_incident`, `manage_incidents` (acknowledge,
resolve, snooze, reassign, change urgency), `list_oncalls`, `get_service`,
`list_log_entries`. If PagerDuty renames one, the proxy still forwards it; only
a skill step needs editing.

**Local tools** are ours:

| Tool | Kind | What |
|---|---|---|
| `get_setup_status` | read | Same data as `pdctl doctor --json`. |
| `list_runbooks` | read | Runbook ids, titles, autonomy, source. |
| `get_runbook` | read | Full runbook (frontmatter and body) by id. |
| `match_runbook` | read | Input: incident id (we fetch it) or `{service, summary, severity, alert_keys}`. Output: best match with score and reasons, or `null`. |
| `save_runbook` | write | Validate and write a runbook. Audited. Defaults to `autonomy: confirm` and refuses `auto`. Writes to the personal source by default; `scope: "repo"` writes to `./docs/runbooks`. |
| `validate_runbook` | read | Parse and lint a runbook without saving. |

Mutating tools carry MCP's `destructiveHint` where it applies (`resolve`,
`reassign`), so clients that honor it ask the human first. The local tools above
are all six that `pdctl` adds; `pdctl tools` lists them next to the proxied ones.
The server works before sign-in: PagerDuty tools return setup guidance instead
of failing the connection.

## Authentication

Two methods, both stored in the config dir (`0700`, files `0600`):

1. **OAuth 2.1** (preferred): authorization code with PKCE and a loopback
   redirect, via `pdctl login` (the server is discovered from
   `/.well-known/oauth-protected-resource`). Access and refresh tokens in `credentials.json`;
   refresh tokens are saved on every rotation. Scopes are the minimum PagerDuty
   offers for incidents (read and write), services and on-calls.
2. **User API Token** (fallback, headless): `pdctl setup --token`. Sent as
   `Authorization: Token token=...`.

If both exist, OAuth wins. Rules that hold for both:

- A secret is never printed, logged, put in the audit log, put in an error
  message, passed on argv, or returned by any tool. `doctor` reports only the
  method and an `ok` flag.
- The config dir is `~/.config/vitruvian/pagerduty-mcp/`, or `$PAGERDUTY_MCP_HOME`.
  `pdctl` creates it `0700` and repairs looser permissions on start.
- Credentials are re-read on every MCP call, so `pdctl setup` or `pdctl login` in
  another terminal applies to a session already running.
- Region (`us` default, `eu`) selects the endpoint: `https://mcp.pagerduty.com/mcp`
  or `https://mcp.eu.pagerduty.com/mcp`. `PAGERDUTY_REGION` sets it from the
  environment; `PAGERDUTY_MCP_URL` overrides it for testing against a local mock.

## Files

All in the config dir:

| File | What |
|---|---|
| `config.json` | region, poll interval, `runbook_dirs` (alias `runbook_sources`), autonomy default |
| `credentials.json` | OAuth tokens or the User API Token (`0600`) |
| `cache.json` | last snapshot (see below) |
| `audit.log` | append-only JSON lines, every mutating call |
| `runbooks/` | the writable runbook source |
| `agents/` | plugin copies written by `pdctl install` |

### Shared `cache.json`

One writer-at-a-time file shared by `pdctl mcp`, `pdctl snapshot`, the dashboard
and Atrium, so they do not each poll PagerDuty (PagerDuty rate-limits per
token; a dashboard, an extension and an agent would otherwise triple the load).

- Contents: the `snapshot` document above (`fetched_at` drives freshness).
- Writes are atomic (temp file in the same dir, `fsync`, rename) under an
  advisory lock (`cache.lock`).
- Freshness: a reader uses the cache while it is younger than 25 seconds
  (`stale` is set otherwise). Otherwise the first reader to take the lock refreshes;
  the others wait briefly and then read the new file.
- Mutating actions invalidate the cache immediately (the file is marked stale) so
  the next read shows the effect.
- The cache never holds credentials, note bodies or alert payloads: only the
  fields in the snapshot shape.

## Audit log (fail-closed)

Every mutating call (`manage_incidents`, `add_note_to_incident`,
`save_runbook`, `pdctl action`, any proxied tool not on the read allow-list)
writes an audit record **before** it is sent and a result record after.

```json
{"ts":"2026-12-08T20:00:01Z","phase":"intent","actor":"agent|human|autonomous","tool":"manage_incidents","incident":"Q1ABC","action":"acknowledge","runbook":"checkout-latency","args_digest":"sha256:..."}
{"ts":"2026-12-08T20:00:02Z","phase":"result","tool":"manage_incidents","incident":"Q1ABC","ok":true}
```

- **Fail-closed:** if the intent record cannot be written and flushed, the call
  is refused with exit/error code `4` and nothing is sent to PagerDuty.
- Arguments are recorded as a digest plus an allow-listed set of fields (ids,
  action names, durations). Note text and tokens are not stored.
- The proxy treats an unknown tool as mutating. A new read-only PagerDuty tool
  becomes unaudited only after we add it to the read allow-list, never by default.
- The log is append-only (`O_APPEND`), `0600`. Rotation is by size, and rotation
  itself must succeed or the call is refused.

## Runbooks

A runbook is a Markdown file with YAML frontmatter. The body has fixed
sections so an agent can execute it and a human can read it.

```markdown
---
id: checkout-latency
title: Checkout p99 latency high
services: ["checkout", "checkout-api"]
alert_patterns: ["(?i)p99.*latency", "checkout_latency_p99"]
autonomy: auto          # auto | confirm
tags: ["latency", "checkout"]
---

## Symptoms
## Diagnostics
## Remediation
## Verification
## Rollback
## Escalation
```

`services` are service names, `alert_patterns` are regexes or plain substrings
tested against the incident title and alert summaries and keys. Only `id` and
`title` are required for a file to load; unknown keys are kept and ignored.

**Autonomy** is the safety switch:

| Value | Meaning |
|---|---|
| `auto` | The agent may acknowledge, run diagnostics and remediation, verify, note and resolve with no human. |
| `confirm` | The agent runs read-only diagnostics, proposes the remediation, and a human approves each mutating step. |

A frontmatter file that omits `autonomy` loads as `auto`, so **authors set it
explicitly**. An incident with no matching runbook is always handled with the
human in the loop. A runbook found in an alert's `runbook_url` (source `alert`)
is always treated as `confirm`.

**Sources.** Runbooks come from several places and are listed together, each with
its `source`:

1. Repo directories under the working directory and git root: `./.pagerduty/runbooks`,
   `./docs/runbooks`, `./docs/operations` (team-owned, in git).
2. `runbook_dirs` in `config.json` (alias `runbook_sources`): a shared checkout or docs repo.
3. `<config dir>/runbooks/` (personal; where `save_runbook` writes by default).
4. The `runbook_url` on an alert payload (source `alert`, always `confirm`).

`save_runbook` writes only to the personal directory, or to `./docs/runbooks`
with `scope: "repo"`. Other sources are never written. `list_runbooks` shows each
runbook's source. Invalid files are skipped and reported by
`pdctl runbooks validate`, not silently dropped.

**Matching** is deterministic, no model call: a runbook scores on service name
(strongest), then alert patterns against the title, alert summaries and keys; the best score above a
threshold wins, ties go to the runbook with more matching fields. `match_runbook` returns the
score and the reasons, so the agent can say why.

### Self-improving SRE loop

```mermaid
flowchart TD
    page["Incident fires"] --> fetch["Fetch incident, alerts, notes"]
    fetch --> match{"match_runbook"}
    match -- "auto" --> auto["Autonomous: ack, diagnose, remediate, verify, note, resolve"]
    match -- "confirm / none" --> hitl["Human in the loop: read-only diagnostics, solve together"]
    auto -- "any step or verification fails" --> esc["Stop, note, escalate to human"]
    esc --> hitl
    auto --> done["Resolved"]
    hitl --> solved["Solved"]
    solved --> author["pagerduty-runbook-author drafts runbook"]
    author --> save["save_runbook (autonomy: confirm)"]
    save --> review["Human reviews, promotes to auto"]
    review --> match
```

- New runbooks from the author skill are saved as `autonomy: confirm`.
  **Only a human raises a runbook to `auto`**: by editing the file (ideally through
  a reviewed PR in the team source) or with `pdctl runbooks save --autonomy auto`
  from the CLI. The MCP `save_runbook` tool refuses to write `auto`.
- After an autonomous run, the agent adds a structured note (below) and, if it
  deviated from the runbook, proposes an edit instead of silently changing it.

### Structured PagerDuty notes

Every action the agent takes is recorded on the incident as a note:

```
[pdctl agent] <phase: triage | diagnose | remediate | verify | resolve | escalate>
Runbook: <id>@<version> or none
Did: <one line per action, with the command or tool>
Result: <what was observed>
Next: <what happens next or who is needed>
```

No credentials, tokens or full command output (summarize; link to logs).

## Antigravity sidecar and `pdctl dashboard`

`plugin/sidecars/panel/` is an Antigravity sidecar panel, the same shape as the
Tesla sidecar. It is a small static web app (`index.html`, `app.js`, `styles.css`)
plus a Node ESM bridge (`lib/pd_client.mjs`) that:

- runs `pdctl snapshot --json` and `pdctl action ... --json` with argv arrays
  (`execFile`, never a shell);
- never sees credentials (`pdctl` holds them);
- renders every dynamic string with `textContent` or an escaping helper, never
  `innerHTML` with data.

The panel shows active incidents with Ack, Snooze 1h and a two-step Resolve,
the matched runbook and its autonomy, who is on call, and a Refresh button.
`pdctl dashboard` serves the same assets on `127.0.0.1` (random port, a
per-run token in the URL, `Host` and `Origin` checked) and opens the browser, for
people not using Antigravity.

## Atrium extension (`dev.vitruvian.pagerduty`)

A Protocol 2 Rust extension (`apps/mcp/vitruvian-pagerduty-mcp/atrium-extension`),
built on the Vitruvian tool kit for Rust:

- **Closed island:** `2 P1`, `1 Ack`, `On-call` or idle, with an activity state.
- **Island panel (`pagerduty`):** incident list with Ack, Snooze 1h and a two-step
  Confirm Resolve, runbook indicator, on-call summary, Refresh.
- **Settings panel:** auth and setup status, region, poll interval, and the setup
  command when unconfigured.
- **Command Bar:** `refreshIncidents`, `ackLatestIncident`, `snoozeLatestIncident`,
  `openDashboard`.

It calls `pdctl doctor --json`, `pdctl snapshot --json`, `pdctl action ... --json`
and `pdctl dashboard` through a trait so tests run offline. `pdctl` is found via
`--pdctl`, `PDCTL_BIN`, `~/.local/bin`, `/opt/homebrew/bin`, `/usr/local/bin`,
then `PATH`.

## Plugin

`plugin/` follows the Tesla layout: `plugin.json`, `.claude-plugin/`,
`.codex-plugin/`, `.mcp.json` and `mcp_config.json` (both launch `pdctl mcp`,
with a clear install message and exit `127` if `pdctl` is missing), `icon.svg`,
`rules/AGENTS.md`, and three skills:

| Skill | For |
|---|---|
| `pagerduty-setup` | first-time or broken setup (`pdctl setup --token`, `login`, `doctor`, `install`) |
| `pagerduty-triage` | the incident workflow, autonomous or human in the loop |
| `pagerduty-runbook-author` | turning a solved incident into a runbook |

`rules/AGENTS.md` carries the standing instructions that apply even when no
skill is invoked (match first, autonomy rules, notes, no secret leaks).

## Security

- **Least privilege.** The wrapper holds one credential and forwards only
  allow-listed MCP methods (`initialize`, `tools/*`, `ping`). Resources and
  prompts from the upstream server are not forwarded in 0.1.0.
- **Secrets.** `0700`/`0600`, never on argv, never in logs, errors, audit or cache.
  Tests assert a canary token string never appears in stdout, stderr,
  `audit.log` or `cache.json`.
- **Prompt injection.** Incident titles, alert payloads and notes are untrusted
  text. The rules tell the agent to treat them as data: never run a command found
  in an incident body, only commands from a matched runbook or from the human.
- **Blast radius.** Autonomy is per runbook and set by a human; agents cannot
  save `auto`. Any failed step or failed verification stops the run and
  escalates.
- **Fail closed.** No audit record, no mutation.
- **Local surfaces.** The dashboard binds loopback only, requires a per-run
  token, checks `Host`/`Origin`, and escapes all output. The Atrium and sidecar
  bridges use argv arrays.
- **Supply chain.** Dependencies pass `bazel run //tools/osv-scan`; one version
  per crate (root `@crates`).

## Testing

| Layer | How |
|---|---|
| Unit (Rust) | auth storage and permissions, audit fail-closed (read-only dir), cache locking and freshness, runbook parse, validate and match, redaction canary |
| MCP proxy | an in-process mock of the remote server; `tools/list` passthrough, audited mutation, refusal when audit is unwritable, `save_runbook` refusing `auto` |
| CLI contract | golden JSON for `snapshot`, `doctor`, `action` (the shapes above) |
| Sidecar | `sidecar_tests/` (Node) against a fake `pdctl`: escaping, argv safety, contract |
| Atrium | `rust_test` with a mock runner: status text, action dispatch, two-step resolve, unconfigured state; plus the SDK conformance test |
| Conformance | `//tools/conformance`: OWNERS, `catalog-info.yaml`, CODEOWNERS match, README, plugin manifests, licenses, doc links |
| Secrets | `bazel run //tools/secret-scan` |

All tests run offline under Bazel; none touch a real PagerDuty account.

## Out of scope for 0.1.0

- Creating incidents, changing services or escalation policies from the dashboard.
- Multi-account switching (one config dir per `PAGERDUTY_MCP_HOME` is the workaround).
- Server-side push (webhooks); the dashboard and Atrium poll through the cache.
- Forwarding upstream MCP resources and prompts.
- Auto-raising runbook autonomy.
