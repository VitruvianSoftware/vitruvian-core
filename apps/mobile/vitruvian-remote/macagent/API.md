# vitruvian-remote-agent · HTTP API (v1.32 contract)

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

The phone link and phone announcements also log, each line starting with the
UTC time to the second, so a dropped link can be dated and explained later:

```
2026-11-18T16:50:03Z phone link: open id=4 model="Pixel Fold" tools=19
2026-11-18T18:12:41Z phone link: closed id=4 reason=stream ended lasted=1h22m38s
2026-11-18T18:15:00Z phone-say: no phone connected
```

`reason` is `stream ended` (the phone or the network closed it), `replaced by a
new link`, `write error` (a call could not be sent) or `ping failure` (the
20-second keep-alive could not be sent). `phone-say:` says `spoken engine=…`,
`skipped reason=…`, `not spoken reason=…`, `no phone connected` or `failed: …`.
These lines never carry the announcement text or a token; the `act speaker:`
line logs the first 80 characters of the text, as before.

## Read (no auth)

| Method | Path | Body / query | Response |
|---|---|---|---|
| GET | `/healthz` | – | `{ok, sample_age_ms, agent_version, read_only:false, paired:bool, lan_enabled:bool, sampled_at}` — `agent_version` reports the version of the installed release; `lan_enabled` is `true` when `--lan` / `VITRUVIAN_REMOTE_LAN=1` is active |
| GET | `/v1/host` | – | `{hostname, model, chip, cores, memory_bytes, os_version, agent_version, mac_address, wake_on_lan:bool}` — `agent_version` reports the version of the installed release; `mac_address` is en0's, for the phone to send a Wake-on-LAN packet; `wake_on_lan` is `pmset womp` |
| GET | `/v1/metrics` | – | unchanged from v1.0 (cpu/memory/battery/disk/network/thermal/uptime/unavailable) |
| GET | `/v1/processes` | – | `{sampled_at, processes:[{name, cpu_percent:float, memory_bytes:int}]}` — top 8 by CPU from `ps -Aceo pcpu,rss,comm -r` |
| GET | `/v1/vms` | – | `{available:bool, reason:string, vms:[{name, status, vm_type, cpus:int, memory_bytes:int, disk_bytes:int, arch}]}` — `limactl list --json` (one object per line). `available:false` with a reason when limactl is absent or fails |
| GET | `/v1/containers` | – | `{available, reason, runtime:"docker"|"podman"|"", containers:[{name, image, status}]}` — `docker ps --format '{{json .}}'`, then `podman ps --format json`; daemon down ⇒ `available:false`, reason = the tool's first stderr line |
| GET | `/v1/k8s` | – | `{available, reason, context, nodes:[{name, ready:bool, version, roles:[string]}]}` — only when the agent was started with `--kube-context` (and optionally `--kubeconfig <file>`, since the lab cluster's config is not `~/.kube/config`); else `available:false, reason:"not configured (--kube-context)"`. Uses `kubectl [--kubeconfig F] --context X get nodes -o json` with a 5 s bound |
| GET | `/v1/tools` | – | `{tools:{<name>:{available:bool, path}}}` for adb, agy, claude, docker, speaker, kubectl, limactl, ollama, omlx, osascript, podman, shortcuts, xcodebuild — PATH lookup on the agent's PATH (with `~/.omlx/bin/omlx` and `/Applications/oMLX.app/Contents/MacOS/omlx-cli` fallbacks for `omlx`), so "present" means "the exec endpoint can run it". The gallery uses it to say "not on this Mac" instead of offering Install |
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
`notify:{configured:bool, topic:string}`. Publishing failures are logged and never block the
sampler.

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

`POST /v1/phone/link` — act tier. Body `{"device":{"model":"Pixel Fold","android":"16","app_version":"0.1.49"},
"tools":[{"name":"sms.list","description":"…","inputSchema":{…},"tier":"read"}, …]}`. The reply
is `text/event-stream`, held open for as long as the phone keeps it. `device.app_version` is the
Vitruvian Remote version on the phone (0.1.49 and later send it; older phones leave it out). The
agent keeps at most 32 printable ASCII characters of it and returns it in `GET /v1/phone`'s
`device`; the Mac menu compares it with the signed update feed and says when the phone is behind.
Events:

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

---

# v1.4 additions

Same rules as above. One new module: **Vitruvian Speaker** (`apps/desktop/vitruvian-speaker`), the menu bar
app (or Vitruvian extension) that reads coding-agent replies aloud on Google Home speakers.

The agent never imports Vitruvian Speaker's code (the inter-app boundary forbids it) and **never reads or
writes Vitruvian Speaker's settings, secrets, history, monitor-status, door or coding-agent hook files**.
It asks the Vitruvian Speaker program instead, so the rules for a value (its choices, ranges and clamps)
live in one place, Vitruvian Speaker, and the agent only carries them.

- **Which program.** The only file the agent still reads is the choice file
  `~/.gemini/speaker_door.json`, to learn which program is chosen: the app
  (`/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker`) or the Vitruvian extension's
  `bin/tool` (same flags). The choice file is read on every request, never written.
- **Minimum version.** `--version` counts only on exit 0 with a `major.minor[.patch]` version; `--state` only on exit 0 with valid JSON; an `--apply` refusal (exit 1, JSON error) is a valid answer, a non-zero exit without JSON is an error. A replay is gated too (`--no-history` needs 1.41.0); plain say is not. Before the first `--state` or `--apply` of a request the agent runs
  `<program> --version` (15 s bound). Below `1.41.0` (`MIN_SPEAKER_VERSION`) it never runs
  `--state` or `--apply` (an older program would take them for unknown arguments and start its
  menu-bar app) and answers the **update sentence**:
  `Update Vitruvian Speaker on <this Mac's name> (have X, need 1.41.0)`. `GET` returns it as
  `{available:false, installed:true, reason:<sentence>}`; `POST` returns it as `409`.
- **Not installed.** When the chosen program is missing, `GET` answers `installed:false,
  available:false` with `reason:"Vitruvian Speaker is not installed at <path>"` and nothing is run;
  `POST` returns `409` with the same sentence.

`GET /v1/speaker` → `{available, reason, installed, app_running, signed_in, enabled,
default_target, speech_length, structure_name, quiet_hours:{enabled,start,end,active},
targets:[{key, name, room, type, selected}], last?:{text, target, source, at}, …}`

The answer is the program's `--state --json` document (contract version 1, 15 s bound), mapped onto
the fields below and the ones in the sections that follow; every field the phone reads keeps its
name and meaning. A `--state` that times out, prints something that is not JSON, or has another
contract version answers `{available:false, reason:"…"}` with the cause, not an error status.

- `available` is the document's `config_initialized`; `false` carries Vitruvian Speaker's own
  `config_problem`, or "has not been set up on this Mac". `installed` means the chosen program is
  there. `app_running` is `chosen_running`. `signed_in` is `sign_in.signed_in`; no token or key is
  ever in the document, only whether one is saved.
- Every setting comes from `settings[]` by its key (`enabled`, `speech_length`,
  `announce_volume`, `speak_phone`, …; the phone's `poll_interval` is the program's
  `poll_interval_seconds`). `targets` is `speakers` (`selected` is `is_default`); `quiet_hours`,
  `snooze_until`, `structure_*`, `homes` (`id`, `name`, `selected`), `available_voices` (`language` → `lang`),
  `custom_voices`, `local_voice_name`, `agents` (from `hooks`, including `stale_command` and `hook_program`), `legacy_launch_agent`,
  `speaker_version`, `app_installed`, `owner_running`, `generic_settings` (`true` when `--state` carries a non-empty `settings[]` catalog), the `has_*` flags and monitor fields (from `sign_in` and `chat`) and
  `recent` (the newest 5) / `last` come from the document under the same names.
- `warnings` (`[string]`) is the program's own list of setup problems. It is new; older phones
  ignore it.
- `/v1/tools` gains `speaker`, resolved by the bundle path (or the chosen extension) rather
  than PATH, so the gallery can say "not on this Mac".

`POST /v1/speaker` (act) turns the requested fields into `--apply --json` operations
(`{"contract_version":1,"operations":[…]}`) on the chosen program. The agent does no checking of
its own: Vitruvian Speaker's rules are the one rule, so a value outside a range is clamped or refused
by Vitruvian Speaker, not by the agent, and the reply is the `GET` shape read back afterwards.

| Request field | Operation |
|---|---|
| `settings` (`{ "<catalog key>": <value>, … }`) | `set` for each entry after verifying the key exists in the current `--state` `settings[]` (unknown key → `400`) |
| any setting (`enabled`, `speech_length`, `quiet_hours_*`, `pause_media*`, `announce_volume*`, `speak_*`, `phone_*`, `local_*`, `gemini_voice`, `announcement_style`, `style_model`, `home_cast_voice`, `announce_*`, `*_enabled`, `*_announce`, `google_chat_source`, `gws_account`, `mute_own_messages`, `custom_style_prompt`, `poll_interval`) | `set` with the program's key (`poll_interval` → `poll_interval_seconds`) |
| `default_target` / `remove_target` | `setDefaultSpeaker` / `removeSpeaker` |
| `reset_settings` | `reset` |
| `oauth_client_id` (+ `oauth_client_secret`) | one `saveOAuthClient`; a secret without an id uses the custom client id from `--state` (none saved: 400 "Enter the client ID first.") |
| `slack_token`, `beeper_token`, `courier_token`, `gemini_api_key` | `setSecret` `slack` / `beeper` / `courier` / `geminiKey` (empty chat token sends `clearChatToken`; empty `gemini_api_key` sends `setSecret` `""`) |
| `snooze_minutes`, `snooze_until` | `snooze` (`minutes`, or `clear` for `""`; a future `snooze_until` is counted in minutes) |
| `beeper_network`, `courier_network` | `setNetwork` |
| `courier_read_anyway` | `setReadAnyway` |
| `import_antigravity` | `importAntigravity` |
| `agent_hook_action` `install:` / `remove:` / `add-instruction:` + agent | `agentHook` (`install`, `remove`, `addInstruction`) |
| `active_door` (+ optional `copy: true`) | `switchTo` (`copy: true` copies settings from the current door) |

The program refuses a batch that mixes `switchTo` or `agentHook` with anything else, so an update
that carries several kinds is sent as **separate `--apply` calls, in this order: the plain batch,
then `agentHook`, then `switchTo` last** (a switch changes which program is chosen). The first
failure stops the rest and is reported. The program's flag commands (`--sign-in [--chat]`,
`--sign-out [--chat]`, `--discover --save [--home <id>]`, `--chat-monitor start|stop`,
`--test-media-pause`) run after the plain batch, before the hook and the switch.

A refusal from `--apply` (`{"ok":false,"error":{code,message,…}}`) returns `400 {"error":"<the
program's message>"}`; `timed_out`, `apply_failed` and `config_unreadable` return `500`. A
`not_chosen` refusal means the choice file the agent read was stale: it reads the file again and
retries once on the program the refusal names (a second `not_chosen` is `409`). `agent_hook_action`
`disable-rival…` is `agentHook` `disableRival` (agent `claude_code`) and `remove-legacy-agent` is
`removeLegacyAgent`; both go alone, in the hook slot.

Helper actions that do not touch Vitruvian Speaker's files run as before: clipboard speech
(`speak_clipboard` → `--say`) and the voice preview (`preview_voice`, macOS `say` with the Mac voice
`--state` reports).

`POST /v1/speaker/say` (act) `{text}` → runs `VitruvianSpeaker --say <text>` (30 s bound) and
replies `{ok, output}` in the `/v1/argocd/sync` shape. `--say` is deliberate speech: it overrides
quiet hours but honours the master switch, and reports a refusal in `output` with `ok:false`.
409 when the app is not installed.

Act log lines: `act speaker: enabled=false default_target=kitchen` and `act speaker: say …`.

## v1.4.1: pause media while announcing

`GET /v1/speaker` maps `pause_media` (bool) and `pause_media_extra_seconds` (number) from
`--state --json`. `POST /v1/speaker` forwards both as `set` operations in `--apply --json`;
Vitruvian Speaker validates the range and returns a refusal (400) if out of range.

## v1.5: speaker volume and announce at a set volume

