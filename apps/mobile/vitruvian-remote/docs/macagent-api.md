# vitruvian-remote-agent · HTTP API (v1.1 contract)

Both halves of Vitruvian Remote are built against this document: the Rust agent
(`macagent/`) serves it, the Android app (`state/AgentClient.kt`) consumes it.
Change it here first.

All responses are JSON with `Cache-Control: no-store`. Timestamps are RFC3339.
Errors are `{"error": "<message>"}` with a 4xx/5xx status.

## Trust model

Two tiers:

- **Read** endpoints need no auth. The tailnet is the boundary.
- **Act** endpoints need `Authorization: Bearer <token>`. The token is issued
  once by **pairing** and stored on both sides. 401 without it, 403 with a wrong
  one. Comparison is constant-time.

Everything an act endpoint runs is logged to the agent log with its kind and
the first 80 characters, so the Mac has a record of what the phone did.

## Read (no auth)

| Method | Path | Body / query | Response |
|---|---|---|---|
| GET | `/healthz` | – | `{ok, sample_age_ms, agent_version, read_only:false, paired:bool, sampled_at}` — `agent_version` reports the version of the installed release |
| GET | `/v1/host` | – | `{hostname, model, chip, cores, memory_bytes, os_version, agent_version, mac_address, wake_on_lan:bool}` — `agent_version` reports the version of the installed release; `mac_address` is en0's, for the phone to send a Wake-on-LAN packet; `wake_on_lan` is `pmset womp` |
| GET | `/v1/metrics` | – | unchanged from v1.0 (cpu/memory/battery/disk/network/thermal/uptime/unavailable) |
| GET | `/v1/processes` | – | `{sampled_at, processes:[{name, cpu_percent:float, memory_bytes:int}]}` — top 8 by CPU from `ps -Aceo pcpu,rss,comm -r` |
| GET | `/v1/vms` | – | `{available:bool, reason:string, vms:[{name, status, vm_type, cpus:int, memory_bytes:int, disk_bytes:int, arch}]}` — `limactl list --json` (one object per line). `available:false` with a reason when limactl is absent or fails |
| GET | `/v1/containers` | – | `{available, reason, runtime:"docker"|"podman"|"", containers:[{name, image, status}]}` — `docker ps --format '{{json .}}'`, then `podman ps --format json`; daemon down ⇒ `available:false`, reason = the tool's first stderr line |
| GET | `/v1/k8s` | – | `{available, reason, context, nodes:[{name, ready:bool, version, roles:[string]}]}` — only when the agent was started with `--kube-context` (and optionally `--kubeconfig <file>`, since the lab cluster's config is not `~/.kube/config`); else `available:false, reason:"not configured (--kube-context)"`. Uses `kubectl [--kubeconfig F] --context X get nodes -o json` with a 5 s bound |
| GET | `/v1/tools` | – | `{tools:{<name>:{available:bool, path}}}` for agy, claude, docker, kubectl, limactl, ollama, omlx, osascript, podman, shortcuts, xcodebuild — PATH lookup on the agent's PATH (with `~/.omlx/bin/omlx` and `/Applications/oMLX.app/Contents/MacOS/omlx-cli` fallbacks for `omlx`), so "present" means "the exec endpoint can run it". The gallery uses it to say "not on this Mac" instead of offering Install |
| GET | `/v1/antigravity` | – | `{available, reason, version, models:[{id,label}], agents:[string]}` — `agy --version`, `agy models`, `agy agents`, refreshed every 10 min (models is a network call). agy has no build/eval/queue query; this is what it can honestly report |
| GET | `/v1/ollama` | – | `{available, reason, models:[{name, id, size_bytes, modified}], running:[{name, id, size_bytes, processor, context, until}]}` — `ollama list` + `ollama ps`; daemon down ⇒ `available:false` with ollama's message. An idle daemon has `running:[]`, which is not an error |
| GET | `/v1/omlx` | – | `{available, reason, endpoint, models:[{id, model_type, max_model_len}], stats:{requests, prompt_tokens, completion_tokens, cache_hit_rate}\|null}` — reads `~/.omlx/settings.json` (loopback `127.0.0.1`/`localhost`/`::1` hosts only), probes `GET http://127.0.0.1:<port>/v1/models` with Bearer auth if configured, and reads `~/.omlx/stats.json` when present; unconfigured or unreachable ⇒ `available:false` with an honest `reason` |
| GET | `/v1/audio` | – | `{volume_percent:int, muted:bool}` — `osascript -e 'get volume settings'` |
| GET | `/v1/sessions` | – | `{sessions:[{project, last_active, path}], running_processes:int}` — Claude Code: `*.jsonl` under `~/.claude/projects/*/` modified in the last 30 min (project = dir name with leading `-` stripped and `-`→`/`), plus the count of processes whose argv[0] basename is `claude` |
| GET | `/v1/promql` | `?q=<expr>` | proxies `GET <prometheus-url>/api/v1/query?query=<q>` verbatim when `--prometheus-url` is set, adding `Authorization: Bearer` from `--prometheus-token-file` if given (Grafana's datasource proxy `…/api/datasources/proxy/uid/<uid>` is the reachable path from off-network and needs one); else `{available:false, reason:"not configured (--prometheus-url)"}` |

## Pairing

1. The **phone** shows a random six-digit code with a five-minute TTL.
2. On the **Mac**: `bazel run //apps/mobile/vitruvian-remote/macagent:pair -- 482917`
   (the binary's `pair` subcommand). Writes `~/.config/vitruvian-remote-agent/pair.json`
   `{"code":"482917","expires":"<RFC3339 +5m>","attempts":0}`.
3. The phone polls `POST /v1/pair {"code":"482917"}` every tick until it gets
   `200 {"token":"<64 hex>"}`. Wrong or expired code ⇒ 403; after 5 different wrong codes (a repeated code is not counted)
   the pair file is deleted (⇒ 403 until re-paired). Success deletes the pair file.
4. The token lives in `~/.config/vitruvian-remote-agent/token` (mode 0600), created
   at first start if absent. Pairing does not rotate it; `vitruvian-remote-agent
   token --rotate` does (and un-pairs every phone).

The agent's `pair` subcommand and the server share the config dir; the server
re-reads `pair.json` on each `POST /v1/pair`, so no restart is needed.

## Act (Bearer token)

| Method | Path | Body | Response |
|---|---|---|---|
| POST | `/v1/exec` | `{kind:"shell"|"applescript"|"shortcut"|"claude", command:string, timeout_seconds?:int}` | `{exit_code:int, stdout, stderr, duration_ms:int, truncated:bool}` |
| GET | `/v1/clipboard` | – | `{text}` — `pbpaste` |
| POST | `/v1/clipboard` | `{text}` | `{ok:true}` — `pbcopy` |
| POST | `/v1/audio` | `{volume_percent:int}` | `{volume_percent, muted}` — `osascript -e "set volume output volume N"`, clamped 0–100 |
| POST | `/v1/power` | `{action:"sleep"|"restart"}` | `{ok:true}` — `pmset sleepnow` / `osascript -e 'tell app "System Events" to restart'`; any other action ⇒ 400 |

`exec` kinds:

- `shell` → `/bin/zsh -lc <command>` (login shell so PATH matches the user's terminal)
- `applescript` → `osascript -e <command>`
- `shortcut` → `shortcuts run <command>` (command is the shortcut's name)
- `claude` → `claude -p <command> --output-format text` (command is the prompt)

Default timeout 60 s (`claude`: 180 s); the caller may lower it, not raise it
past 300. stdout and stderr are each capped at 64 KiB (`truncated:true`).
Non-zero exit is a 200 with `exit_code` set — the phone shows it; it is not
an HTTP error.

## Errors the phone must render, not hide

- `available:false` ⇒ show `reason` in place of the list. Never an empty list
  that looks like "nothing running".
- `/v1/metrics` `cpu.ready:false` ⇒ "sampling…", not 0%.
- 401/403 on an act endpoint ⇒ "not paired" and offer pairing.
- Connection failure ⇒ freeze the last values and say `unreachable`.

---

# v1.2 additions

Same rules as above: read endpoints need no auth; act endpoints need the bearer token; every act
call is logged with its kind and the first 80 characters. New agent flags are listed at the end.

## Streaming exec (act)

`POST /v1/exec/stream` — same body as `/v1/exec`, but the reply is `text/event-stream` and lines
arrive as they are produced:

```
event: line
data: {"stream":"stdout","text":"..."}      # one event per line, stderr likewise

: keepalive                                 # comment every 15 s while nothing prints

event: exit
data: {"exit_code":0,"duration_ms":41230}   # always the last event
```

Default timeout 600 s (`claude` kind: 600 s), caller may set up to 3600. If the client disconnects,
the agent kills the process group (this is how the phone cancels). Output is not capped; the client
keeps what it wants. The act log line is written at start and again at exit with the code.

## Claude Code sessions (read + act)

`GET /v1/claude/sessions` →
`{sessions:[{session_id, project, cwd, path, last_active, state, last_role, last_text, last_tool}]}`

Derived from the newest `*.jsonl` per project under `~/.claude/projects/`, reading only its last
64 KiB. Records with `type` `user`/`assistant` carry `message.content` (a list of
`{type:"text"|"tool_use"|"tool_result"|"thinking", ...}`); other record types are ignored.
`state` is a heuristic and the contract says so:

- `waiting_for_permission` — last message is an assistant `tool_use` with no later `tool_result`
  for ≥ 90 s. A permission prompt is one reason; a long command (a build) is the other, and the
  transcript cannot tell them apart — which is why the push says "may be waiting".
- `working` — last message is a `user` record (a tool result just landed) or an assistant
  `tool_use` under 20 s old.
- `idle` — last message is assistant text with no tool call (the turn finished; it is waiting on
  the person).
- `unknown` — nothing parseable.

`last_text` is the last assistant text, trimmed to 300 chars; `last_tool` the tool name when the
last assistant content is a `tool_use`. Sampled every 5 s.

`POST /v1/claude/resume` (act) `{session_id, prompt}` → runs
`claude --resume <session_id> -p <prompt> --output-format text` via the exec machinery, 300 s
bound; reply is the `/v1/exec` shape.

## Pull requests (read + act)

`GET /v1/prs` → `{available, reason, sampled_at, prs:[{repo, number, title, url, author, is_draft,
head_ref, base_ref, merge_state, review_decision, checks:{success, failure, pending, skipped},
auto_merge:bool, updated_at}]}`

Source: `gh search prs --author @me --state open --json number,repository,title,url,updatedAt
--limit 20`, then `gh pr view <n> --repo <r> --json isDraft,headRefName,baseRefName,
mergeStateStatus,reviewDecision,statusCheckRollup,autoMergeRequest,author`. `checks` counts
`statusCheckRollup` entries by `conclusion` (or `state`/`status` when there is no conclusion;
`IN_PROGRESS`/`QUEUED`/`PENDING` → pending). `available:false` when `gh` is missing or not
logged in, with gh's own reason. Sampled every 60 s; `--gh-extra-repos a/b,c/d` adds repos whose
open PRs are listed regardless of author.

`POST /v1/prs/action` (act) `{repo, number, action}`, `action` ∈ `approve` (`gh pr review
--approve`), `merge` (`gh pr merge --merge`), `auto_merge` (`gh pr merge --auto --merge`),
`ready` (`gh pr ready`). Anything else 400. Reply `{ok, output}` with gh's stdout/stderr.

## ArgoCD (read + act)

`GET /v1/argocd` → `{available, reason, apps:[{name, namespace, project, sync, health, revision,
last_synced, message}]}` from `kubectl [--kubeconfig] [--context] get applications -A -o json`
(needs the same flags as `/v1/k8s`). `revision` is the first 8 chars; `message` is
`status.operationState.message` when present. Sampled with the other slow tools.

`POST /v1/argocd/sync` (act) `{name, namespace}` → `kubectl -n <ns> patch application <name>
--type merge -p '{"operation":{"initiatedBy":{"username":"vitruvian-remote"},"sync":{}}}'`.
Reply `{ok, output}`.

## Screen peek (act — a screenshot is as sensitive as the clipboard)

`GET /v1/screen?width=800` → `image/jpeg` of the main display, downscaled to `width` (200–1600,
default 800) with `sips --resampleWidth`; `Cache-Control: no-store`. Captured with
`screencapture -x -t jpg <tmp>`; the file is deleted after sending. Cached for 2 s so a
tapping thumb does not run screencapture ten times. Without Screen Recording granted to the agent
binary macOS refuses; then reply `503 {"available":false,"reason":"Screen Recording is not
granted to the agent — System Settings → Privacy & Security → Screen Recording"}`.

Zoom: `GET /v1/screen?width=800&x=0.25&y=0.5&w=0.25&h=0.25` crops that part of the display
(fractions of its width/height, all four or none) from the **native** capture before downscaling, so
a quarter of a 7680-wide desktop at 800 px is readable where the whole desktop at 800 px is not. Each
of `w`,`h` must be in [1/16, 1] and the box must lie inside the display, else `400`. The region is
part of the 2 s cache key.

## Notifications (agent → ntfy)

Flags `--ntfy-url` (e.g. `https://ntfy.example.com`), `--ntfy-topic`, `--ntfy-token-file`
(bearer, 0600, never logged). Publishes `POST <url>/<topic>` with headers `Title`, `Priority`,
`Tags`, `Click` (a `vitruvian-remote://<screen>` link the phone opens). Events, each sent once per
transition and debounced 30 s per key:

| Key | When | Title / body |
|---|---|---|
| `claude:<session>:permission` | session enters `waiting_for_permission` | "Claude Code may be waiting" / `<project> · <last_tool> · no result for 90 s` |
| `claude:<session>:idle` | session enters `idle` from `working` | "Claude Code finished a turn" / `<project> · <last_text[:120]>` |
| `exec:<id>` | a streamed exec exits | "Command finished · exit N" / first 80 chars |
| `pr:<repo>#<n>:green` / `:red` | checks go all-success / any-failure | "PR #n checks green|failed" / title |
| `agent:start` | agent starts | "Agent online" / hostname |

`POST /v1/notify/test` (act) sends "Test from Vitruvian Remote". `/healthz` gains
`notify:{configured:bool, enabled:bool, topic:string}`. Publishing failures are logged and never
block the sampler.

`POST /v1/notify/settings` (act) takes `{"enabled": true|false}` and answers
`{ok, enabled, configured, topic}`. This is the mute switch, and it is separate from
`configured`: `configured` is whether the agent could publish at all (the `--ntfy-*` flags),
`enabled` is whether it currently wants to. A body without `enabled` is a 400 rather than a
silent mute.

Since v1.27 each kind of push has its own switch as well: the body may carry
`"kinds": {"turns": true}` (partial), `/healthz` and the reply list `kinds`, and only
`questions` (Claude questions and screen pairing) is on unless someone chooses. They are saved to
`notify-kinds`. See `macagent/API.md`, v1.27, for the kinds and what each sends.

The switch is persisted to `notify-enabled` in the config dir, so it survives the restart a
launchd agent gets at every login. A missing file means on -- an agent that predates the switch
was publishing, and an upgrade that muted it silently would be indistinguishable from a broken
one. While muted, `POST /v1/notify/test` answers 400 rather than publishing, so the test button
cannot contradict the switch.

## New flags

`--ntfy-url`, `--ntfy-topic`, `--ntfy-token-file`, `--gh-extra-repos`, `--exec-dir` (the cwd for
`/v1/exec` and `/v1/exec/stream`; under launchd it is otherwise `~`, where `bazel run` has no workspace). `bazel run //apps/mobile/vitruvian-remote/macagent:install` passes them
through like the others.

## Phone-only (no agent change)

Multiple hosts (a URL, token, alias and MAC per Mac; the Hosts list switches between them),
phone-local notifications (Mac unreachable / back; a streamed command finished while the app was
in the background), a Quick Settings tile for display-sleep and lock, and dictation into the
prompt and console fields. Deep links `vitruvian-remote://<screen>` open that screen.

# v1.3 additions: the phone bridge

Design and tool list: `docs/phone-bridge.md`. The agent is a relay; the tools live on the phone.

## Phone link (phone → agent)

`POST /v1/phone/link` — act tier. Body `{"device":{"model":"Pixel Fold","android":"16"},
"tools":[{"name":"sms.list","description":"…","inputSchema":{…},"tier":"read"}, …]}`. The reply
is `text/event-stream`, held open for as long as the phone keeps it. Events:

```
event: hello
data: {"agent_version":"1.3.0"}

event: call
data: {"id":"c-17","tool":"sms.list","arguments":{"n":5}}

event: ping
data: {}
```

`ping` every 20 s. A second link replaces the first (the old stream ends). Tool names are
`[a-z][a-z0-9_.]*`, at most 64 chars; `tier` is `read`, `act` or `outbound`.

`POST /v1/phone/result` — act tier. Body `{"id":"c-17","content":[{"type":"text","text":"…"}],
"is_error":false}`. `content` may also carry `{"type":"image","data":"<base64>","mimeType":"image/jpeg"}`.
`404` for an id that is unknown or already answered; `200 {}` otherwise. A tool name that fails
the pattern, or a `tier` outside the three, is a `400` on the LINK — before the stream starts,
so the phone gets an error it can render rather than a live link that half works.

`GET /v1/phone` — read tier: `{"connected":true,"since":"…","device":{…},"tools":["sms.list",…],
"trust_until":"…"|"always"|null}`. `trust_until` is whatever the phone last reported in
`phone.status` (`"always"` when permanent trust is active, an RFC3339 timestamp for timed presets,
or `null` when closed): the agent parses each `phone.status` result's text content as JSON and
keeps its `trust_until` field if it has one. A phone whose trust window changes without a status
call may also send `"trust_until"` as a top-level field on `/v1/phone/result` (or on the link body),
and that wins. Everything about it is the phone's claim, not the agent's: the agent enforces no tier,
it only reports what it was told. `trust_until` is `null` while nothing is linked.

## MCP endpoint (agents on the Mac → agent)

`POST /mcp/phone` — JSON-RPC 2.0, MCP Streamable HTTP (a single JSON response per request; no
server-initiated stream, `GET` is 405). Loopback only. Bearer token from
`~/.config/vitruvian-remote-agent/mcp-token`, created 0600 on first start; never logged.

| Method | Reply |
|---|---|
| `initialize` | `{"protocolVersion":"2025-06-18","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"vitruvian-remote-phone","version":"1.3.0"}}` |
| `notifications/initialized` | `202`, empty body |
| `ping` | `{}` |
| `tools/list` | `{"tools":[{name, description, inputSchema}…]}` — the phone's list, without `tier`; empty when no phone is linked |
| `tools/call` | forwarded as a `call` event; the phone's `content`/`is_error` come back as `{"content":[…],"isError":bool}` |

Timeouts: 30 s, 90 s for `outbound` tools (a person has to tap Approve). Phone not linked →
`tools/call` returns `isError:true` with text `phone not connected`. Unknown method → JSON-RPC
`-32601`; an unparseable body → `-32700` with a null id (nothing was parsed, so there is no id to
echo); `tools/call` without a `name` → `-32602`. The agent logs every call as `act mcp: <tool>`;
arguments are not logged.

Two things the code settled that the table does not say. Every `notifications/*` method, not just
`initialized`, answers `202` with an empty body: a JSON-RPC notification carries no id, so there is
nobody to send an error to. And a call that times out, or one whose link drops mid-flight, is a
tool error like "phone not connected" rather than a transport error — an agent that gave up on the
whole server after one slow tap would be worse than one that sees the sentence and retries.

Wrong or missing bearer → `401`. A caller that is not on loopback → `403`, checked before the token
so a tailnet peer learns nothing about whether it guessed one.

# Vitruvian Speaker (v1.4 and later)

The full Vitruvian Speaker contract (`/v1/speaker`, `/v1/speaker/say`, `/v1/speaker/volume`)
is in [`macagent/API.md`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/mobile/vitruvian-remote/macagent/API.md).
The newest additions are repeated here.

## v1.10 additions: Vitruvian Speaker sources and replay

Vitruvian Speaker 1.23 can switch each sender on and off under its master switch (`enabled`): the two
coding agents, and the chat apps it watches. The phone gets the same switches, and a list of recent
broadcasts it can replay with a tap.

`GET /v1/speaker` gains:

| Field | Read from the config file | When the key is absent |
|---|---|---|
| `announce_claude_code` (bool) | top-level `announce_claude_code` | `true` |
| `announce_antigravity` (bool) | top-level `announce_antigravity` | `true` |
| `announce_opencode` (bool) | top-level `announce_opencode` | `true` |
| `announce_codex` (bool) | top-level `announce_codex` | `true` |
| `slack_enabled` (bool) | `chat_monitor.slack_enabled` | `false` |
| `google_chat_enabled` (bool) | `chat_monitor.google_chat_enabled` | `false` |
| `beeper_enabled` (bool) | `chat_monitor.beeper_enabled` | `false` |
| `recent` (`[{text, target, source, at}]`) | the newest 5 of `~/.gemini/speaker_history.json`, newest first | `[]` |

The defaults are Vitruvian Speaker's own: a config written before the agent switches existed still speaks
for both agents, and no chat app is read until someone turns it on. All six fields are always
present from a v1.10 agent. `last` stays, and is `recent[0]` whenever both are present.

`POST /v1/speaker` accepts the five switches as optional bools. The two agent switches are
written at the top level; the three chat switches are written **inside** `chat_monitor`, editing
that object in place so every other key Vitruvian Speaker keeps there (poll interval, Beeper's URL and
token, …) survives. A missing `chat_monitor` is created. As before, only the keys sent are written,
and a body with none of the recognised fields is 400.

**Replay** is `POST /v1/speaker/say` with the broadcast's `text`; no new endpoint. Two notes:

- The agent runs `--say` with `CLAUDECODE`, `ANTIGRAVITY_AGENT` and `AI_AGENT` removed from the
  child's environment. Vitruvian Speaker 1.23 infers who is speaking from those, so an agent started
  from a coding agent's shell would otherwise have a replay held by that agent's switch. Removing
  them works on every Vitruvian Speaker version; passing `--source user` would be refused by one older
  than 1.23.
- Vitruvian Speaker's CLI has no flag that leaves its history alone, so a replay is listed again, as
  "Say".

The phone reads a reply without the five switches as an agent older than v1.10 and hides them. With
no `recent` it falls back to `last` as a one-row list.

## Vitruvian Speaker parity additions

- **Door routing.** The Vitruvian Speaker door (`active_door`: `"app"` vs `"extension"`) is offered on the phone only when the extension is installed. Choosing `"extension"` without the extension installed returns 400. Switching doors copies nothing and repoints only stale hooks when choosing the extension.
- **Google Cloud OAuth.** Google Cloud OAuth setup is always shown on the phone so custom client ID and secret can be configured directly.
- **Chat access.** Chat access (`has_chat_access`) reflects Google Chat consent only (backed by `has_google_chat_token`). Slack and Beeper tokens have their own flags and do not grant Google Chat access.
- **Agent hooks.** The phone can view and install, update, or remove Vitruvian Speaker hooks for Antigravity, OpenCode and Codex in addition to Claude Code (`agent_hook_action`: `"install:<agent>"`, `"remove:<agent>"`).
- **Settings catalog pass-through.** `GET /v1/speaker` (and `POST /v1/speaker` read-back) relays Vitruvian Speaker's `settings[]` array (`{key, kind, label, value, shown, choices?, limits?}`), `outputs_label`, `outputs_footer`, and `targets[].display_line` verbatim from `--state --json` when `available: true`. Legacy top-level fields stay for older phones; current phones render labels, choices, numeric limits, and visibility from `settings[]` (substituting `"This phone"` for `"Your phone"`).
