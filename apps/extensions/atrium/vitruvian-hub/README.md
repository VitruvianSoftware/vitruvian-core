# Vitruvian Hub Extension (`dev.vitruvian.hub`)

A Protocol 2 Vitruvian Atrium extension that supervises [DashHub](https://github.com/alexistb2904/DashHub) (MIT) on macOS, letting users design touch widget dashboards in DashHub's editor and cast them to Google Nest Hub and Cast displays over their local network.

## Overview

- **Protocol 2 Rust supervisor (`bin/tool`):** Built on `vitruvian-tool-kit` without blocking Atrium's 2-second JSON-RPC reply limit.
- **First-run Python 3.12 runtime:** Provisions a private `uv` environment inside `ToolData/dev.vitruvian.hub/runtime/` from SHA-256–pinned `uv` and hash-locked binary-only wheels (`python/requirements-{arm64,x86_64}.lock`).
- **Dynamic Island & Command Bar:** Discovers Cast displays, casts/recasts/stops dashboards with 1 tap, shows closed-island status, and opens the browser dashboard editor (`http://127.0.0.1:<port>/edit`) protected by a per-launch admin token.

## Interface

- Manifest: [vitruvian-tool.json](./vitruvian-tool.json)
- Supervisor & runtime: [src/](./src/README.md)
- Upstream tracking & patches: [UPSTREAM.md](./UPSTREAM.md)

## Invariants

- Outside `Application Support` (or when `VITRUVIAN_HUB_DRY_RUN=1`), `bin/tool` runs in dry-run mode without downloading `uv` or spawning Python.
- DashHub's marketplace installer and AI agent auto-hook rewriter remain disabled unless explicitly enabled (`VITRUVIAN_HUB_MARKETPLACE=1`, `VITRUVIAN_HUB_AUTO_HOOKS=1`).
- `/api/admin/*` and `/edit`, `/setup`, `/app` require the per-launch `VITRUVIAN_HUB_ADMIN_TOKEN`.
- The **Claude questions** widget (`upstream/plugins/claude_questions/`, off until turned on) only answers Claude from this Mac or a screen the owner paired: the screen shows a six-digit code and the owner allows it on the phone (Remote helper v1.20) or in Atrium's Vitruvian Hub panel. A Cast display is known by its address plus its display key (`upstream/server/dashhub/screen_key.py`, carried in the address Hub casts), any other screen by a random key kept in its browser. An address alone never counts: not DashHub's blanket "every other device" setting, not a client set to control. It never installs a Claude Code hook; it reads the Vitruvian Remote helper's questions. See [docs/claude-questions.md](./docs/claude-questions.md).
- The **Cluster** widget (`upstream/plugins/vitruvian_cluster/`, off until turned on) is read-only: it runs `kubectl get` (argv list, never a shell, 20 s timeout) for nodes, pods and Argo CD Applications, and optionally GETs an Alertmanager `/api/v2/alerts` URL (http(s) only, no redirects, link-local and metadata addresses refused). Refresh needs the admin or control role and a same-origin request; view-only screens see counts, not node names, addresses, namespaces or alert text. A missing `kubectl`, an unreachable cluster or a timeout shows an offline state, never an error loop.
- The **GitHub** widget (`upstream/plugins/vitruvian_github/`, off until turned on) reads pull requests through the signed-in `gh` CLI (setting, `GH_BIN`, `~/.local/bin/gh`, `/opt/homebrew/bin/gh`, `PATH`); Hub stores no GitHub token. Its actions (refresh, re-run failed jobs, open on the Mac) need a control or admin screen with a matching `Origin`, and only act on a pull request or workflow run it is currently listing. View-only screens see counts and check status, never repositories, titles, people or links (`redact`, reached through patch 009). Without `gh`, signed out, or offline, it shows that state instead of failing.
- The **PagerDuty** widget (`upstream/plugins/vitruvian_pagerduty/`, off until turned on) reads and acknowledges incidents only through `pdctl`, run with an argument list (never a shell); an incident id is checked (letters, digits, `_`, `-`, not starting with `-`) before it is passed. Refresh and Acknowledge need a control or admin screen and a same-host `Origin`; view-only screens see incident counts and urgency, never titles, services, links, who is on call or error text. A missing `pdctl`, PagerDuty not set up, or a failed or slow run shows as a message in the widget, never as a Hub error.
- The **AI Telemetry** widget (`upstream/plugins/vitruvian_telemetry/`) delegates quota probing and schema handling to `//packages/agent-telemetry` (`bin/vitruvian-telemetry`), reading Vitruvian Atrium's live snapshot when fresh and falling back to live Swift quota readers otherwise; it redacts account identifiers on view-only screens.
- The **Dev Focus** widget (`upstream/plugins/vitruvian_dev_focus/`, off until turned on) only talks to tools on this Mac over loopback addresses, keeps their tokens in the Hub process, and accepts its switches only from admin or control screens on the same origin. View-only screens see counts and on/off, never chat titles, previews, callers or device names.

## Side Effects

- Downloads pinned `uv` and Python 3.12 wheels into `ToolData/dev.vitruvian.hub/runtime/` on first live launch.
- Starts `python -m dashhub --managed` listening on the local network (`0.0.0.0:<port>`) so configured Cast displays can load `/`.
- With the GitHub widget on: runs `gh api graphql` every 2 minutes by default (setting, 30 s to 1 h) while a screen is open, `gh run rerun <id> --failed --repo <owner/name>` when asked to re-run, and `open <url>` when asked to open a PR on the Mac.
- With the Claude questions widget on: reads the Remote helper's pairing token (`ToolData/dev.vitruvian.remote/config/token`, else `~/.config/vitruvian-remote-agent/token`) and calls the helper on `127.0.0.1` every 2 seconds while a screen is open (all the time when "Announce on a Google display" is set). With that setting it runs Vitruvian Speaker's installed tool (`Tools/dev.vitruvian.speaker/bin/tool`) once per new question.
- With the Cluster widget on: runs `kubectl` against this Mac's kubeconfig (the context named in its settings, else the current one) every 30 seconds while a screen is open, and queries the Alertmanager URL if one is set.
- With the Dev Focus widget on: every 15 seconds while a screen is open, calls Courier (`127.0.0.1:23390`, token from the widget's setting or `ToolData/dev.vitruvian.courier/token`) and the Remote helper (`127.0.0.1:7411`, pairing token as above). Its Speaker switch rewrites only the `enabled` key of `ToolData/dev.vitruvian.speaker/settings.json`, atomically and under Speaker's `settings.json.lock`.
- With the PagerDuty widget on: runs `pdctl snapshot --json` every 30 seconds while a screen is open (pdctl answers from its own cache when fresh), and `pdctl action ack <id> --json` when someone taps Ack. Each acknowledge is recorded in pdctl's audit log.

## Verification

```sh
# Build the self-contained extension folder
bazel build //apps/extensions/atrium/vitruvian-hub:tool-folder

# Run unit tests, SDK conformance suite, version_test, and minos_test
bazel test //apps/extensions/atrium/vitruvian-hub/...

# Validate the built folder with vitruvian-tool
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-hub/built/vitruvian-hub
```