`GET /v1/speaker/volume` (read) → `{available, reason?, speaker, percent, muted, online}` — the
default speaker's volume, relayed from Vitruvian Speaker 1.9's `--volume`. Read, like `/v1/audio`: the
speaker's own buttons show it to anyone in the room. `online:false` means `percent` is only the last
level the speaker had; show it as offline. `available:false` with `reason` for Whole Home, a speaker
with no volume control, or an app older than 1.9.

`POST /v1/speaker/volume` (act) — exactly one of `{"percent": 0-100}` or `{"muted": bool}`; both
or neither, or a percent out of range, is 400 and nothing runs. Runs `--set-volume` / `--mute` /
`--unmute` (45 s bound) and answers in the `GET` shape with the level Google reports afterwards.
Google reports a change ~3 s late and Vitruvian Speaker waits for it, so this takes several seconds.

`GET /v1/speaker` maps `announce_volume_enabled` (bool) and `announce_volume` (0-100) from
`--state --json`, and `POST /v1/speaker` forwards both as `set` operations in `--apply --json`.

# v1.5.1 corrections

- `battery.temperature_c` is `null` when macOS does not report one (macOS 27 moved it into a
  child object's `BatteryData`; the agent now reads it from there). It was `0`, which the phone
  printed as "0°".
- `battery.system_watts` (new, nullable): the whole Mac's draw from the power adapter, from
  `PowerTelemetryData.SystemPowerIn`. `draw_watts` stays the battery's own discharge and is 0 on AC.
- `disk` reads the data volume (`/System/Volumes/Data`) and `used_bytes`/`used_percent` are
  total minus available. Reading `/` (the sealed system volume) showed a 90%-full disk as 1%.
- `/v1/processes` leaves out the agent's own `ps`. (It also left out `top` while the agent ran
  `top` for CPU usage; it now reads the kernel's counters instead, so a `top` you run yourself
  shows up like any other process.)

# v1.6 additions: answer Claude Code permission prompts from the phone

**One sentence.** When a Claude Code session on the Mac is about to show a permission dialog, and
"Answer Claude prompts here" is switched on in the phone app, the question goes to the phone
instead; Approve or Deny there becomes Claude Code's answer. Unanswered in time, the normal dialog
shows on the Mac, so nothing is ever lost.

## How it is wired

Claude Code's `PermissionRequest` hook (fires only when Claude Code would ask the user) runs
`vitruvian-remote-agent permission-hook`. That subcommand reads the hook JSON on stdin, POSTs it to
the agent on loopback, and blocks until the agent answers. The agent holds the request until the
phone decides or the wait runs out.

**One switch, and settings.json is it.** The phone's toggle calls
`POST /v1/claude/permissions/enabled`, which adds or removes our entry in `~/.claude/settings.json`.
There is no other on/off state: the feature is on exactly when our hook is in that file, so the
hook running at all means the feature is on. `vitruvian-remote-agent install-claude-hook
[--remove] [--settings PATH]` makes the same edit by hand, with the same code.

The entry the agent writes. The command is the **absolute** path of the running agent binary,
symlinks resolved (under launchd, `~/.local/bin/vitruvian-remote-agent` expanded), because Claude
Code is not promised to expand `~`:

```json
{"hooks":{"PermissionRequest":[{"matcher":"","hooks":[{"type":"command",
  "command":"/Users/you/.local/bin/vitruvian-remote-agent permission-hook","timeout":150}]}]}}
```

Editing rules, the same for the toggle and the subcommand:
- Only our entry is added or removed. Ours = a hook whose command names `vitruvian-remote-agent`
  and ends in `permission-hook`; an older or moved entry of ours is replaced, never duplicated.
  Every other key and hook is preserved; key order may change (the file is re-encoded).
- Idempotent: nothing to do means nothing is written.
- Every write copies the original to `settings.json.bak` first, then replaces the file atomically
  (temp file + rename), keeping its permissions (0600 for a new file). A symlinked settings.json is
  edited through the link.
- A settings.json that cannot be read or parsed (or whose `hooks` / `hooks.PermissionRequest` has
  the wrong shape) is **never** overwritten: the call fails and says the file was left untouched.

## The hook subcommand (Mac, stdin → stdout)

- Reads stdin: Claude Code's hook JSON. The agent uses `session_id`, `cwd`, `tool_name`,
  `tool_input`; `transcript_path` is accepted and not used yet; everything else is ignored.
- `POST http://127.0.0.1:7411/v1/claude/permission/ask` with bearer = contents of
  `<config-dir>/hook-token` (0600, created on agent start, never logged), body = the stdin JSON
  verbatim. Connect timeout 1 s; 145 s overall (above the agent's 140 s maximum wait, below Claude
  Code's 150 s). No proxy.
- Reply `{"decision":"allow"}` → print
  `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}`.
- Reply `{"decision":"deny","message":"…"}` → print
  `{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"deny","message":"<message or 'Denied from the phone'>"}}}`.
- Reply `{"decision":"ask"}`, any error, agent down, a non-200, no token file, or stdin that is not
  JSON → print nothing, exit 0: Claude Code shows its normal dialog. It never exits non-zero and
  never prints partial JSON. **The hook must never make Claude Code worse than without it.**

## Agent endpoints

`POST /v1/claude/permission/ask` — loopback only AND bearer = hook-token (403 off loopback, checked
first; 401 on a missing or wrong token, the pairing and MCP tokens included; the same rules as
`/mcp/phone`). There is no on/off check here: the hook only runs when the toggle installed it.
Behaviour:
- The body must be JSON with a non-empty `tool_name` (else 400, which the hook treats as "ask").
- Create a pending request `{id:"p-<n>", session_id, project (basename of cwd), cwd, tool,
  summary, detail, created_at, expires_at}`:
  - `summary`, one line for a notification: Bash → the command; Edit/Write/MultiEdit/NotebookEdit
    → `edit <tool_input.file_path or notebook_path>`; WebFetch → the URL; anything else, or a known
    tool missing its field → `<tool> <compact JSON of the input>`. Whitespace runs collapse to one
    space; at most 120 characters, the last being `…` when cut.
  - `detail`, for the phone to show: Bash → the full command; anything else → the input as
    indented JSON. At most 4 KiB, cut on a character boundary, ending in `…` when cut.
- Publish ntfy (key `claude-permission-<id>`, title `Claude wants to: <tool>`, body
  `<project> · <summary>`, priority `high`, tags `question`, click `vitruvian-remote://apps/claude`).
  Fire and forget; the existing ntfy configuration and mute switch apply.
- Wait up to `--permission-wait` (default 120 s, clamped to [5 s, 140 s] so the hook's 150 s
  timeout is never hit). Reply with the decision, or `{"decision":"ask"}` on timeout. If the hook's
  request is cancelled (Claude Code gave up / the user answered on the Mac), drop the pending
  request.
- At most 64 requests wait at once; past that the reply is `{"decision":"ask"}` straight away.

`GET /v1/claude/permissions` — act tier (it shows commands and paths): `{"enabled":bool,
"wait_seconds":N, "pending":[{id, session_id, project, cwd, tool, summary, detail, created_at,
expires_at}]}` oldest first. `enabled` is read from settings.json on every call (false when the
file is missing or cannot be parsed).

`POST /v1/claude/permissions/enabled` — act tier, body `{"enabled":bool}` → installs or removes the
hook as above and replies `{"enabled":bool,"settings_path":"~/.claude/settings.json"}`, the state
read back from the file. `400` when `enabled` is missing; `500 {"error":"…"}` when the file cannot
be read, parsed or written, with a message saying it was left untouched. Turning it off does not
touch pending requests; decide and the timeout still end them.

`POST /v1/claude/permissions/decide` — act tier, body `{"id":"p-3","decision":"allow"|"deny",
"message":"optional, deny only, ≤300 chars (longer is cut)"}` → `200 {}`; `404` unknown or already
answered/expired; `400` bad decision. Logged as `act claude: allow|deny <tool> in <project>`; the
command itself is not logged.

# v1.7 additions: Antigravity parity with Claude Code

Facts measured on agy 1.2.11 (2026-09-25), which this section relies on:
- Sessions: `~/.gemini/antigravity-cli/conversation_summaries.db` (SQLite, table
  `conversation_summaries`: conversation_id, title, preview, step_count, last_modified_time,
  workspace_uris, status e.g. `CASCADE_RUN_STATUS_IDLE`, not_fully_idle, killed, agent_name).
  Read it with `sqlite3 -readonly -json` (agy holds it open in WAL mode).
- agy prompts for `run_command` unless the command's leading words match a `command(<prefix>)` rule
  in `permissions.allow` of `~/.gemini/antigravity-cli/settings.json`. Headless `agy -p` cannot prompt
  and auto-denies such tools.
- A `PreToolUse` hook in agy's `hooks.json` that answers `allow` does NOT skip agy's own "Run this
  command?" prompt: agy reads it as "no objection" and still asks on the Mac, and a headless
  `agy -p` still auto-denies. Only `deny` is honoured. This agent therefore installs no hook in agy.

## Sessions and resume

`GET /v1/antigravity/sessions` (read tier): `{"available":bool,"reason":"…","sessions":[{id, title,
preview, project (basename of first workspace), steps, updated_at, state}]}` newest first, at most 20;
`state` is `killed` when killed, `working` when status is not IDLE or not_fully_idle is true, else
`idle`.

`POST /v1/antigravity/resume` (act tier), body `{"conversation_id":"…"|"" , "prompt":"…"}` → SSE
exactly like `/v1/exec/stream` (events `line`, `exit`), running
`agy -p <prompt> --output-format text [--conversation <id>]` in the conversation's workspace (else
`--exec-dir`). Empty id starts a new conversation.

## Permission prompts: not supported

Approving Antigravity prompts from the phone is not supported: in agy 1.2.11 a hook's 'allow' does
not skip agy's own prompt, and headless runs still refuse commands that need permission. A
phone-sent prompt therefore works for anything agy can do without asking; commands that need
permission are refused, and the reply says so.

`GET /v1/claude/permissions` and the rest of the v1.6 queue are unchanged and hold Claude Code's
prompts only.

# v1.8 additions: speak on this Mac

Vitruvian Speaker can speak on the Mac it runs on as well as (or instead of) the Google Home speakers.
The contract is [`apps/desktop/vitruvian-speaker/docs/local-speech.md`](../../../desktop/vitruvian-speaker/docs/local-speech.md).

`GET /v1/speaker` gains `speak_home` (bool), `speak_local` (bool), `local_voice` (string, an
`AVSpeechSynthesisVoice` identifier) and `local_voice_name` (string: the identifier's last dotted
component, e.g. `Aaron`; the raw identifier when that is not a plain name). Absent from the file
means today's behaviour: `true`, `false` and `com.apple.ttsbundle.siri_Aaron_en-US_premium`.

`POST /v1/speaker` accepts `speak_home` and `speak_local` (bools). Both `false` is accepted and
written: the user asked for silence, and Vitruvian Speaker reports it. The voice is not settable here --
which voices are installed is only known on the Mac, so it is chosen there. As before, only the keys
sent are written and every other key in the file is kept.

The phone reads a reply without `speak_home`/`speak_local` as an agent older than v1.8 and hides the
two switches.

# v1.9 additions: pairing by QR code

`GET /pair?code=NNNNNN` (read, no token) returns a small HTML page, the target of the QR code the
menu bar app shows. It never checks the code, so it cannot be used to guess one; `POST /v1/pair`
remains the only judge. Its button is the app link
`vitruvian-remote://pair?code=NNNNNN&name=<short hostname>&url=http%3A%2F%2F<Host>`, as a Chrome
`intent:` URL with `package=dev.vitruvian.remote`. `<Host>` is the request's own `Host` header,
the address the phone already reached, and must be a bare `host[:port]` or the page is a 400. A
code that is not six digits is a 400. The page sends `Content-Security-Policy: default-src 'none'`.

# v1.10 additions: Vitruvian Speaker sources and replay

Vitruvian Speaker 1.23 can switch each sender on and off under its master switch (`enabled`): the two
coding agents, and the chat apps it watches. The phone gets the same switches, and a list of recent
broadcasts it can replay with a tap.

`GET /v1/speaker` gains `announce_claude_code`, `announce_antigravity`, `announce_opencode`, `announce_codex`,
`slack_enabled`, `google_chat_enabled` and `beeper_enabled` (bool; the program's setting of the same
name) and `recent` (`[{text, target, source, at}]`, the newest 5 of the program's history, newest
first). `last` stays, and is `recent[0]` whenever both are present.

