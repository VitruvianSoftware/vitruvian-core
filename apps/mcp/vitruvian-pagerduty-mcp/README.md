# Vitruvian PagerDuty MCP

> Handle PagerDuty incidents from a terminal (`pdctl`), from an AI agent (Claude Code,
> Antigravity, OpenCode, Codex, Claude Desktop, Gemini CLI), or from Vitruvian Atrium,
> using your team's runbooks. Built on PagerDuty's official remote MCP server.

Ask "what's firing?", "triage Q1ABC", or "acknowledge the latest page". If a runbook
the team has marked `autonomy: auto` matches, the agent works the incident like an
SRE: acknowledge, diagnose, fix, verify, write notes, resolve. If not, it works
with you, and afterwards drafts a runbook so the next page is faster.

Design: [the design spec](../../../docs/superpowers/specs/2026-12-08-vitruvian-pagerduty-mcp-design.md).

## How it works

```mermaid
flowchart LR
    agent["Agent (MCP client)"] -- stdio --> pdctl["pdctl mcp"]
    pdctl -- "HTTPS" --> pd["mcp.pagerduty.com/mcp"]
    pdctl --> audit[("audit.log")]
    pdctl --> cache[("cache.json")]
    pdctl --> rb[("runbooks")]
    panel["Antigravity panel / pdctl dashboard"] --> pdctl
    atrium["Atrium extension"] --> pdctl
```

- **A thin wrapper, not a reimplementation.** `pdctl` forwards to PagerDuty's own
  MCP server, so new PagerDuty tools show up with no release here. It adds
  sign-in, an audit log, a shared cache, runbooks, and the UIs.
- **Every change is logged first.** Each write (acknowledge, resolve, note, save a
  runbook) goes into `audit.log` before it is sent. If the log cannot be
  written, the write is refused.
- **Autonomy is a per-runbook switch, set by a human.** `auto` or
  `confirm`. An incident with no matching runbook is always handled with you.
  Agents cannot raise a runbook to `auto`.
- **One cache for every screen.** The agent, the dashboard and Atrium share
  `cache.json`, so they do not each poll PagerDuty.
- **Credentials stay in `pdctl`.** They are never printed, logged, or put in
  notes, and the dashboard and Atrium never see them.

## Install

In this monorepo:

```bash
bazel build //apps/mcp/vitruvian-pagerduty-mcp:pdctl
cp bazel-bin/apps/mcp/vitruvian-pagerduty-mcp/pdctl ~/.local/bin/
```

From a GitHub release (macOS universal and Linux x86_64): download
`pdctl-<version>-<platform>.tar.gz` from
[Releases](https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp/releases),
verify its `.sha256`, and put `pdctl` on your `PATH`. Each release also has
`vitruvian-pagerduty-mcp-<version>.mcpb`, a bundle Claude Desktop installs
with the binaries inside.

Or with Cargo: `cargo install --locked --git https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp`.

Then add the plugin to your agents (`pdctl install`), or install it directly:
- **Claude Code:** `claude plugin marketplace add VitruvianSoftware/vitruvian-pagerduty-mcp && claude plugin install vitruvian-pagerduty-mcp`
- **Antigravity:** `agy plugin install https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp/tree/main/plugin`
  (the plugin lives in `plugin/`; the bare repository URL installs only the
  MCP server, as a converted Gemini CLI extension, without the skills or the panel)
- **Gemini CLI:** `gemini extensions install https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp`

```bash
pdctl install
```

It finds Claude Code, Antigravity, OpenCode, Codex, Claude Desktop and Gemini CLI on
the machine and gives each the skills and an MCP server that runs this `pdctl` by
its full path. It is safe to repeat; `--agents codex,opencode` limits it and
`pdctl uninstall` removes it. Any other MCP client can run `pdctl mcp` directly.
You can call any MCP tool from the shell with `pdctl call <tool> [json]`.

## Set up

