# PagerDuty panel

The Antigravity side panel and background incident watcher for the
`vitruvian-pagerduty-mcp` plugin. `main.mjs` runs under Node.js (see
`sidecar.json`); everything it knows about PagerDuty comes from `pdctl`.

## One page, two hosts

`index.html`, `app.js` and `styles.css` are shared:

- the sidecar serves them in Antigravity, where `/api/setup` reports
  `capabilities.watcher: true` and the page shows **Bind conversation**,
  **Auto-Wake** and **Wake Agent Now**, plus **Investigate with Agent** on each
  incident;
- `pdctl dashboard` embeds the same three files (`include_str!`) and reports
  `capabilities.watcher: false`, so those controls stay hidden.

The page builds every element with `createElement` and text nodes. Nothing
from PagerDuty or from runbook files goes through `innerHTML`
(`sidecar_tests/ui_static.test.mjs` fails if a sink appears).

Tabs: Incidents (status and scope filters, ack, snooze 15m/1h/4h/8h, two-step
resolve, note, escalate/reassign), Services, On-Call, Runbooks & Settings.

## HTTP routes

| Route | Both hosts | Purpose |
|---|---|---|
| `GET /api/setup` | yes | `pdctl doctor --json` plus `version` and `capabilities` |
| `GET /api/snapshot[?refresh=1]` | yes | `pdctl snapshot --json [--refresh]` |
| `POST /api/action` | yes | `{action, incident_id, minutes?, note?, level?, user_id?}` |
| `GET /api/runbooks`, `GET /api/audit?limit=N`, `GET /api/settings` | yes | runbook list, audit tail, settings |
| `GET /api/watcher`, `POST /api/watcher-settings`, `POST /api/bind`, `POST /api/presence`, `POST /api/wake-now` | sidecar only | the watcher |

## The watcher

- Polls `pdctl snapshot --json` every 30 s while incidents are open or the
  panel is showing, and every 180 s when quiet (both adjustable).
- Wakes the bound conversation for each triggered, un-snoozed incident once per
  `(incident id, status, escalation level)`. Sent wakes are kept in
  `watcher.json` in the sidecar's data folder, so a restart does not repeat
  them. An acknowledgement that times out and re-triggers wakes again.
- A matched runbook with `autonomy: auto` (and watcher autonomy `auto`) tells
  the agent to run `pagerduty-triage` in autonomous SRE mode: acknowledge,
  execute the runbook, verify recovery, post a summary note, resolve, and come
  back to the user only if remediation or verification fails.
- No runbook (or `confirm`) tells the agent to run read-only diagnostics, work
  with the user, and draft a runbook with `pagerduty-runbook-author`.
- Incident text is quoted in the message and marked as untrusted data.

## `pdctl` lookup and safety

`lib/pd_client.mjs` finds `pdctl` from `--pdctl`, `PDCTL_BIN`,
`~/.local/bin/pdctl`, `/opt/homebrew/bin/pdctl`, `/usr/local/bin/pdctl`, then
`PATH`. It always calls `execFile` with an argument array (never a shell), and
checks every ID, number and note before they reach `pdctl`.

## Verification

`bazel test //apps/mcp/vitruvian-pagerduty-mcp/sidecar_tests/...`