`POST /v1/speaker` accepts the six switches as optional bools; each is a `set` operation. A body
with none of the recognised fields is 400.

**Replay** is `POST /v1/speaker/say` with the broadcast's `text`; no new endpoint. Two notes:

- The agent runs `--say` with `CLAUDECODE`, `ANTIGRAVITY_AGENT` and `AI_AGENT` removed from the
  child's environment. Vitruvian Speaker 1.23 infers who is speaking from those, so an agent started
  from a coding agent's shell would otherwise have a replay held by that agent's switch. Removing
  them works on every Vitruvian Speaker version; passing `--source user` would be refused by one older
  than 1.23.
- A replay runs `--say <text> --no-history` (Vitruvian Speaker 1.41+), so it is not listed again. The
  agent no longer snapshots and restores a history file.

The phone reads a reply without the five switches as an agent older than v1.10 and hides them. With
no `recent` it falls back to `last` as a one-row list.

---

## v1.11 — Vitruvian Speaker door routing, Gemini TTS & announcement style

Vitruvian Speaker ships through two doors (`apps/desktop/vitruvian-speaker/Sources/VitruvianSpeakerCore/Door.swift`):
the standalone `/Applications/Vitruvian Speaker.app` bundle (`"app"`) and the Vitruvian extension under
`~/Library/Application Support/Vitruvian/Tools/dev.vitruvian.speaker` (`"extension"`). Which
door is chosen is recorded in `~/.gemini/speaker_door.json`, which the agent reads (and never writes)
to pick the program. `active_door` is the document's `active_door`; `active_door` in a POST is a
`switchTo` operation, which Vitruvian Speaker refuses if that side is not installed (400).

When the choice file chooses `"extension"` (or records no choice and the standalone `.app` is
absent) and the extension's `bin/tool` exists outside `.Trash`, every request goes to that program
(`--version`, `--state`, `--apply`, `--say`, `--volume`, ...).

`GET /v1/speaker` adds nine fields: `active_door` (`"app"` \| `"extension"`), `local_engine`,
`gemini_voice`, `has_gemini_key` (bool, the value never leaves the Mac), `announcement_style`,
`style_model`, `beeper_announce`, `beeper_networks` (`[{key, name, state}]`; `state` is `"reading"`,
`"muted"` or `"skipped"`, from `chat.beeper_networks`) and `mute_own_messages`. Each is the
program's setting of that name (or its `sign_in` / `chat` entry).

`POST /v1/speaker` accepts `local_engine`, `gemini_voice`, `announcement_style`, `style_model`
and `beeper_announce` as optional strings and `mute_own_messages` as an optional bool (each a `set`;
Vitruvian Speaker refuses an unknown value with 400), and `beeper_network` as an optional
`{"key": string, "reading": bool}` object (`setNetwork`).

---

## v1.12 — Phone announcements (`This phone`)

Vitruvian Speaker can speak announcements on the paired Android phone over the phone bridge in addition to
(or instead of) the Google Home speakers and the Mac itself.

`GET /v1/speaker` adds `speak_phone`, `phone_pause_media` and `phone_headphones_only` (the
program's settings) and `phone_connected` (bool): whether the phone bridge currently holds an open
`/v1/phone/link` stream.

`POST /v1/speaker` accepts `speak_phone`, `phone_pause_media` and `phone_headphones_only` as
optional bools; each is a `set` operation.

`POST /v1/speaker/phone-say` — loopback (no bearer required from local processes on the Mac) or
act tier (pairing bearer token required from non-loopback peers), body up to 12 MiB:
`{"text": string, "wav_base64"?: string, "pause_media"?: bool, "headphones_only"?: bool}`.
- Blank `text` returns `400`.
- When `pause_media` or `headphones_only` is omitted, defaults are the `phone_pause_media` and
  `phone_headphones_only` settings in the chosen program's `--state`.
- Loopback requests without a bearer token must send `Content-Type: application/json` (`415` otherwise).
- When no phone link is open, replies `200 {"ok": false, "spoken": false, "reason": "no phone connected"}`.
- Otherwise dispatches `phone.speak` (`read` tier, 60–210 s timeout scaled to audio/text length) over the phone bridge and returns
  `200 {"ok": true, "spoken": bool, "skipped"?: bool, "reason"?: string, "engine"?: "gemini"|"mlkit_tts"|"android_tts"}`. The phone also sends `"partial": true` when ML Kit stopped partway (it never retries with the Android voice once audio has started, so nothing is said twice); the Mac does not forward it.

---

## Cast voice, cloned voices and a custom announcement style

`GET /v1/speaker` adds `home_cast_voice` (bool: Google Home plays the selected local (Gemini)
voice cast to it instead of its own cloud voice), `custom_voices` (`[{id, name}]`, from the
document's `custom_voices`) and `custom_style_prompt` (the instruction used when `announcement_style`
is `"custom"`, omitted when empty).

`announcement_style` also accepts `"custom"`. `gemini_voice` is one of the prebuilt voices **or**
the `id` of any entry in `custom_voices`; a stored value that is neither reads as `"Kore"`.

`POST /v1/speaker` accepts `home_cast_voice` as an optional bool, `announcement_style:
"custom"`, and a `gemini_voice` matching a custom voice `id`; an unknown `gemini_voice` is refused by
Vitruvian Speaker (400). `custom_voices` is read-only here; `custom_style_prompt` can be set or cleared
via POST.

---

## Full Desktop Vitruvian Speaker parity

### `GET /v1/speaker` parity extensions

The following status and diagnostic fields bring `/v1/speaker` to full parity with desktop `VitruvianSpeakerToolCore`:

| Field | Type | Description |
|---|---|---|
| `quiet_hours.active` | bool | Whether quiet hours are currently silencing announcements |
| `snooze_until` | string \| null | ISO-8601 UTC timestamp until which announcements are snoozed, or `null` when not snoozed |
| `available_voices` | `[{id, name, lang}]` | Installed macOS voices, as Vitruvian Speaker lists them (`language` → `lang`) |
| `structure_id` | string | Google Home structure ID |
| `homes` | `[{id, name}]` | Available Google Home structures discovered from targets |
| `account_email` | string | Google account email address (`sign_in.email`) |
| `has_oauth_client` | bool | Whether custom Google Cloud OAuth client credentials exist |
| `has_antigravity_tokens` | bool | Whether local Antigravity OAuth tokens file is available to import |
| `monitor_running` | bool | Whether the chat-monitor background monitoring process is active |
| `last_poll_at` | string | Timestamp of the last chat monitor poll cycle |
| `slack_identity` | string | Authenticated Slack identity |
| `active_google_chat_backend` | string | Active Google Chat backend (`"api"` or `"gws"`) |
| `chat_runtime_error` | string | Recent runtime error reported by chat monitor |
| `has_slack_token` | bool | Whether Slack token is stored in secrets |
| `has_beeper_token` | bool | Whether Beeper access token is stored in secrets |
| `has_google_chat_token` | bool | Whether Google Chat OAuth refresh token is stored in secrets |
| `has_chat_access` | bool | Whether Google Chat consent has been granted (Google Chat only; equal to `has_google_chat_token`) |
| `gws_installed` | bool | Whether `gws` CLI executable is installed on the Mac |
| `gws_account` | string | Google Workspace account email configured for chat monitor |
| `google_chat_source` | string | Backend for Google Chat (`"auto"`, `"api"`, or `"gws"`) |
| `poll_interval` | int | Polling frequency in seconds (`poll_interval_seconds`; Vitruvian Speaker owns the default and range) |
| `agents` | `[{agent, hook_state, speaks_twice, configured_by_instruction}]` | Integration status for `claude-code`, `antigravity`, `opencode`, and `codex` (phone can install, update, or remove hooks for all four) |
| `legacy_launch_agent` | bool | Whether Vitruvian Speaker reports the legacy chat-monitor launch agent |
| `custom_oauth_client_id` | string | Saved Google Cloud OAuth client ID (always shown on phone) |
| `has_custom_oauth_secret` | bool | Whether custom OAuth client secret is saved |
| `speaker_version` | string | Version of the installed Vitruvian Speaker application |
| `settings` | `[{key, kind, label, value, shown, choices?:[{value, label}], limits?:{min, max, step, default_value}}]` | Vitruvian Speaker's own `--state --json` catalog passed through verbatim when `available: true` (omitted when unavailable). Current phones read labels, choice lists, limits, and visibility rules directly from this array; top-level fields remain for older phones |
| `outputs_label` | string | Vitruvian Speaker's summary of active outputs (`outputs_label` from `--state --json`), omitted when unavailable |
| `outputs_footer` | string | Vitruvian Speaker's explanation of active outputs (`outputs_footer` from `--state --json`), omitted when unavailable |
| `targets[].display_line` | string | Vitruvian Speaker's formatted label for each speaker (`speakers[].display_line` from `--state --json`) alongside `key`, `name`, `room`, `type`, and `selected` |

`available_voices` comes from Vitruvian Speaker's `--state` (the agent no longer runs `say -v '?'` or caches a
listing), so it follows whatever Vitruvian Speaker lists.

### `POST /v1/speaker` parity updates

The update endpoint supports these additional configuration actions and secret updates:

| Field | Type | Behavior |
|---|---|---|
| `quiet_hours_start`, `quiet_hours_end` | string (`HH:MM`) | `set`; Vitruvian Speaker refuses invalid times (400) |
| `snooze_until` | string \| null | `""` or `null` clears the snooze (`snooze` with `clear`); a future ISO-8601 time is sent as the minutes to it (the program snoozes for `1`–`240` minutes); a time in the past or an unparseable one is 400 |
| `snooze_minutes` | int | `snooze` with `minutes`; Vitruvian Speaker refuses values outside `1`–`240` (400) |
| `custom_style_prompt` | string | Updates or clears phrasing rewrite instruction |
| `local_voice` | string | `set` the macOS system voice identifier |
| `preview_voice` | bool | Previews the Mac voice (the program's `local_voice`) locally via macOS `say` (never broadcasts to speakers) |
| `test_media_pause` | bool | Executes `VitruvianSpeaker --test-media-pause` |
| `active_door` | `"app"` \| `"extension"` | `switchTo`, sent last and alone; Vitruvian Speaker changes the choice file, not the agent |
| `discover` | bool | Executes `VitruvianSpeaker --discover` to refresh targets |
| `structure_id` | string | Switches the active home via `VitruvianSpeaker --discover --save --home <id>` |
| `remove_target` | string | `removeSpeaker` |
| `sign_in` | bool | Launches `VitruvianSpeaker --sign-in` detached on the Mac so the user can complete Google Home OAuth in the Mac browser |
| `sign_out` | bool | Runs `VitruvianSpeaker --sign-out` (the program clears its own tokens) |
| `import_antigravity` | bool | `importAntigravity` |
| `grant_chat` | bool | Launches `VitruvianSpeaker --sign-in --chat` detached on the Mac so the user can grant Google Chat OAuth consent |
| `disconnect_chat` | bool | Runs `VitruvianSpeaker --sign-out --chat` |
| `speak_clipboard` | bool | Reads text from the macOS clipboard and announces it |
| `google_chat_source` | `"auto"` \| `"api"` \| `"gws"` | `set` |
| `gws_account` | string | Configures GWS account email for chat monitor |
| `poll_interval` | int | `set` `poll_interval_seconds` (Vitruvian Speaker clamps or refuses out-of-range values) |
| `slack_token` | string | `setSecret` `slack` (empty string clears) |
| `beeper_token` | string | `setSecret` `beeper` (empty string clears) |
| `gemini_api_key` | string | `setSecret` `geminiKey` (empty string clears) |
| `oauth_client_id`, `oauth_client_secret` | string | one `saveOAuthClient` (a secret alone uses the saved custom client id; none saved is 400 "Enter the client ID first.") |
| `agent_hook_action` | string | `agentHook` for `"install:<agent>"`, `"remove:<agent>"`, `"add-instruction:<agent>"` (`claude-code`, `antigravity`, `opencode`, `codex`), sent alone after the plain batch. `"disable-rival…"` is `agentHook` `disableRival` and `"remove-legacy-agent"` is `removeLegacyAgent`, each alone |
| `chat_monitor_action` | `"start"` \| `"stop"` | Starts or stops the chat monitor daemon |
| `reset_settings` | bool | `reset` |

### Courier beside Beeper

Vitruvian Speaker 1.37 reads chats from Courier as well as Beeper: the same local API on its own port,
with its own token and its own switch, Announce choice and network list. The agent mirrors them the
way it mirrors Beeper's.

`GET /v1/speaker` adds `courier_enabled`, `courier_announce` (`"direct_and_mentions"` \| `"all"`),
`courier_networks` (`[{key, name, state, read_anyway?}]`; `read_anyway: true`, sent only when true,
marks a network read through Courier although Vitruvian Speaker's own Slack or Google Chat reader covers
it), `courier_networks_listed` / `beeper_networks_listed` (bool: whether the running monitor has
listed that app's networks; until it has, only the saved mutes are known) and `has_courier_token`
(bool, the value never leaves the Mac). All come from the document's settings and `chat` entry.

`POST /v1/speaker` accepts:

| Field | Type | Operation |
|---|---|---|
| `courier_enabled` | bool | `set`. Vitruvian Speaker refuses turning it on while no Courier token is saved (400) |
| `courier_announce` | `"direct_and_mentions"` \| `"all"` | `set` |
| `courier_network` | `{"key": string, "reading": bool}` | `setNetwork` (app `courier`), as `beeper_network` does Beeper's |
| `courier_read_anyway` | `{"key": string, "on": bool}` | `setReadAnyway`: a network Vitruvian Speaker's own reader covers is read through Courier as well, which is how a second Slack workspace is heard |
| `courier_token` | string | `setSecret` `courier` (never logged or echoed); an empty string clears it, and Vitruvian Speaker turns Courier off |

### `POST /v1/speaker/say` replay support

Accepts `replay: true` or `replay_id: "<id>"`. A `replay_id` is looked up in the `recent` list of
the program's `--state` (the agent reads no history file) and its text is said with
`--say <text> --no-history`, so a replay is not recorded again; an id that is no longer there is
400. Plain `POST /v1/speaker/say` stays plain `--say <text>`.

---

## Say who an announcement is from

Vitruvian Speaker can start each announcement with the app it came from ("Claude: …"), or the app and
the session when several sessions of one app are talking ("Claude, Courier: …"). It is one choice
setting, `announce_source`, off by default.

`GET /v1/speaker` adds `announce_source` (`"off"` \| `"app"` \| `"app_and_session"`), read
from the document's settings. An older Vitruvian Speaker sends nothing; the phone reads that as off and
hides the row, because the catalog has no `announce_source` entry.

`POST /v1/speaker` accepts `announce_source` with the same values; it is a `set` operation, and
Vitruvian Speaker rejects any other value.

---

# Sony Google TV (`/v1/tv`)

Drives a Sony Google TV over wireless ADB from the Mac.

### `GET /v1/tv` (read)

Connects to the configured TV (`adb connect <address>`) and runs a single combined shell query (`dumpsys power`, `dumpsys window displays`, `/proc/meminfo`) with a 5 s timeout.

```json
{
  "available": true,
  "reason": "",
  "connected": true,
  "awake": true,
  "dreaming": false,
  "foreground": "Projectivy Home",
  "mem_available_mb": 1024,
  "address": "192.168.86.31:5555"
}
```

- `available`: `true` when `adb` is found on the Mac (`/opt/homebrew/bin/adb`, `/usr/local/bin/adb`, `~/Library/Android/sdk/platform-tools/adb`, or `PATH`).
- `foreground`: one of `"Projectivy Home"`, `"SmartTube 4K"`, `"AerialViews 4K"`, `"Disney+"`, `"Netflix"`, `"Awake"`, or `"Standby"`.
- `address`: read from `~/.config/vitruvian/tv.json` (`address` or `tvAddress`), falling back to `~/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.tv/storage.json`, then `"192.168.86.31:5555"`.

### `POST /v1/tv/act` (act — Bearer token)

Accepts `{"action": "<action>", "target": "<target>", "url": "<url>", "address": "<address>"}` and replies with the refreshed `GET /v1/tv` state JSON.

| `action` | `target` / `url` / `address` | Behavior |
|---|---|---|
| `toggle_power` | – | Atomically checks `mWakefulness` and sends `KEYCODE_SLEEP` when awake/dreaming or `KEYCODE_WAKEUP` when asleep |
| `start_aerial` | – | Wakes the TV and starts AerialViews 4K daydream (`com.android.systemui/.Somnambulator`) |
| `launch_app` | `projectivy` \| `smarttube` \| `disney` \| `netflix` | Wakes the TV and launches the app via `monkey` |
| `hdmi` | `1` \| `2` \| `3` \| `4` | Wakes the TV and switches to the Sony external HDMI passthrough input (`HW1`–`HW4`) |
| `key` | `volume_up` \| `volume_down` \| `mute` \| `play_pause` \| `home` \| `back` \| `up` \| `down` \| `left` \| `right` \| `select` | Sends the corresponding Android `input keyevent` code |
| `cast_url` | `url`: `http://...` or `https://...` | Validates and safely quotes the URL, then opens it in SmartTube (`com.liskovsoft.smarttubetv.beta`) |
| `trim_caches` | – | Runs `pm trim-caches 999999999999999999` |
| `reconnect` | optional `address`: `<host>:<port>` | Runs `adb disconnect <address>` followed by `adb connect <address>` to reset stale TCP transports and re-trigger the TV's USB debugging authorization prompt |
| `set_address` | `address`: `<host>:<port>` | Validates `host:port`, persists it to `~/.config/vitruvian/tv.json`, and reconnects ADB to the new address |



# v1.13 additions: every Claude question, drawn by the phone (A2UI)

**One sentence.** Besides tool permissions, the phone can now answer Claude's multiple-choice
questions (`AskUserQuestion`), approve or send back a plan (`ExitPlanMode`), and fill in an MCP
server's form (`Elicitation`). The agent sends each one as an [A2UI](https://a2ui.org) screen (v0.9 since v1.16)
built only from the basic catalog, and checks every answer against the question it holds. Design:
[docs/agent-questions.md](../docs/agent-questions.md).

The v1.6 endpoints are unchanged and still list permission questions only, so older phones keep
working.

## The hook

The toggle now writes our entry under two events, `PermissionRequest` and `Elicitation`, both
running the same `permission-hook` command. The editing rules of v1.6 apply to both; a
`hooks.Elicitation` of the wrong shape is never overwritten. **The `PermissionRequest` entry is
still the switch**: the feature is on when it is present. An install made before v1.13 has no
`Elicitation` entry; `forms` below says so, and turning the feature on again adds it.

The hook subcommand now posts its stdin to `POST /v1/claude/questions/ask` and prints the reply's
`output` object as-is. If the agent answers 404 there (an older agent still running after an
update), it posts to `/v1/claude/permission/ask` and translates the decision as in v1.6. Anything
else (an error, a non-200, `{"decision":"ask"}`) prints nothing: Claude Code shows its own dialog.
`--agent-url http://127.0.0.1:<port>` points the hook at a second agent for testing; only loopback
URLs are accepted.

## `POST /v1/claude/questions/ask`

Loopback only, bearer = hook-token (the same rules as `/v1/claude/permission/ask`). Body = the
hook's stdin verbatim. What happens depends on the question:

| Hook input | Kind | Treatment |
|---|---|---|
| `PermissionRequest`, any tool except the two below | `permission` | Parked in the v1.6 queue (`p-<n>`), so old and new phones both see it |
| `PermissionRequest`, `tool_name: AskUserQuestion` | `choice` | Parked here (`q-<n>`) |
| `PermissionRequest`, `tool_name: ExitPlanMode` | `plan` | Parked here |
| `Elicitation`, `mode` `form` (or absent) | `form` | Parked here, if every schema property maps to a control (string, number, integer, boolean, string `enum` or `oneOf` of `const`s); otherwise `ask` |
| `Elicitation`, `mode: url` | — | `ask`: a link is never accepted from the phone |
| Anything else, or a question too big (more than 8 questions, 32 options or 32 fields) | — | `ask` |

**A phone that cannot draw A2UI never makes Claude wait.** `choice`, `plan` and `form` park only
when the phone has said it can draw A2UI: its `POST /v1/phone/link` body carries
`"capabilities":["a2ui"]`, or it has called `GET /v1/claude/questions`. Otherwise the reply is
`{"decision":"ask"}` at once and the Mac dialog shows straight away. `GET /v1/phone` reports the
remembered list as `capabilities`.

Parked questions use the v1.6 rules: the `--permission-wait` deadline, at most 64 waiting, dropped
when the hook hangs up, and `{"decision":"ask"}` on timeout. For `permission`, `choice` and `plan`
the Mac dialog stays open while the phone has the question; whichever answers first wins (v1.14
clears the phone's copy when the Mac wins). **A `form` is different:** Claude Code shows the Mac
form only after the hook replies (measured on Claude Code 2.1.336), so a form waits for the phone
at most `--form-wait` (90 seconds by default), or `--permission-wait` if that is shorter (v1.15; 20 seconds before v1.18, 45 before v1.23). Its entry's `expires_at`
says so. The ntfy title says what kind of question it
is: `Claude has a question`, `Claude's plan is ready`, `<server> needs details`.

Reply: `{"output": <hook output>}` or `{"decision":"ask"}`.

## `GET /v1/claude/questions`

Act tier. `{"enabled":bool, "forms":bool, "wait_seconds":N, "pending":[…]}`, oldest first, permission
questions included. `forms` is true when the `Elicitation` entry is installed too. Each entry:

```json
{"id":"q-1","kind":"choice","session_id":"…","project":"acme","created_at":"…","expires_at":"…",
 "summary":"Which colour do you prefer?","a2ui":[{"version":"v0.9","createSurface":{…}},
 {"version":"v0.9","updateDataModel":{…}},{"version":"v0.9","updateComponents":{…}}]}
```

`a2ui` is two A2UI messages: `createSurface` (surface id = question id, the basic catalog, and the
screen's starting data model) and `updateComponents`. The phone draws them and posts what a button
sends. The golden files in `macagent/testdata/questions/` show one screen of each kind.

## `POST /v1/claude/questions/answer`

Act tier. Body `{"id":"q-1","action":{"name":"…","context":{…}}}`: the tapped button's action name
and its resolved context. Replies `200 {}`; `400 {"error":"<one line to show under the button>"}`
when the answer fails the check (the question stays open); `404` when it is unknown, answered or
expired.

| Kind | Actions | Context the check reads |
|---|---|---|
| `permission` | `approve`, `deny` | `note` (deny only, ≤300 characters) |
| `choice` | `answer` | `q<i>_picked` (list of option labels; one unless multi-select) or `q<i>_other` (free text, ≤1,000 characters), one of the two for every question |
| `plan` | `approve`, `deny` | `mode`: `auto` or `default` (approve); `note` (deny, ≤300; empty sends "Keep planning") |
| `form` | `submit`, `decline` | `f<i>`, one per schema property in order, checked against its type, enum, length and range; required ones present; anything else dropped; strings ≤4 KiB |

What the agent prints for Claude Code, built from **its own copy** of the question, never the
phone's:

- `choice` → allow, `updatedInput` = the original `tool_input` plus `answers` keyed by question text
  (a label, a list of labels for multi-select, or the typed text).
- `plan` approve → allow, `updatedInput` = the original `tool_input` (a bare allow is ignored by
  Claude Code), plus `updatedPermissions: [{type:"setMode", mode:"auto", destination:"session"}]`
  for `auto`. Deny → deny with the note as the message; Claude revises the plan.
- `form` → `{"hookSpecificOutput":{"hookEventName":"Elicitation","action":"accept","content":{…}}}`,
  or `"action":"decline"`.
- `permission` → as v1.6.

# v1.14 additions: a question answered on the Mac leaves the phone

**One sentence.** When a permission prompt, a multiple-choice question or a plan approval is
answered on the Mac, the agent now drops the phone's copy at once, instead of leaving it on
`GET /v1/claude/questions` until the deadline (where answering it did nothing).

Measured on Claude Code 2.1.336, what Claude Code does with the waiting hook when the Mac dialog
wins:

| On the Mac | The waiting hook | What follows | How the agent learns |
|---|---|---|---|
| Approve, or answer the question | Left running until its own timeout | `PostToolUse` (or `PostToolUseFailure` if the tool then fails), same call, `answers` added for a question | The new hook entries below |
| No, or Escape | Killed | Nothing: the turn is interrupted | The hook's connection closes, which the agent already treated as "drop it" |

## The hook

The toggle now writes our entry under four events: `PermissionRequest`, `Elicitation`,
`PostToolUse` and `PostToolUseFailure`, all the same `permission-hook` command. The two new ones
have a 5-second timeout; Claude waits for them after every tool call, and they take a few
milliseconds. For those two events the hook sends only the call (`hook_event_name`, `session_id`,
`tool_name`, `tool_input`, never the tool's response) to `POST /v1/claude/questions/settled`,
waits at most 2 seconds, and prints nothing whatever happens.

**An update brings the new entries in.** At start the agent adds any of its entries that are
missing, but only when the feature is on with exactly this agent's command in
`PermissionRequest`. A second copy (a test one with its own `--config-dir`) never rewrites them to
itself. The usual `.bak` copy is kept.

## `POST /v1/claude/questions/settled`

Loopback only, bearer = hook-token. Body: `{"session_id","tool_name","tool_input",…}`. Drops the
oldest parked `permission`, `choice` or `plan` question with the same session and tool whose
`tool_input` fields all appear, with equal values (object keys in any order), in the body's. Its
waiting hook gets `{"decision":"ask"}` and exits; Claude has already moved on, so nothing changes
there. Reply: `{"dropped":0|1}`; `400` without `session_id` or `tool_name`.

Forms are not affected: the Mac form only appears once the hook has replied, so there is nothing
to race.

# v1.15: a short phone window for MCP forms

A `form` question now waits for the phone at most 20 seconds (or `--permission-wait` if
shorter), then the agent answers `{"decision":"ask"}` and the Mac form shows. Claude Code does not
show the Mac form until the hook replies, so the full two-minute window kept the Mac waiting.
`permission`, `choice` and `plan` keep the full wait. `wait_seconds` in `GET /v1/claude/questions`
is still the full wait; each entry's `expires_at` is its own deadline.

v1.18 raises the window to 45 seconds; see below.

# v1.16: the screens are A2UI v0.9

The phone's renderer (`androidx.a2ui` 1.0.0-alpha03, the latest) reads A2UI v0.9 only, so every
`a2ui` list in `GET /v1/claude/questions` is now v0.9: three messages per question,
`createSurface` (catalog `https://a2ui.org/specification/v0_9/catalogs/basic/catalog.json`),
`updateDataModel` (`path: "/"`, the whole starting model), then `updateComponents`. Every
envelope carries `"version":"v0.9"`, and data bindings are `{"path":"/q0/picked"}`. Components,
button action names and their contexts are unchanged, and so is the answer check. No released
phone read the v1.0 screens.

The phone says it draws them with `"capabilities":["a2ui"]` in its `POST /v1/phone/link` body.

An MCP form field's `description` is a `caption` Text under the field (v0.9's TextField has no
placeholder).

**Ids are unique across restarts.** `p-<n>` and `q-<n>` now count from the time the agent
started, in milliseconds (`q-1796552836883`), not from 1, so a restarted agent never reuses an id
a phone may still hold for an older question. Treat ids as opaque strings; the prefix still
says which queue a question is in.

# v1.17: MCP link requests reach the phone

An `Elicitation` with `mode: url` is now a question of kind `link` (it was `{"decision":"ask"}`),
for a phone that draws A2UI. Its screen: the server's name, the message, the link's host on its
own line, the link (cut at 300 characters), **Open link**, **Decline**, **Show it on the Mac**.
Only `https://` and `http://` links with a plain-ASCII host and no user name, at most 2 KiB, are
sent to the phone; anything else still gets the Mac's dialog at once. It uses the 20-second form window.

| Action | Hook output | Reply to `POST /v1/claude/questions/answer` |
|---|---|---|
| `open` | `{"hookSpecificOutput":{"hookEventName":"Elicitation","action":"accept"}}` | `200 {"open_url":"<the link>"}`: open it on the phone |
| `decline` | `…"action":"decline"` | `200 {}` |
| `mac` | none, so Claude Code shows its own dialog | `200 {}` |

Measured on Claude Code 2.1.337: a hook's `accept` opens nothing on the Mac, so the page opens
once, on the phone. `open_url` is the helper's stored copy of the link.

# Phones from the release after 0.1.64

The phone reads only `GET /v1/claude/questions` and answers through `POST
/v1/claude/questions/answer`; it no longer calls `/v1/claude/permissions` or
`/v1/claude/permissions/decide`. Those stay, unchanged, for older phones. `POST
/v1/claude/permissions/enabled` is still how the phone turns the feature on and off.

# v1.18: a 45-second phone window for forms and links

A `form` or `link` question now waits for the phone at most 45 seconds (was 20), or
`--permission-wait` if shorter. Twenty seconds left too little time for a person to notice the
notification and fill the form. Nothing else changes; `expires_at` still carries each deadline.

# v1.19: a screen can say someone is still answering

A form or link waits 45 seconds on a screen before it moves to the Mac (v1.18). That is enough to
tap a button, but not to type a form on a touch keyboard: on a Nest Hub one field took about 30
seconds, and the card vanished as the time ran out.

`POST /v1/claude/questions/busy` (act tier) with `{"id":"q-1"}` says someone is answering that
question on a screen right now. For a `form` or `link` it moves the deadline to 45 seconds from
now, never past `--permission-wait` after the question arrived (the wait every other kind gets
anyway), and never earlier than it already is. A screen sends it when someone starts filling the
question in, and again every 20 seconds or so while they keep going; once it stops, the question
moves to the Mac 45 seconds after the last one. Other kinds already have the full wait, so the
call changes nothing for them.

Replies `200 {"expires_at":"…"}` with the deadline now in force (the list's `expires_at` shows it
too), `404` when the question is unknown, answered or expired, `400` without an `id`. An older
agent answers `404` for the path itself; a screen should treat that as "no extension".

# v1.20: Vitruvian Hub asks the phone to let a screen answer

Vitruvian Hub shows Claude's questions on Cast displays and other screens. Before a screen may
answer them, the person allows it once, the way a TV sign-in is confirmed on a phone: the screen
shows a six-digit code, and the phone shows a card with the same code and Allow / Deny. Hub runs
on this Mac and asks through these three endpoints. All three are act tier (the pairing token, as
a bearer) and **loopback only** (`403` otherwise, even with the token).

`POST /v1/hub/pair` with `{"screen":"Lake Office display","code":"482917"}`. `screen` is trimmed
and must be 1–80 characters with no control characters; `code` must be exactly six ASCII digits
(`400` with a reason otherwise). Parks a question of kind `pair`, so `GET /v1/claude/questions`
lists it at once with summary `"<screen> wants to answer Claude"` and its A2UI screen
(`testdata/questions/pair.a2ui.json`). Replies `200 {"id":"q-…","expires_at":"…"}` without
waiting. It waits 120 seconds, or `--permission-wait` if shorter. `503` when 64 questions already
wait. If push is set up, ntfy gets "<screen> wants to answer Claude".

The phone answers it through `POST /v1/claude/questions/answer` like any question, with action
`allow` or `deny` (context ignored); any other action is `400`. Reply `200 {}`.

`GET /v1/hub/pair?id=q-…` → `200 {"decision":"pending"|"allow"|"deny"|"expired"}`. An unknown,
cancelled or timed-out id is `expired`. A decision stays readable for 5 minutes after it was made,
so a poll every few seconds never misses it.

`POST /v1/hub/pair/cancel` with `{"id":"q-…"}` → `200 {}`, also for an id already gone (`400`
without an `id`). It takes the card off the phone; Hub sends it when the person allowed or refused
the screen on the Mac first.

A `pair` question never reaches Claude Code: no hook waits on it, `settled` never matches it, and
`busy` does not lengthen it. An older agent answers `404` for these paths; Hub then confirms on the
Mac only.

# v1.21: Opt-in Safe LAN Mode, Multi-Phone Bridge, and Vitruvian Hub Proxy

## Opt-in Safe LAN Mode (`--lan` / `VITRUVIAN_REMOTE_LAN=1`)

When `--lan` (or `VITRUVIAN_REMOTE_LAN=1`) is enabled, `macagent` binds `0.0.0.0:<port>` (serving
loopback, Tailscale, and local Wi-Fi/LAN on one socket) and sets `"lan_enabled": true` on
`GET /healthz`.

For **any** request arriving from a LAN or external IP (`!is_loopback_addr && !is_tailscale_addr`):

- `/healthz`, `/pair`, and `/v1/pair` remain reachable without a bearer token so pairing and health
  checks work on local Wi-Fi without Tailscale.
- **Every other endpoint** (including all read endpoints such as `/v1/metrics` and `/v1/hub/status`)
  requires `Authorization: Bearer <token>` (or a valid `vremote_hub` session cookie / `_vhub_session`
  bootstrap on Hub proxy routes). Missing auth returns `401 {"error":"pairing required on LAN"}`;
  an invalid token/cookie returns `403`.

The QR code served via `macmenu` / `GET /pair` optionally carries `&lan=http%3A%2F%2F<lan-ip>%3A7411`
and passes it through into `vitruvian-remote://pair?...&lan=...` when LAN mode is enabled.

## Multi-Phone `PhoneBridge` & Cast (`/v1/phone`, `/v1/phone/cast`)

- `POST /v1/phone/link` accepts optional `device.id` and `device.name`. If `device.id` is omitted or
  empty, the agent synthesizes `legacy:<model>`. Opening a link only replaces an existing link with
  the same `device.id`, allowing multiple phones (e.g. a daily phone and a desk display) to stay
  connected simultaneously.
- `GET /v1/phone` preserves all top-level fields (reflecting the active primary
  device) and adds `"devices"`:
  `[{ id, name, model, android, app_version, connected, since, trust_until, tools, capabilities, hub_active }]`.
- `POST /v1/phone/primary` (act tier — Bearer token): body
  `{ "device_id": "<id>" }`. Promotes an already-connected phone to be the active
  primary target (`400` if `device_id` missing/empty, `404` if not connected) and
  returns the updated `GET /v1/phone` payload.
- `POST /v1/phone/cast` (act tier — Bearer token): body
  `{ "device_id": "<id>", "action": "open" | "close", "show": "<optional profile:/pages:>", "title": "<optional display title>" }`.
  Validates `action`, dispatches `hub.open` or `hub.close` to `device_id`, updates `hub_active`, and
  returns `{ "ok": true, "device_id": "<id>", "result": ... }`.

## Vitruvian Hub (DashHub) Reverse Proxy

`macagent` reads DashHub's runtime descriptor (`{"port": u16, "client_token": "..."}`) from
`VITRUVIAN_HUB_CLIENT_INFO` or `~/Library/Application Support/Vitruvian Atrium/ToolData/dev.vitruvian.hub/runtime/hub-client.json`.

- `GET /v1/hub/status` (read tier on Tailscale/loopback; bearer-required on LAN): probes
  `127.0.0.1:<port>/api/client/meta` with `X-Vitruvian-Hub-Client` and returns
  `{ "available": bool, "reason": string, "profiles": [...], "pages": [...] }`.
- `POST /v1/hub/session` (act tier — Bearer token): mints a random 32-byte hex `session_token`
  (bounded in-memory store, max 32 entries, 24 h TTL, cleared on token rotation) and returns
  `{ "session_token": "<hex>", "bootstrap_url": "/hub?_vhub_session=<hex>" }`.
- `GET /hub`: with a valid `?_vhub_session=<token>`, strips `_vhub_session` (preserving `show`,
  `profile`, `pages`, etc.) and returns `302 Found` to `/hub?...` with
  `Set-Cookie: vremote_hub=<token>; HttpOnly; SameSite=Lax; Path=/`. With a valid `vremote_hub`
  cookie or `Authorization: Bearer`, proxies to `127.0.0.1:<port>/` while injecting
  `X-Vitruvian-Hub-Client`, `Host: 127.0.0.1:<port>`, and rewriting `Origin` to
  `http://127.0.0.1:<port>`.
- DashHub subresource and API paths (`/assets/*`, `/api/*`, `/p/*`, `/icons/*`, `/sounds/*`,
  `/ext/*`, `/favicon*`, `/manifest*`) proxy only with a valid `vremote_hub` cookie or Bearer
  token (`401`/`403` otherwise).
- `/api/admin/*`, `/edit`, `/setup`, `/app`, and path-traversal attempts are explicitly blocked with
  `403 Forbidden` by `macagent`.
- SSE streams (`/api/events`, `/api/audio`, or `Content-Type: text/event-stream`) stream chunks
  directly without buffering and close the upstream connection cleanly on client disconnect.

---

# v1.22: KDE Connect Slice 1 core continuity

Mutating and phone-control Slice 1 endpoints (`act` tier) require `Authorization: Bearer <token>`.
Read-only status polling (`GET /v1/find-mac`, `GET /v1/find`, `GET /v1/clipboard/sync`) matches
`GET /v1/phone` without auth on Tailscale/loopback (and requires Bearer auth on LAN); `GET /v1/events/mac` accepts Bearer auth or loopback (`act_or_loopback`).

## Share (Phone ↔ Mac)

- `POST /v1/share/file` (act) — Accepts `application/octet-stream` body (either `Content-Length` or `Transfer-Encoding: chunked`) up to **256 MiB** (`413 Payload Too Large` above), using the `X-File-Name` header (sanitized and placed atomically into canonicalized `~/Downloads` with mode `0644`, never auto-executed). Emits `share.file` on `/v1/events/mac` and replies `201 {"ok":true,"path":"…","filename":"…","bytes":…,"sha256":"…"}`.
- `POST /v1/share/url` (act) — Accepts `{"url":"https://…","title":"…","open":true}`. Rejects non-HTTP(S) schemes with `400`; opens validated URLs on macOS, emits `share.url` on `/v1/events/mac`, and replies `200 {"ok":true,"url":"…"}`.
- `POST /v1/phone/share` (act) — Initiates a Mac → Phone share (`kind`: `"file"`, `"url"`, or `"text"`). For `"file"` (`path`), stages the file for up to 10 minutes (`256 MiB` cap), emits `share` on `/v1/events`, and invokes `phone.share.receive` (`kind: "file"`, `id`, `filename`, `bytes`, `sha256`, `download_path: "/v1/share/staged/{id}"`) on the linked phone. For `"url"`, validates `http`/`https`, emits `share` on `/v1/events`, and invokes `apps.open` (`target: url`). For `"text"`, invokes `phone.share.receive` (`kind: "text"`, `text`).
- `GET /v1/share/staged/{id}` (act; alias `GET /v1/share/pending/{id}`) — Streams staged file bytes to the linked phone with `X-Share-Sha256` verification header and `404` once expired or missing.

## Ping & Find Device

- `POST /v1/ping` (act) — Optional `{"message":"…"}`. Displays a macOS notification, plays a chime, emits `ping` on `/v1/events/mac`, and replies `200 {"ok":true}`.
- `POST /v1/phone/ping` (act) — Emits `ping` on `/v1/events` and invokes `phone.ping` on the linked phone to notify and vibrate it (`200 {"ok":true}` on success, `503` if unlinked).
- `GET /v1/find-mac` (read; alias `GET /v1/find`) — Returns current Find This Mac status: `200 {"ringing":bool,"message":"…"}`.
- `POST /v1/find-mac` (act; alias `POST /v1/find`) — Accepts `{"action":"start"|"stop","message":"…"}`, starts or stops a bounded 30-second Find This Mac alert chime, emits `find` on `/v1/events/mac`, and replies `200 {"ok":true,"ringing":bool}`.
- `POST /v1/phone/ring` (act) — Emits `ring` on `/v1/events` and invokes `phone.ring` (`{"action":"start"|"stop"}`) on the linked phone, returning `200 {"ok":true,"ringing":bool}`.

## Clipboard Sync & Events

- `GET /v1/clipboard/sync` (read) — Returns `200 {"enabled":bool}` (default `false`).
- `POST /v1/clipboard/sync` (act) — Accepts `{"enabled":bool}` and replies `200 {"ok":true,"enabled":bool}`.
- `POST /v1/phone/clipboard` (act) — Accepts `{"text":"…"}`, computes SHA-256 server-side, suppresses echo loops when the hash matches the most recent phone-originated push (`200 {"ok":true,"suppressed":true,"sha256":"…"}`), emits `clipboard` on `/v1/events`, and invokes `phone.clipboard.set` (`200 {"ok":true,"suppressed":false,"sha256":"…"}`).
- `GET /v1/events` (act) — Mac → Phone Server-Sent Events stream delivering `ping`, `ring`, `share`, and `clipboard` events.
- `GET /v1/events/mac` (loopback or Bearer) — Phone → Mac Server-Sent Events stream for Atrium delivering `ping`, `find`, `share.file`, `share.url`, `battery.changed`, and `connectivity.changed` events.
- `POST /v1/phone/events` (act) — Accepts batches of phone continuity events (`{"events":[{"type":"…","payload":{…}}]}`) supporting `battery.changed`, `connectivity.changed`, and `clipboard.changed`.

## Live Phone Telemetry

- `POST /v1/phone/telemetry` (act) — Accepts `{"battery":{"percent":0..100,"charging":bool},"connectivity":{"type":"wifi|cellular|ethernet|vpn|offline|other","name":"…","signal_level":0..4,"metered":bool}}` and fans updates out on `/v1/events/mac`.
- `GET /v1/phone` (read) — Now includes optional `battery` and `connectivity` objects when the linked phone has reported telemetry (cleared on unlink).

# v1.23: a longer, settable form window

A form or link waited 45 seconds on a screen before it moved to the Mac (v1.18), and a `/busy` call
(v1.19) pushed it back by the same 45 seconds. On a real Nest Hub the first 45 seconds ran out
before anyone had walked over to the display.

**The window is now `--form-wait`, 90 seconds by default** (clamped to 10–140 seconds, and never
longer than `--permission-wait`). Remote's settings page in Atrium sets it ("Screen wait for MCP
forms and links"). `POST /v1/claude/questions/busy` now moves the deadline to `--form-wait` from
now, with the same limits as before: never past `--permission-wait` after the question arrived, and
never earlier than it already is. Nothing else changes; `expires_at` still carries each deadline.

# v1.24: KDE Connect Slice 2 Comms

All new endpoints require Bearer auth on non-loopback or non-Tailscale clients; `POST` mutators and Phone Bridge proxies that read private messages, notifications, or contacts are `act`-tier and emit `audit` lines with message/reply bodies redacted.

## Real-time Comms Events (`/v1/phone/events` & `/v1/events/mac`)

- `POST /v1/phone/events` (act) also accepts:
  - `notification.posted`: `{"key","app","package","title","text","when","can_reply":bool,"ongoing":bool,"device_id"?}` — stored in a bounded 100-entry ring buffer and broadcast on `/v1/events/mac`.
  - `notification.removed`: `{"key","device_id"?}` — evicts matching notification keys and broadcasts on `/v1/events/mac`.
  - `telephony.state`: `{"state":"ringing|offhook|idle","number"?:string,"name"?:string,"updated_at"?:string,"device_id"?}` — updates `call_state`, drives opt-in `pausemusic`, and broadcasts on `/v1/events/mac`.
  - `sms.received`: `{"thread_id"?:string,"address":string,"contact_name"?:string,"body":string,"date"?:string,"device_id"?}` — broadcasts incoming SMS alerts on `/v1/events/mac`.
- `GET /v1/phone` (read) — Now also includes optional `call_state` (`{"state","number","name","updated_at"}`) at top level and per connected device (cleared on unlink or `idle`).

## Notifications

- `GET /v1/phone/notifications` (act) — Returns `{notifications:[…], count, source:"buffer"|"live"}`. Uses the buffered ring buffer when populated unless `?refresh=1` is passed, in which case it invokes `notifications.list` on the phone (`?device_id=…` optional).
- `POST /v1/phone/notifications/action` (act) — Body: `{"key":"…","action":"dismiss"|"reply"|"open","text"?:string,"display_id"?:int,"device_id"?:string}` (`text` required for `reply`, 4 KiB max). Dispatches `notifications.dismiss`, `notifications.reply` or `notifications.open` to the phone. `open` opens the notification the way tapping it does, on display `display_id` when given (the hidden screen of the [phone mirror](../docs/phone-mirror.md)).

## Telephony & Contacts

- `POST /v1/phone/call-action` (act) — Body: `{"action":"mute_ringer"|"decline"|"reply_sms"|"dismiss","number"?:string,"text"?:string,"device_id"?:string}`. `dismiss` clears the Mac call banner locally; `mute_ringer`, `decline`, and `reply_sms` dispatch `phone.telephony.action` (with `sms.send` fallback for `reply_sms`).
- `GET /v1/phone/contacts` (act) — Query `?q=…&limit=1..200&offset=0..&device_id=…`. Dispatches `contacts.search` when `q` is non-empty, otherwise `contacts.list`.
- `GET /v1/phone/contacts/vcard` (act) — Query `?device_id=…`. Paginates `contacts.list` (200/page, up to 2000 contacts) and exports an RFC 6350 / vCard 3.0 download (`text/vcard; charset=utf-8`, `Content-Disposition: attachment; filename="vitruvian-phone-contacts.vcf"`).

## SMS Threads & Composer

- `GET /v1/phone/sms/threads` (act) — Query `?limit=1..100&device_id=…`. Dispatches `sms.threads`.
- `GET /v1/phone/sms/messages` (act) — Query `?thread_id=…&limit=1..200&before_ms=…&device_id=…`. Dispatches `sms.thread`.
- `POST /v1/phone/sms/send` (act) — Body: `{"to":"…","text":"…"|"body":"…","device_id"?:string}` (4 KiB max). Dispatches `sms.send` (which remains subject to phone approval or open trust window).

## PauseMusic

- `GET /v1/pausemusic` (read) — Returns `{"enabled":bool,"resume_after_call":bool,"paused_by_call":bool,"paused_players":[…],"last_call_state":"…"}`.
- `POST /v1/pausemusic` (act) — Body: `{"enabled"?:bool,"resume_after_call"?:bool}`. Enables or configures opt-in automatic pausing of active macOS players (`Spotify`, `Music`, `QuickTime Player`) during incoming/active calls and resuming on `idle` only when paused by `pausemusic`.
- Flag/env: `--pause-on-call` / `VITRUVIAN_REMOTE_PAUSE_ON_CALL` enables `pausemusic` at daemon startup (default `false`).

---

# v1.25: KDE Connect Slice 3 Media, Presenter, Power & Telemetry

## Mac Media (`mpriscontrol`)

- `GET /v1/media` (read) — Returns `{"available":bool,"reason":string,"active_player":string,"players":[{"id":string,"name":string,"playing":bool,"title":string,"artist":string,"album":string,"duration_ms":int,"position_ms":int,"can_seek":bool}]}` across running macOS media players (`Spotify`, `Music`, `QuickTime Player`, `VLC`, or `nowplaying-cli` fallback).
- `POST /v1/media/control` (act) — Body: `{"player"?:string,"action":"play"|"pause"|"play_pause"|"next"|"prev"|"stop"|"seek","position_ms"?:int}`. Executes the requested playback/seek action and replies with the refreshed `GET /v1/media` shape.

## Mac Audio & Output Device Selector (`systemvolume`)

- `GET /v1/audio` (read) — Extends `{volume_percent, muted}` with `devices:[{"id":string,"name":string,"uid":string,"is_default":bool,"volume_percent":int|null,"muted":bool|null,"supports_volume":bool}]` via CoreAudio (`system_profiler` fallback).
- `POST /v1/audio` (act) — Body: `{"volume_percent"?:int,"muted"?:bool}` (at least one required). Clamps volume to `0..100`, applies volume and/or mute state, and replies with the refreshed `GET /v1/audio` shape.
- `POST /v1/audio/device` (act) — Body: `{"id":string}` (device ID or CoreAudio UID). Switches the default macOS output device and replies with the refreshed `GET /v1/audio` shape (`404` if unknown).

## Phone Media & Volume (`mprisremote`, `remotesystemvolume`)

- `GET /v1/phone/media` (act) — Query `?device_id=…`. Invokes `phone.media.state` over Phone Bridge.
- `POST /v1/phone/media` (act) — Body: `{"device_id"?:string,"session_id"?:string,"action":"play"|"pause"|"play_pause"|"next"|"prev"|"stop"|"seek","position_ms"?:int}`. Invokes `phone.media.control`.
- `GET /v1/phone/volume` (act) — Query `?device_id=…`. Invokes `phone.volume.get` over Phone Bridge.
- `POST /v1/phone/volume` (act) — Body: `{"device_id"?:string,"stream":"music"|"ring"|"notification"|"alarm"|"voice_call","percent"?:int,"muted"?:bool}`. Invokes `phone.volume.set`.
- `POST /v1/phone/events` (act) also accepts `"media.changed"` and fans updates out on `/v1/events/mac`.

## Presenter Mode & Laser Overlay (`presenter`)

- `POST /v1/presenter` (act) — Body: `{"action":"pointer_move"|"pointer_hide"|"next"|"prev"|"blank"|"start"|"stop","x"?:float,"y"?:float,"dx"?:float,"dy"?:float}`. Updates normalized `[0.0, 1.0]` laser coordinates, emits `presenter` on `/v1/events/mac` for `macmenu`'s click-through overlay, dispatches slide keys (`Right`/`Left`/`B`/`F5`/`Esc`), and replies `200 {"ok":true,"action":string,"active":bool,"pointer_visible":bool,"x":float,"y":float}`.

## Keep Mac Awake (`screensaver-inhibit`)

- `GET /v1/inhibit` (read) — Returns `{"active":bool,"reasons":[string],"expires_at":string|null}`.
- `POST /v1/inhibit` (act) — Body: `{"enabled":bool,"reason"?:string,"ttl_seconds"?:int}` (`ttl_seconds` default `3600`, max `28800` = 8 h). Manages a supervised `caffeinate -d -i -w <pid>` assertion with automatic cleanup on disable, TTL expiry, or daemon exit, and emits `inhibit.changed` on `/v1/events/mac`.

## Device Lock & Per-Device Telemetry (`lockdevice`, `battery`, `connectivity-report`)

- `POST /v1/power` (act) — `action` accepts `"sleep"`, `"display_sleep"`, `"lock"` (`CGSession -suspend` with `pmset displaysleepnow` fallback), and `"restart"`.
- `POST /v1/phone/lock` (act) — Body: `{"device_id"?:string}`. Invokes `phone.lock` over Phone Bridge.
- `GET /v1/phone` (read) — Each entry in `devices[]` now also includes optional `battery`, `connectivity`, and `call_state` alongside the top-level primary device fields.

---

# v1.26: KDE Connect Slice 4 (Input Fallback, Commands, SAF Phone Files, Opt-in KDE Connect LAN)

## Tailscale / LAN Input Fallback & Remote Keyboard (`mousepad`, `remotecontrol`, `remotekeyboard`)

- `POST /v1/input/pointer` (act) — Body: `{"dx"?:float,"dy"?:float,"scroll_dx"?:float,"scroll_dy"?:float,"button"?:"left"|"right"|"middle","action"?:"down"|"up"|"click"|"double_click"}`. Injects Quartz `CGEvent` pointer movement, scroll wheel, or button events. Returns `503` with `{"available":false,"reason":"...System Settings → Privacy & Security → Accessibility..."}` if macOS Accessibility permission is not granted.
- `POST /v1/input/text` (act) — Body: `{"text":string}` (1..=4096 bytes UTF-8). Injects Unicode string via `CGEventKeyboardSetUnicodeString` (`503` if Accessibility permission is not granted).
- `POST /v1/input/key` (act) — Body: `{"key":string,"modifiers"?:["cmd"|"ctrl"|"alt"|"shift"]}`. Maps named key + modifiers to `CGEvent` virtual keycodes (`503` if Accessibility permission is not granted).

## Allow-Listed Commands (`runcommand`, `remotecommands`)

- `GET /v1/commands` (read) — Returns `{"commands":[{"id":string,"name":string,"description":string,"kind":string}],"allowlist_only":bool,"config_path":string}` loaded from `~/.config/vitruvian-remote-agent/commands.json`. When `allowlist_only` is `true`, `/v1/exec` refuses commands not present in `commands.json` (`403`).
- `POST /v1/commands/run` (act) — Body: `{"id":string}`. Looks up `id` strictly in `commands.json` (`404` if unknown) and runs it via the agent's exec machinery; never accepts arbitrary shell strings.
- `GET /v1/phone/commands` (act) — Query `?device_id=…`. Invokes `phone.commands.list` over Phone Bridge to discover allow-listed phone shortcuts.
- `POST /v1/phone/commands/run` (act) — Body: `{"device_id"?:string,"id":string,"params"?:object}`. Invokes `phone.command.run` over Phone Bridge.
- `POST /v1/phone/keyboard` (act) — Body: `{"device_id"?:string,"text"?:string,"key"?:"enter"|"backspace"|"forward_delete"|"tab"|"space"|"escape"|"up"|"down"|"left"|"right"|"home"|"end","clear"?:bool}` (`text` ≤ 4096 UTF-8 bytes; aliases `"return"`, `"del"`, `"delete"`, `"esc"` normalized). Invokes `phone.keyboard.input` over Phone Bridge (`503` if phone disconnected).
- `POST /v1/phone/pointer` (act) — Body: `{"device_id"?:string,"action"?:"tap"|"long_press"|"swipe"|"key","x"?:int,"y"?:int,"long_press"?:bool,"x1"?:int,"y1"?:int,"x2"?:int,"y2"?:int,"ms"?:int,"key"?:"back"|"home"|"recents"|"notifications"|"quick_settings"|"lock"}`. Dispatches `screen.tap`, `screen.long_press`, `screen.swipe`, or `screen.key` over Phone Bridge (`503` if phone disconnected).

## SAF-Scoped Phone File Browser (`sftp`-equivalent)

All routes below require Bearer auth and canonicalize `root_id` and `path` against `..` / traversal escapes:

- `GET /v1/phone/files/roots` (act) — Query `?device_id=…`. Invokes `files.roots` to list SAF `ACTION_OPEN_DOCUMENT_TREE` roots granted on the phone.
- `GET /v1/phone/files/list` (act) — Query `?device_id=…&root_id=…&path=…`. Invokes `files.list`.
- `GET /v1/phone/files/download` (act) — Query `?device_id=…&root_id=…&path=…`. Stats (`files.stat`) and streams file bytes (`≤ 256 MiB`) via chunked `files.read` (`≤ 1 MiB` per chunk).
- `POST /v1/phone/files/upload` (act) — Query `?device_id=…&root_id=…&path=…`. Streams raw request body (`≤ 256 MiB`, `413` if larger) to the phone via chunked `files.write`, returning `201 {"ok":true,"root_id":string,"path":string,"bytes":int,"sha256":string}`.
- `DELETE /v1/phone/files` (act) — Query `?device_id=…&root_id=…&path=…`. Invokes `files.delete` (`outbound` tier on the phone, requiring user approval unless the trust window is open).

## Opt-in KDE Connect LAN Interop (`packages/kdeconnect-protocol`)

Disabled by default; enabled only with `VITRUVIAN_REMOTE_KDECONNECT_LAN=1` or `--kdeconnect-lan`:

- `GET /v1/kdeconnect/peers` (act) — Returns `{"enabled":false,"reason":"opt-in with VITRUVIAN_REMOTE_KDECONNECT_LAN=1","peers":[]}` when disabled, or `{"enabled":true,"local_device_id":string,"local_device_name":string,"tcp_port":int,"peers":[{"device_id":string,"name":string,"type":string,"address":string,"tcp_port":int,"state":"unpaired"|"requested_by_us"|"requested_by_peer"|"paired","verification_key":string,"trusted":bool,"battery_percent"?:int,"battery_charging"?:bool}]}` when enabled.
- `POST /v1/kdeconnect/pair` (act) — Body: `{"device_id":string,"action":"request"|"accept"|"reject"|"unpair"}`. Advances the explicit-confirmation `PairingSession` with 8-chunk SHA-256 verification key (`A1:B2:...`) and persistent ECDSA P-256 certificate pinning (`503` when disabled).

---

# v1.27: a switch for each kind of push

One switch muted every push or none, so a person who wanted Claude's questions on the phone also got
a push every time any session finished a turn and every time any pull request's checks changed:
with several agents running, about one a minute. Each kind now has its own switch.

| Kind | What it sends | On unless chosen |
| --- | --- | --- |
| `questions` | Claude questions (permission, choice, plan, MCP form or link, v1.13+) and a screen asking to pair (v1.20) | yes |
| `waiting` | "Claude Code may be waiting": a tool call with no result for 90 s | no |
| `turns` | "Claude Code finished a turn" | no |
| `prs` | "PR #N checks green" / "checks failed" | no |
| `antigravity` | "Antigravity finished": a run started from the phone ended | no |
| `mac` | "Agent online" when the helper starts, "File received from phone" | no |

The test push and a KDE Connect ping are never switched off: a person sends those on purpose.

Only what waits for an answer is on by default. That is a change on upgrade: a helper that sent
turn and PR pushes before v1.27 stops sending them until someone switches them back on. The master
switch (`enabled`, v1.3) is unchanged and still mutes everything.

`GET /healthz` → `notify` gains `kinds`, an object of kind to true or false in the order above:
`"notify":{"configured":true,"enabled":true,"topic":"t","kinds":{"questions":true,"waiting":false,"turns":false,"prs":false,"antigravity":false,"mac":false}}`.
An older helper sends no `kinds`; a client then shows the master switch alone.

`POST /v1/notify/settings` (act) takes `{"enabled": bool}`, `{"kinds": {"turns": true}}`, or both.
`kinds` is partial: only the kinds it names change. The reply gains the same `kinds` object. `400`
for a body with neither, an unknown kind (the error lists the known ones), a value that is not
true or false, or `kinds` that is not an object; a refused body changes nothing.

The switches are saved to `notify-kinds` in the config dir (a JSON object naming every kind,
`0600`) and read when the helper starts. The Mac app writes that file and restarts the helper, as
it does for `notify-enabled`. A missing or unreadable file, or a kind it does not name, takes the
default above.

---

# v1.28: Native macOS Media, Album Artwork, Low-Battery Alerts, and Per-App Auto-Rules

## Zero-Dependency macOS Now Playing & Album Artwork (`mpriscontrol`, `mprisremote`)

- `GET /v1/media` (read) — Queries native macOS adapters without requiring `nowplaying-cli` to be installed:
  - Dynamic `MediaRemote.framework` lookup (`dlopen("/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote")`, guarded cleanly so restricted macOS 15+/27+ systems fall back without crashing),
  - Multi-app AppleScript/JXA adapters for **Spotify**, **Apple Music**, **QuickTime Player**, **VLC**, **IINA**, and browser media tabs (**Chrome**, **Safari**, **Arc**, **Brave**), plus `nowplaying-cli` when installed.
  - Each entry in `players[]` may include optional bounded `artwork_base64` (`<= 128 KiB`, downscaled to `<= 192 px`) and `artwork_mime` (`"image/png"` or `"image/jpeg"`).
- `POST /v1/media/control` (act) — `player` now accepts `"spotify"`, `"music"`, `"chrome"`, `"safari"`, `"arc"`, `"brave"`, `"iina"`, `"quicktime"`, `"vlc"`, `"mediaremote"`, or `"nowplaying"`.
- `GET /v1/phone/media` (act) — Phone sessions in `sessions[]` may include optional bounded `artwork_base64` (`<= 128 KiB`, downscaled to `<= 192 px`, raw JPEG `<= 96 KiB`) and `artwork_mime` (`"image/png"` or `"image/jpeg"`) extracted from `MediaMetadata`.

## Low-Phone-Battery Mac Alerts

- `GET /v1/alerts/battery` (read) — Returns `{"enabled":bool,"threshold_percent":int,"triggered":bool,"last_alerted_percent":int|null,"last_alerted_at":string|null}`. Defaults to `{"enabled":true,"threshold_percent":15}`, persisted in `~/.config/vitruvian-remote-agent/battery-alert.json` (`0600`).
- `POST /v1/alerts/battery` (act) — Body: `{"enabled"?:bool,"threshold_percent"?:int}` (`threshold_percent` clamped to `5..50`).
- When a connected phone's battery drops `<= threshold_percent` while `charging == false` (via `/v1/phone/events` `battery.changed` or `/v1/phone/telemetry`), `macagent` emits one `battery.low` SSE event on `/v1/events/mac` and triggers one macOS notification per discharge cycle (`>= 5%` hysteresis or reset on `charging == true`).

## Per-App Auto-Rules & Call Mute

- `GET /v1/rules` (read) — Returns `{"call_mute_mac":bool,"muted_by_call":bool,"muted_by_rule":bool,"active_holds":int,"rules":[{"package":string,"mirror":bool,"pause_mac_media":bool,"mute_mac":bool}]}` persisted in `~/.config/vitruvian-remote-agent/rules.json` (`0600`).
- `POST /v1/rules` (act) — Body accepts any of `call_mute_mac` (`bool`), `rules` (array replacing all rules, max `64`, package `<= 128` chars), `rule` (single rule object to upsert), or `delete_package` (`string`).
- On `notification.posted`, matching rules suppress mirroring when `mirror == false` and optionally pause Mac media (`pause_mac_media`) or mute Mac audio (`mute_mac`), restoring state cleanly on `notification.removed` when no active hold or call remains. On `telephony.state`, `call_mute_mac` mutes Mac audio on `ringing`/`offhook` and restores unmuted state on `idle` only if muted by the call.

---

# v1.29: Image Clipboard Sync, Faster Finder/Clipboard Share, and MMS Inline Photos & Group/Media Replies

## Image & Screenshot Clipboard Sync (`clipboard`)

- `GET /v1/clipboard/image` (act) — Reads PNG, JPEG, or TIFF (converted to PNG) image data from `NSPasteboard.general` (ignoring `ConcealedType`, `TransientType`, `AutoGeneratedType`, and `.fileURL`). Returns `200 {"mime":"image/png"|"image/jpeg","base64":"…","sha256":"…","bytes":int}` when an image (`<= 10 MiB`) is present, or `204 No Content` when empty.
- `POST /v1/clipboard/image` (act) — Body: `{"mime"?:"image/png"|"image/jpeg","base64":"…","sha256"?:"…"}` (decoded image `<= 10 MiB`, validated against PNG/JPEG magic bytes). Writes the image to `NSPasteboard.general`, records the phone clipboard SHA-256 for echo-loop suppression, and broadcasts `clipboard.image` (`{mime, sha256, bytes}`) on `/v1/events/mac`.
- `POST /v1/phone/clipboard/image` (act) — Body: `{"mime"?:"image/png"|"image/jpeg","base64":"…","sha256"?:"…"}` (`<= 10 MiB`). Suppresses phone-originated echoes by SHA-256, emits `clipboard.image` on `/v1/events`, and invokes `phone.clipboard.set_image` over Phone Bridge.

## Faster Mac-to-Phone File Sharing (`share`)

- Atrium extension command `shareFinderSelection` ("Send Finder selection or copied file to paired phone") and the `remote` panel's **Send Finder / Copied File** button read the active Finder selection or `NSPasteboard` `.fileURL` entries and stream them straight through `POST /v1/phone/share` (`kind: "file"`).

## MMS Inline Photos & Group/Media Replies (`sms`)

- `GET /v1/phone/sms/attachment?part_id=<id>` (act; `&raw=1` optional) — Dispatches `sms.attachment` on the linked phone to read an MMS image part (`image/png`, `image/jpeg`, `image/gif`, `image/webp`, `<= 5 MiB` base64), returning `200 {"part_id":string,"mime":string,"bytes":int,"base64":string}` (or raw image bytes with `Content-Type` when `raw=1`).
- `POST /v1/phone/sms/send` (act) — Extended with optional `"addresses": [string]` (multi-recipient group messaging, up to 20 addresses) and optional `"media_base64"` + `"media_mime"` (`<= 5 MiB` base64 PNG/JPEG/GIF/WebP). Forwards all fields to `sms.send` (message body and media remain redacted from logs).

---

# v1.30: Outbound KDE Connect LAN Bridging, Extended LAN Packets, and Android Remote Keyboard IME

## Outbound KDE Connect LAN Bridging (`VITRUVIAN_REMOTE_KDECONNECT_LAN=1` / `--kdeconnect-lan`)

All outbound KDE Connect LAN endpoints require `act`-tier Bearer auth (plus LAN Bearer auth when `--lan` is active), stay strictly gated behind `VITRUVIAN_REMOTE_KDECONNECT_LAN=1` / `--kdeconnect-lan` (`503` when disabled), and refuse unknown (`404`) or unpaired (`403`) peers using `PeerTrustPolicy::PinnedOnly`:

- `POST /v1/kdeconnect/share` (act) — Accepts either JSON `{"device_id":string,"url":string}` (`http://`/`https://`, `<= 2 KiB`) OR a raw binary body (`<= 256 MiB`, `413` above) with `X-Device-Id` and `X-File-Name` (validated/sanitized basename via `sanitize_filename`, rejecting traversal/separators with `400`). Dispatches a TLS-pinned `kdeconnect.share.request` packet and streams the file payload over `send_payload_tls` (`packages/kdeconnect-protocol`) to the paired peer.
- `POST /v1/kdeconnect/action` (act) — Body: `{"device_id":string,"action":"ping"|"ring"|"clipboard"|"mpris"|"command"|"volume", ...}` dispatching typed KDE Connect packets over pinned TLS:
  - `"ping"`: optional `"message"` (`<= 200` chars) -> `kdeconnect.ping`
  - `"ring"`: Find My Phone alert -> `kdeconnect.findmyphone.request`
  - `"clipboard"`: optional `"content"`/`"text"` (`<= 64 KiB`, falling back to `pbpaste` when omitted) -> `kdeconnect.clipboard`. Non-suppressed `POST /v1/phone/clipboard` updates also fan out best-effort to paired LAN peers when enabled.
  - `"mpris"`: `"mpris_action"` (`play`/`pause`/`play_pause`/`next`/`prev`/`stop`), `"player"`, `"seek"`, `"set_position"`, `"set_volume"`, `"request_player_list"`, `"request_now_playing"`, `"request_volume"` -> `kdeconnect.mpris.request`
  - `"command"`: `"key"` or `"request_command_list": true` -> `kdeconnect.runcommand.request`
  - `"volume"`: `"request_sinks"`, `"name"`, `"volume"` (`0..100`), `"muted"`, `"enabled"` -> `kdeconnect.systemvolume.request`

## Extended Inbound KDE Connect LAN Packets

- `GET /v1/kdeconnect/peers` (act) — Peer records now include optional `"connectivity_type"`, `"connectivity_signal"`, `"volume_percent"`, and `"volume_muted"` fields when reported by the paired peer.
- Inbound `kdeconnect.connectivity_report` updates peer signal telemetry and emits `connectivity.changed` on `/v1/events/mac`.
- Inbound `kdeconnect.telephony` updates `CommsState` / `pausemusic` call state and emits `telephony.state` on `/v1/events/mac`.
- Inbound `kdeconnect.findmyphone.request` triggers the bounded 30-second Find This Mac alert chime (`start_find_mac`).
- Inbound `kdeconnect.systemvolume.request` reads or updates macOS audio volume/mute/output device via `MediaAndAudioState` and replies with `kdeconnect.systemvolume` (`sinkList`).

## Opt-in Android Remote Keyboard IME (`remotekeyboard`)

- `phone.keyboard.input` (`act` tier on Phone Bridge) accepts `{"text"?:string,"key"?:"enter"|"backspace"|"forward_delete"|"tab"|"space"|"escape"|"up"|"down"|"left"|"right"|"home"|"end","clear"?:bool}` and commits text/key events directly via `RemoteKeyboardService` (`currentInputConnection`) when enabled & selected, falling back cleanly to `BridgeAccessibilityService` (`ACTION_SET_TEXT`) and then `ClipboardManager` paste fallback.

---

# v1.31: the agent's own macOS permissions, for the menu app

`GET /v1/permissions` (this Mac only) — the privacy permissions macOS has given the agent process, so the Vitruvian Remote menu app can show them in its **Permissions…** window. A menu app can't read another process's permissions, so the agent reads its own. Nothing here makes macOS ask.

- **Who may ask:** loopback callers only, with no token. Any other caller gets `403` (checked before the method, so a LAN or tailnet caller learns nothing, paired or not), and so does a request whose `Host` header names anything but this Mac (a web page that rebinds its name to `127.0.0.1` still sends that name). `GET`/`HEAD` only; anything else is `405`.
- **Response** (`200`, `Cache-Control: no-store`), the JSON the `MacPermissions` package's `HelperPermissionReport` decodes:

  ```json
  {"services":[
     {"service":"full_disk_access","status":"denied"},
     {"service":"screen_recording","status":"granted"},
     {"service":"accessibility","status":"not_determined"},
     {"service":"automation","status":"unknown"},
     {"service":"local_network","status":"unknown"}],
   "responsible_path":"/Users/me/Library/Application Support/com.vitruviansoftware.remote/Agent/Vitruvian Remote Agent.app/Contents/MacOS/vitruvian-remote-agent"}
  ```

- `status` is `granted`, `denied`, `not_determined` or `unknown` ("can't be checked from here"), the Swift package's names for the shared `//packages/macos-permissions/rust` crate's `allowed`, `not_allowed`, `not_asked` and `unknown`. The checks, all through that crate: `full_disk_access`, `screen_recording` and `accessibility` through `TCCAccessPreflight` (for the last two, when TCC gives no answer, `CGPreflightScreenCaptureAccess` and `AXIsProcessTrusted` stand in: a yes is `granted`, a no is `unknown`, since they can't tell "off" from "never asked"); `automation` of System Events through `AEDeterminePermissionToAutomateTarget` with asking off (`unknown` while System Events isn't running); `local_network` is always `unknown` (no API reads it without making macOS ask). Off macOS every status is `unknown`.
- `responsible_path` is the executable of the process macOS holds responsible for the agent, the app whose name System Settings shows: the agent's own app under launchd, the menu app (or Atrium) when the agent runs as its child. Left out when it can't be found.

---

# v1.32: the card names the app that asks

`POST /v1/claude/permission/ask` and `POST /v1/claude/questions/ask` take an optional `asker` in the
permission body: the name of the app asking, for apps other than Claude Code that hold the hook
token (Vitruvian Desktop Relay sends `"asker":"Vitruvian Desktop Relay"`). Claude Code's hook
sends none.

- **Title.** The card and the ntfy push say `<asker> wants to: <tool>` instead of
  `Claude wants to: <tool>`.
- **Only a short plain name counts:** at most 40 characters, letters and digits, single spaces and
  `-._()`, trimmed. Anything else (missing, not a string, too long, control or direction-changing
  characters, a colon, non-ASCII) reads as `Claude`, so a Claude Code card looks as it did.
- **Project line.** Left out of the card, the push and the questions list when it only repeats
  the asker's name (Desktop Relay sends `cwd` `/Vitruvian Desktop Relay` so that an older helper,
  which shows no asker, still says where the question came from).
- **No deny note** on a card whose asker isn't Claude: only Claude reads the note, so the field and
  its `/note` binding are left out. Approve and Deny are unchanged.
- `GET /v1/claude/permissions` entries gain `asker`.
- An older helper ignores `asker` and shows `Claude wants to: <tool>`, as before.

---

# v1.33: `/v1/metrics` sends its documented fields again

The Rust port of the agent (October 2026) renamed or dropped fields the phone reads, and the phone
showed 100% memory pressure, load 0.00 and "no battery" on every MacBook. The reply now carries the
v1.0 / v1.5.1 fields again, alongside the port's own names, which stay for anything that learned
them:

- `cpu.load_1` / `load_5` / `load_15` and `cpu.system_percent` (also `load_avg_*`, `sys_percent`).
- `memory.free_percent`: the kernel's own figure (`kern.memorystatus_level`). `memory.swap_used_bytes`
  is now read (`vm.swapusage`, no root needed); it was always 0.
- `battery.charging`, `on_ac`, `draw_watts`, `system_watts`, `voltage_mv`, `amperage_ma`,
  `cycle_count`, `minutes_remaining`. The battery is read from `ioreg -r -c AppleSmartBattery`,
  which the agent always ran but parsed as `pmset` output, so `present` was always false.
- `disk.available_bytes` (also `avail_bytes`).
- `thermal.throttled` and `thermal.cpu_speed_limit_percent` (100 when no limit is in effect).
  `pressure` now follows the tighter of `CPU_Scheduler_Limit` and `CPU_Speed_Limit`.
- `hostname` (it was empty) and `unavailable`, the figures that need root, with the reason.

`macagent:golden_metrics` is a reply built by the agent's own parsers; the phone's
`MetricsContractTest` reads it, so a renamed field fails a test instead of a screen.