```bash
pdctl setup --token    # REST API key or User API Token via REST API v2
# or, with a registered Scoped OAuth app for mcp.pagerduty.com:
pdctl login --client-id <ID>
pdctl doctor           # checks config, sign-in, reachability, cache
```

API keys from **Integrations > API Access Keys > Create New API Key** (leave Read-only unchecked for writes; works on all PagerDuty plans, including Free) and **My Profile > User Settings > Create API User Token** (on plans with Advanced Permissions) talk directly to PagerDuty REST API v2 (`https://api.pagerduty.com` or `api.eu.pagerduty.com`) and need no special MCP permission toggle. On multi-user accounts with a General Access key, pass `--from-email <your-pagerduty-email>` (or `pdctl settings --from-email <email>`) for write actions; single-user accounts auto-discover your email. OAuth 2.1 (`pdctl login`) connects to PagerDuty's hosted MCP endpoint (`mcp.pagerduty.com`) using redirect URI `http://127.0.0.1:8765/callback`.

Add `--region eu` to `pdctl setup` for the EU service. The token is never taken
on the command line, so it stays out of shell history. Setup changes apply
without restarting an agent session. Your agent can walk you through it with the
`pagerduty-setup` skill.

## Runbooks

A runbook is a Markdown file with YAML frontmatter and fixed sections
(Symptoms, Diagnostics, Remediation, Verification, Rollback, Escalation):

```markdown
---
id: checkout-latency
title: Checkout p99 latency high
services: ["checkout"]
alert_patterns: ["(?i)p99.*latency", "checkout_latency_p99"]
autonomy: auto          # auto | confirm
tags: ["latency"]
---
```

`autonomy: auto` lets the agent work the incident alone. `confirm` keeps you in
the loop for every change. Set it explicitly (a file without it loads as `auto`).

They are read from:

1. `./.pagerduty/runbooks/`, `./docs/runbooks/` and `./docs/operations/` in the
   working directory and git root (team-owned, in git),
2. folders listed in `runbook_dirs` in `config.json`,
3. `~/.config/vitruvian/pagerduty-mcp/runbooks/` (personal; where agents save new ones),
4. the `runbook_url` on an alert (always `confirm`).

`pdctl runbooks list|show|match|save|validate` works from the shell.

### The self-improving loop

1. An incident fires. The agent fetches it and calls `match_runbook`.
2. `auto` match: it acknowledges, runs diagnostics and fixes, verifies recovery,
   posts structured notes, and resolves. Any failure stops it and escalates to you.
3. Otherwise it works with you, read-only until you approve each change.
4. When solved, the `pagerduty-runbook-author` skill drafts a runbook from the
   incident (saved as `confirm`).
5. You review it and, if you trust it, promote it to `auto` (edit the file in git, or `pdctl runbooks save --autonomy auto`).

## Watching incidents from any agent

`pdctl watch` polls PagerDuty and acts once on each new incident state. It works
the same whichever agent you use, because it starts the agent itself:

```bash
pdctl watch --notify                         # desktop notification per new incident
pdctl watch --agent claude --only-mine       # hand each new incident to `claude -p`
pdctl watch --agent codex --min-urgency high # `codex exec -`, high urgency only
pdctl watch --agent exec --cmd "my-bot --incident {incident_id} --mode {mode}"
pdctl watch --once --dry-run --agent claude  # print the plan and the prompt, change nothing
```

How it decides:

- Only **triggered, un-snoozed** incidents wake an agent (acknowledged means a
  person already has it). This is the same policy as the Antigravity panel.
- Each `(incident, status, updated_at)` is acted on **once**, remembered across
  restarts in `watch-state.json`. A status change (for example an ack that timed
  out and re-triggered) acts again straight away; an `updated_at`-only change
  waits out `--cooldown` (default 900 s) so the agent's own notes don't loop it.
  Resolved incidents drop out of the state.
- A matched runbook with `autonomy: auto` gets an **autonomous** prompt. A
  `confirm` runbook, no match, or `--autonomy confirm` gets a **diagnose-only**
  prompt: the agent runs read-only checks, posts one note and changes nothing,
  because nobody is there to approve.

Safety:

- The prompt goes to the agent on **stdin**. Incident titles never reach argv or
  a shell; `--cmd` is split into argv without a shell, and its only placeholders
  are `{incident_id}` (validated) and `{mode}`. Incident text in the prompt is
  flattened and quoted as untrusted data.
- The agent starts with a **clean environment**: a short allowlist (PATH, HOME,
  locale, proxies, `PAGERDUTY_MCP_HOME`) plus its own provider variables (for
  example `ANTHROPIC_*` for claude). PagerDuty tokens are never passed; the
  agent's `pdctl mcp` uses the credentials stored by `pdctl setup`/`login`, so a
  token that only lives in an environment variable will not reach it.
- Every dispatch is written to the audit log **before** the agent starts. If the
  log is not writable, `--agent` refuses to start, and a dispatch that cannot be
  audited mid-run is skipped and retried later.
- `--dry-run` runs no agent and writes no state, audit entry or notification.
- Agent output goes to `watch-logs/` (0600, newest 100 kept). Headless agents
  need their own permission to use the pagerduty tools (for Claude Code, an
  allow-list in settings or `--cmd "claude -p --allowedTools ..."`).

`pdctl watch --help` lists every flag. `--interval` defaults to `poll_seconds`
and never goes below 10 s.

## Tools

| Kind | Tools |
|---|---|
| Local, read | `get_setup_status`, `list_runbooks`, `get_runbook`, `match_runbook`, `validate_runbook` |
| Local, write | `save_runbook` |
| PagerDuty (proxied), read | `list_incidents`, `get_incident`, `list_alerts_from_incident`, `list_incident_notes`, `list_oncalls`, `list_log_entries` |
| PagerDuty (proxied), write | `manage_incidents` (acknowledge, resolve, snooze, reassign), `add_note_to_incident` |

`resolve` and other destructive actions carry MCP's `destructiveHint`. In Claude
Code, leave them off your allow-list so each one asks you first.

## Dashboards

- **Antigravity:** the **PagerDuty** sidecar panel (installed with the plugin).
- **Any browser:** `pdctl dashboard` serves a local board on `127.0.0.1` with a
  per-run token.
- **Atrium:** install **Vitruvian PagerDuty** (`dev.vitruvian.pagerduty`) from
  **Vitruvian Atrium -> Settings -> Extensions** (built from
  [atrium-extension](./atrium-extension)). It adds closed-island status
  (`2 P1`, `1 Ack`, `On-call`), an island panel with Ack, Snooze 1h and
  two-step Resolve, and Command Bar shortcuts (`refreshIncidents`,
  `ackLatestIncident`, `snoozeLatestIncident`, `openDashboard`).

## Files

All in `~/.config/vitruvian/pagerduty-mcp/` (or `$PAGERDUTY_MCP_HOME`), directory
`0700`, files `0600`:

| File | What |
|---|---|
| `config.json` | region, poll interval, runbook directories |
| `credentials.json` | OAuth tokens or the User API Token |
| `cache.json` | last incident and on-call snapshot (no credentials, no note text) |
| `audit.log` | every write, before and after it is sent (including `pdctl watch` agent dispatches) |
| `watch-state.json` | which incident states `pdctl watch` already acted on |
| `watch-logs/` | output of agents started by `pdctl watch --agent` |
| `runbooks/` | your personal runbooks |
| `agents/` | plugin copies written by `pdctl install` |

To revoke access: run `pdctl logout`, then revoke the app or delete the API token
in PagerDuty under your user settings.

## Development

```bash
bazel test //apps/mcp/vitruvian-pagerduty-mcp/...
```

Its `BUILD` files are hand-written (`//:gazelle` excludes `apps/mcp`): list new
files in them.
