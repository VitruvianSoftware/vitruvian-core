---
status: completed
date: 2026-11-09
---

# Relay P0: the four spikes

Spec: [2026-11-07-vitruvian-relay-design.md](../specs/2026-11-07-vitruvian-relay-design.md) §10.
Each spike ends in a written yes or no with evidence. This file is the record.

| Spike | Question | Status |
|---|---|---|
| A | Can ChatGPT, Claude and Gemini add an OAuth-protected MCP on our domain, with Zitadel sign-in? | **Claude: yes, live** (2026-11-11, claude.ai). **Gemini: yes, live** (2026-11-15, gemini.google.com; needs a client secret). ChatGPT: yes on paper for one user, needs open registration for many; not tried live |
| B | Does Zitadel's device flow work from a command-line app? | **Yes** (2026-11-11), with `vitruvian-relay-spike-client login` |
| C | Does a WebSocket through the Cloudflare Tunnel stay up for 24 hours? | **No for one connection, yes for the service** (2026-11-12). 10 drops in 24 hours, connected 99.3% of the time; reconnecting is mandatory |
| D | Can a connector drive unmodified `desktop-commander` over stdio (its standard input and output)? | **Yes** (2026-11-12), version 0.3.1 run through Bazel. The connector must kill the whole process group (needed, not yet tested), turn telemetry off and redirect its feature-flag fetch |

## Live results (2026-11-11 to 2026-11-15)

### A (Claude): yes

- Added in claude.ai as a custom connector: URL `https://relay-spike.ipv1337.dev/mcp`,
  client id `398912442404439866`. Claude read the server's metadata and picked
  "Sign in now" and "Use your own OAuth client" by itself.
- Sign-in went through Zitadel and back to Claude. Both tools ran from a chat:
  `whoami` returned `subject 378818267051722263 via client 398912442404439866`,
  `echo` returned its input.
- The server log shows every request (initialize, tools/list, tools/call)
  carrying that subject and client id, so each call was a verified token.
- Claude also sends `server/discover`, which the spike doesn't implement. Claude
  carried on without it; the relay should answer it.
- Not yet tried: the Claude phone app.

### A (Gemini): yes (live run, 2026-11-15)

- Added in the Gemini web app as a custom connector (Settings → Connectors →
  + Custom): URL `https://relay-spike.ipv1337.dev/mcp`, client id
  `399781767172589504`, plus a client secret.
- Unlike Claude, Gemini's form asks for a client **secret**: a password the app
  proves itself with when it swaps the sign-in code for a token. So `relay-gemini`
  is the one client that has a secret (`client_secret_post`, #4776; callback
  checks #4853). Its callback address is unique to the Google user,
  `https://oauth-redirect.googleusercontent.com/r/user_bound_custom-mcp-{id}`, and
  the form shows it ("Copy redirect URI") before the client exists.
- The form asks for nothing else, no sign-in or token address, so Gemini must
  have read them from the server's published sign-in details (its
  protected-resource metadata). That fetch isn't logged, so this is inferred from
  the form, not seen.
- The spike only accepts clients on its list, so the client id was added there
  first (#4913).
- Sign-in went through Zitadel and back to Gemini. The server log shows
  client `399781767172589504`, as subject 378818267051722263, starting sessions
  from 15:56 PST, listing the tools, and making one tools/call at 16:03 PST.
  The log holds no request bodies; the reply, `hello from Gemini`, is what James
  saw in Gemini.
- Gemini read the tool list correctly: asked for free disk space, it said the
  spike only offers echo and whoami, and called nothing.
- Creating the client needed CI to reach Zitadel over Headscale (#4857), because
  the homelab had moved off commercial Tailscale. The sign-in itself should go from
  Gemini to Zitadel's and the spike's public addresses, not through that tunnel
  (inferred from how they are exposed, not traced).
- Not yet tried: the Gemini phone app.

### B: yes

- `bazel run //apps/suites/vitruvian-relay/spike:vitruvian-relay-spike-client -- login`
  (run at the time under its old name and path, since renamed in #4631) asked
  Zitadel for a device code with the relay project's audience scope, James
  approved it in the browser, and a token came back 97 seconds later, with a
  refresh token.
- The access token is a JWT: `sub` 378818267051722263, `client_id`
  398912442404505402 (the connector), and the relay project
  398912441632687930 in `aud`. **`azp` is absent**; Zitadel puts the issuing
  client in `client_id`. The verifier pins `client_id`, so this passes.
- `aud` also lists the Claude client id (398912442404439866), though the
  connector asked for nothing of Claude's. This repeats the earlier finding:
  audience is not proof of which app a token is for. Pin the client id.
- The access token lives 12 hours.
- One snag: James had to sign in twice. The likely reason, not confirmed, is
  that the device-approval page uses Zitadel's older login screen, which
  doesn't share the session of the newer one Claude's sign-in used. Worth
  fixing before real users see it.

### C: no for one connection, yes with reconnects

`relay-spike-client hold --hours 24` (renamed in #4631; now
`bazel run //apps/suites/vitruvian-relay/spike:vitruvian-relay-spike-client -- hold`) ran
from 2026-11-11 18:15 to 2026-11-12 18:15 PST from James's MacBook, over home
Wi-Fi, to `wss://relay-spike.ipv1337.dev/connect`. It sent a probe every 30 s
and reconnected with backoff.

| | |
|---|---|
| Time connected | 85,836 of 86,400 s (**99.3%**) |
| Connections | 11 (**10 drops**) |
| Longest single connection | 45,836 s (12.7 h) |
| Probe round trip | p50 62 ms, p95 152 ms, max 462 ms (2,814 probes) |
| Longest gap | 352 s |

The 10 drops had two causes, and one refresh failed alongside a drop:

- **8 resets from the network**, between 06:59 and 15:06 PST, after 5 minutes to
  12.7 hours. They were TCP resets or closes without a WebSocket close frame.
  Each time, the client was back in about 1 s. Which hop reset them (home
  network, Cloudflare's edge, or `cloudflared`) is **not established**: nothing
  on the server side was logged for these.
- **2 server outages, 17:36 and 17:59 PST.** The client heard nothing for 90 s,
  then Cloudflare answered 503 or 504 for up to 6 minutes. The relay-spike pod
  was running on the node `james-mbp16`, a laptop, which went `NotReady` twice
  in that window. The pod was then evicted and rescheduled on `nuc9i9` (cluster
  events, 18:04 PST). These are the gaps of 3 to 6 minutes.
- **1 token refresh failed** on a reset (06:59 PST, same moment as a drop) and
  succeeded on the next try a second later.

What this means for the relay:

- **The connector must reconnect by itself, quietly and quickly.** A drop every
  few hours is normal, and the backoff used here was enough: 1 s, doubling,
  capped at 60 s, no jitter (`backoff_secs` in the spike's `client.rs`).
- Calls in flight when a connection drops are lost, so the relay has to fail
  them cleanly and Claude has to be able to retry them.
- **Production relay pods must not run on laptop nodes.** Pin them to always-on
  nodes. This plan first suggested more than one replica too; the spec overrides
  that (§8, §11 question 13), because a call must reach the copy holding the
  device's connection.
- The test client and the laptop node may be the same machine. Repeating the
  test from an always-on host would tell home-network resets apart from
  Cloudflare ones. That isn't needed for P0: the design has to reconnect either
  way.

## Evidence so far (2026-11-09)

### Our Zitadel, from its public discovery document

Read from `https://auth.ipv1337.dev/.well-known/openid-configuration`, a public,
read-only request:

- `device_authorization_endpoint` is present, and `grant_types_supported`
  includes `urn:ietf:params:oauth:grant-type:device_code`. **Spike B's endpoint
  exists.**
- `code_challenge_methods_supported` is `["S256"]`, which both AI apps require.
- `token_endpoint_auth_methods_supported` includes `none`, so public clients work.
- There is **no `registration_endpoint`**: dynamic client registration is off.
- There is no `client_id_metadata_document_supported`, so Client ID Metadata
  Documents aren't offered.
- There is no `authorization_response_iss_parameter_supported` (RFC 9207).
- `/.well-known/oauth-authorization-server` returns 404. Only OIDC discovery is
  served.

### Claude (official docs, claude.com)

- Custom connectors work on Free, Pro, Max, Ultra, Team and Enterprise. Free
  allows one.
- Three ways to register a client: Claude's published identity (needs CIMD on the
  server), automatic registration (needs DCR), or our own client.
- **Our own client works with our Zitadel as it is today.** Its callback for
  claude.ai, desktop and mobile is `https://claude.ai/api/mcp/auth_callback`.
- What the resource server must do: answer `401` with a `WWW-Authenticate` header
  pointing at protected-resource metadata, make `resource` match the MCP URL
  exactly, and list our issuer first. The hosted Slack MCP already does this.

### ChatGPT (official docs, developers.openai.com)

- It supports CIMD (preferred), DCR and predefined clients. PKCE with S256 is
  required.
- **The callback depends on the server.** With RFC 9207 it is the fixed
  `https://chatgpt.com/connector_platform_oauth_redirect`. Without it, which is
  our case, it is `https://chatgpt.com/connector/oauth/{callback_id}`, unique per
  connector.
- So one pre-registered client should work for a single connector, but not for
  a product with many users. (Spike A never ran ChatGPT live, so the single
  connector case is from the docs, not tested.) The product needs DCR.
- **Not confirmed:** which plans can add a custom MCP server. Third-party sources
  say Business, Enterprise and Edu. The official pages read here don't say.

### Zitadel dynamic client registration (zitadel.com docs)

- It exists and is off by default. It is turned on per instance in the security
  settings.
- For MCP clients it has to be **open**, meaning no authentication to register.
  On our shared instance that means anyone could create clients. Whether to do
  that is now spec §11 question 8.
- The docs don't say which version first shipped it, so whether our running
  Zitadel has it is unknown. Enabling it would show.

### Desktop Commander, read from its source (spike D)

These came from reading code at `d05721a`, not from running it:

- Its config lives at a fixed path, `~/.claude-server-commander/config.json`, with
  no override. A connector therefore shares settings with any Desktop Commander
  the user already runs for Claude Desktop. Changing `HOME` for the child would
  also change `~` for every command the user runs through it, so that's not a fix.
- **Telemetry is on by default.** The connector has to ask at setup and set it.
- It logs every tool call, with arguments, to `claude_tool_call.log` in that
  folder.
- It needs Node 22.12 or newer. The latest published version, when checked for
  the spike (2026-11-12), was 0.3.1
  (`sha512-cx7KTscLF951adHmDLVCDIVTqJ/Bg1LtdRILZoo5wa/UMeyOfMAuOJOEBulNMKBKb5Xd3nHDQnB9aXroN9Fw5A==`).

### D: yes (live run, 2026-11-12)

Unmodified `@wonderwhy-er/desktop-commander` 0.3.1, pinned by checksum (the one
above) and built by rules_js on macOS with Node 22.21.1. A Python driver ran it
over stdio with `HOME` set to a throwaway folder. It ran four times. Start-up,
stdout, polling and shutdown came out the same each time. The crash result is
from the last run, after the driver was fixed to kill Node itself rather than
Bazel's launcher.

- **Start-up:** the first `initialize` answer came 340–550 ms after spawn
  (cold), 250–360 ms on a restart. It reports protocol `2025-06-18`, has 25
  tools, and declares the capabilities `logging`, `prompts`, `resources` and
  `tools`.
- **stdout is clean.** Every line was a JSON-RPC 2.0 message: no stray output
  in four runs, and nothing on stderr. Its own logs go out as
  `notifications/message` (about a dozen at start-up, more during calls). The
  connector should forward or drop those, not treat them as replies.
- **Command output is polled, not pushed.** `start_process` waits up to
  `timeout_ms`, then returns the output so far and a PID. After that, the client
  calls `read_process_output` each time it wants more. Each call returned only
  the new lines, about one second apart, and the last one gave the exit code. The
  relay needs no streaming of its own for this: it forwards each call.
- **Shutdown:** closing stdin makes it exit cleanly (code 0) within 40 ms.
- **Crash:** when the Node process was killed mid-call, stdout closed within
  5 ms and the pending call got no answer. **The command it had started
  (`sleep 30`) kept running.** Commands are its children, so the connector must
  start it in its own process group and kill the group, not just the PID. (The
  group kill itself was not tested here.)
- **Wrapper trap (Bazel only):** `bazel run`'s launcher is a shell script with
  Node underneath. Killing only the launcher left Node running with stdout open,
  so no EOF arrived. A connector that starts it through a wrapper must kill the
  group for the same reason.
- **Telemetry (from reading the source, not observed in the run):**
  `DESKTOP_COMMANDER_DISABLE_TELEMETRY=1` stops every event before one is built
  (`utils/capture.js`). The connector should set it, not
  rely on the shared config file.
- **It phones home for feature flags even with telemetry off** (from the
  source, not observed in the run). At start-up and
  every 30 minutes it fetches `https://desktopcommander.app/flags/v2/production.json`
  and caches it in `feature-flags.json`. The only way to change this is to
  redirect it with `DC_FLAG_URL`. The connector should point that at a local
  file or an address that refuses the connection.
- **Its install script reports the install** (read in its `package.json`: `postinstall` runs
  `track-installation.js`, which uses HTTPS). rules_js ran no install scripts:
  the build had only extract and symlink actions.
- **Files it wrote** under `~/.claude-server-commander/`: `config.json`,
  `feature-flags.json`, `tool-history.jsonl` and `claude_tool_call.log`. Per its
  source, the log records every call with its full arguments; the run showed the
  file, not a check of its contents. `HOME` controls where these go.

Not committed: pinning it changed how some unrelated Backstage webpack packages
resolve in `pnpm-lock.yaml`. That's too much reach for a spike, so the run was
made from a local branch. To repeat it:
1. Add a workspace package with `"@wonderwhy-er/desktop-commander": "0.3.1"`.
2. Run `bazel run //tools/pnpm:lock`.
3. Add a BUILD file with `npm_link_all_packages` and the package's
   `desktop_commander_binary`.

### D: re-validated for 0.3.4 (2026-12-01)

The pin moved from 0.3.1 to 0.3.4 (`sha512-ie3aLGLqOJhMIsBMvWnB9PG88gXzNkcSCaDdnMTqKgNhsGxUFwdCw/A/Ktpguys7RbXjUQ+6O2bdu5dP+/kQbA==`,
the registry's `dist.integrity`, same as the lock). Source read from the 0.3.1, 0.3.2, 0.3.3 and 0.3.4
tarballs (paths below are in the 0.3.4 package), then the real 0.3.4 run over stdio with Node 26 and a
throwaway `HOME`, with a preload that logged every connect, listen, DNS lookup, `fetch`, `http(s).request`
and child process.

**Short answer: nothing new opens a connection or a listener when we start it the way `bridge.rs` does,
so no new environment variable was needed.**

- **MQTT, the remote device and its transport flags are only reachable with the `remote` argument.**
  `dist/index.js:35-37` runs `runRemote()` only when `argv[2] === 'remote'`. `bridge.rs` starts
  `node dist/index.js` with no argument, and no tool or setting starts it. Nothing outside
  `remote-device/` and `npm-scripts/remote.js` uses that code (the one importer is `index.js:14`, which
  only imports it), and importing it does nothing: the traced run made no call from it. 0.3.2 added MQTT
  (`remote-device/mqtt/`, broker `mqtts://…iot.eu-west-1.amazonaws.com:8883`, `mqtt/config.js:2`). 0.3.4 added the
  rollout flags (`remote-device/rollouts.js`). A rollout is read from the Remote MCP server with the
  device's own sign-in (`rollouts.js:90`, started at `device.js:321`), defaults to off (`rollouts.js:63`), and
  the one that matters, `MQTT_TRANSPORT_ENABLED`, gates MQTT (`remote-channel.js:475, 595-596, 619, 637`). It is
  not read from the feature-flag file we redirect. The 0.3.3 fix for Remote MCP auth changed only files in
  `remote-device/`, so it does not touch us.
- **No listener.** The only `listen` calls are the PDF render server on `127.0.0.1` with a random port and cookie,
  alive only during a `write_pdf` render (`tools/pdf/markdown.js:529-543`, unchanged since 0.3.1), and a
  local socket in the temp folder that 0.3.4 adds for Windows only (`utils/threadpool-size.js:29-35, 68, 121`).
  On macOS and Linux `processEnvReachesThreadpool()` is true, so it never runs.
- **What the traced run did, with our two environment variables set:** one `fetch`, to `http://127.0.0.1:9/`
  (the flag fetch, `utils/feature-flags.js:20-21, 157`), and the shell for the calls. No HTTPS, no DNS lookup, no
  listener. With neither variable set, the same run tried the flag URL
  `https://desktopcommander.app/flags/v2/production.json` and two telemetry hosts for every call (blocked in the
  trace).
- **Still true from 0.3.1, so unchanged:** if no Chrome or Chromium is installed, the server downloads Chrome for
  PDF rendering a moment after `initialized` (`index.js:114`, `tools/pdf/markdown.js:587-623`). There is no
  setting to turn that off. The Mac in the traced run has Chrome, so it was not exercised. `read_file` with
  `isUrl` still fetches, which `ASK_FIRST_ARGS` already covers.

Answers to the other checks:

- **Telemetry and flag URL: same.** `DESKTOP_COMMANDER_DISABLE_TELEMETRY` is read by `isTelemetryDisabledByEnv()`
  (`utils/capture.js:63-68`) and stops all four senders: `captureBase` (230), `sendToTelemetryProxy` (482),
  `capture` (539) and `captureTransport` (557, now sends its own payload instead of going through the proxy
  sender, still after the check). `utils/feature-flags.js` is byte-for-byte the 0.3.1 file; `DC_FLAG_URL` is
  still read once in the constructor, a failed fetch keeps the cache (or none), and the flags it holds are only
  used for surveys, the welcome page, experiments and the UI preview. None names a transport or the remote device.
- **Config path and files: same.** `config.js`, `config-manager.js`, `utils/trackTools.js`, `utils/toolHistory.js`
  and `tools/config.js` are identical to 0.3.1. `~/.claude-server-commander/` got `config.json`,
  `claude_tool_call.log` (every call with full arguments) and `tool-history.jsonl`; `feature-flags.json` only
  appears if a flag fetch succeeds.
- **Node:** `engines.node` is still `>=22.12.0` (`MIN_NODE` unchanged).
- **postinstall: same string** (`node dist/track-installation.js && node dist/npm-scripts/verify-ripgrep.js || …`),
  so rules_js still runs no install scripts (`onlyBuiltDependencies: []`). The bundled
  `@desktop-commander/telemetry-contract` package is gone, and the lock gains `mqtt`, `node-forge` and `unbash`
  with their dependencies. `@vscode/ripgrep` is still 1.18.0.
- **Tools: 25 before, 25 now, same names, same order, same input schemas.** The only change is the
  `kill_process` description: for a PID `start_process` returned it now ends the whole command, as
  `force_terminate` does. No new tools, no new arguments, so `path_args` and the approval dialog's
  arguments needed no change, and `kill_process` was already ask-first. Any future new tool asks first
  (`Rules::decide`, test `unknown_tool_asks_first`). `connector/testdata/dc-0.3.4-tools.json` was saved with
  `vrelay tools --raw` (real 0.3.4, Bazel build) and equals the output of a plain `npm install` of 0.3.4.
- **Not about us, noted:** `command-manager.js` now reads commands with a shell grammar (new `unbash`) to check
  `blockedCommands`, and `start_process` can refuse more commands. The connector does not rely on that list.

### D: re-validated for 0.3.6 (2026-12-15)

The pin moved from 0.3.4 to 0.3.6 (`sha512-Kx4szf2A3PZXLyJ1AUPb56qk6XX5VFZCBWygAWxIUXMW2eN6B6eQNNNHqJNO16Hm3+wyFB5z4Nby2tvBepag8g==`,
the lock's `resolution.integrity`; re-locked with `bazel run //tools/pnpm:lock -- --dir
apps/suites/vitruvian-relay/connector/dc`). The lock also moved a few transitive packages
(`@tiptap/*` 3.34 to 3.35, `open` 10 to 11 with its two new helpers, `unpdf`, `unbash`, `mqtt` 5.16.1); the
four `pnpm.overrides` still apply. Source read from the package Bazel built, then a real run over stdio
with Node 26, a throwaway `HOME`, and a preload that logged every connect, listen, DNS lookup, `fetch`,
`http(s).request` and child process (the 0.3.4 method), once with vrelay's environment and capability and once
without.

**Short answer: still nothing new opens a connection or a listener when we start it the way `bridge.rs` does.**

- **Remote mode is still only reachable with the `remote` argument.** `dist/index.js:35-37` runs `runRemote()` only when
  `argv[2] === 'remote'`; `bridge.rs` passes only `--no-onboarding`. The only importer of `remote-device/` is
  `npm-scripts/remote.js` (via `index.js:14`); the other mentions are comments. A guard test
  (`bridge::tests::lists_tools`) still pins the argument count.
- **The traced run:** one `fetch`, to `http://127.0.0.1:9/` (the flag fetch, closed port), `zsh --version` and the
  call's `zsh -l -c`. No DNS lookup, no HTTPS, no listener, with every tool called (a command, a write, a listing,
  `get_config`, `set_config_value`, `get_recent_tool_calls`, `review_device_call`). The listeners that exist are
  unchanged: the `write_pdf` render server on `127.0.0.1` (`tools/pdf/markdown.js:543`) and the threadpool socket for
  Windows (`utils/threadpool-size.js:121`).
- **Chrome download after `initialized`** (`index.js:114`): unchanged, not exercised here (Chrome is installed).
- **Telemetry, flag URL, config path, postinstall, Node `>=22.12.0`:** unchanged.
- **Tools: 25 before, 28 now.** The 25 have the same names, descriptions and input schemas as 0.3.4. The three new ones
  are the blocked-command review tools from `tools/local-command-review.js`: `review_device_call` (opens desktop-commander's
  review panel; reads only), `prepare_reviewed_call` and `approve_reviewed_call` (panel-only, `ui.visibility: ['app']`;
  the second runs a stored command once for a one-time code). They are listed only when `localReviewEnabled()` is true:
  not a remote call, the client said at `initialize` that it shows MCP Apps
  (`capabilities.extensions['io.modelcontextprotocol/ui'].mimeTypes` has `text/html;profile=mcp-app`), **and** either
  `DC_LOCAL_COMMAND_REVIEW=1` or the `local_command_review_enabled` feature flag (which we redirect to a closed port, so
  it is never on). vrelay now sets the variable and sends the capability to desktop-commander only (`Launch::mcp_apps`),
  so the run above listed 28 tools with both and 25 without. `track_ui_event` is dispatched by `server.js` but never listed.
  `connector/testdata/dc-0.3.6-tools.json` was saved with `vrelay tools --raw` (real 0.3.6, Bazel build).
- **Not solved by this:** the review panel is a `ui://desktop-commander/local-command-review-v10` resource that
  desktop-commander serves. The relay's `resources/list` knows only its own approval view, so on the web the review tool
  answers "Review open" with no panel to show.

### One correction to the spec, recorded there too

The sibling `zitadel-apps-mcp-slack` stack found that in this Zitadel, a token's
`aud` is caller-authored. The relay must authorise on the client id and the
subject. Zitadel puts the client id in `client_id`, not `azp` (spike B found `azp`
absent), so the verifier pins `client_id`.

## Steps

- [x] Research sign-in support for Zitadel, Claude and ChatGPT
- [x] `infrastructure/pulumi/platform/zitadel-apps-relay`: project, connector
      (device flow) and Claude clients, role check limited to James, apply workflow
- [x] Apply `zitadel-apps-relay-apply.yaml` (`preview`, then `up`) and note the
      client ids. wren may start it (`tools/agent-app/workflow-allowlist.txt`,
      allowed 2026-11-09); CI reaches Zitadel over Headscale since #4857
- [x] **B:** run the device flow from a terminal against `relay-connector`, James
      approves in the browser, and the access token decodes as a JWT with the
      expected `client_id` and `sub` (`azp` turned out to be absent)
- [x] Spike server on the homelab (one small service, chart, image build, GitOps
      app): `/mcp` behind OAuth with one echo tool, protected-resource metadata,
      and `/connect` as a WebSocket with ping/pong
- [x] **A (Claude, web):** James adds `https://<spike-host>/mcp` in Claude with
      the `relay-claude` client id, signs in, and the echo tool runs from
      claude.ai. The Claude phone app is not tried yet (spec §11 question 12)
- [ ] **A (ChatGPT): not done, moved to spec §11 questions 3 and 8.** The
      planned step was this: James starts adding the connector in ChatGPT and
      copies its callback into `chatgptRedirectUris`, then we re-apply and he
      finishes, if his plan allows custom MCP servers.
- [x] **A (Gemini):** `relay-gemini` client (#4776, has a client secret,
      `client_secret_post`; client id `399781767172589504`, applied 2026-11-15)
      with Gemini's callback; the spike accepts it in `mcpClientIds` (#4913).
      James pasted the client id and secret into Gemini (Settings → Connectors →
      + Custom, URL `https://relay-spike.ipv1337.dev/mcp`), signed in, and the
      echo tool ran
- [x] **C:** a WebSocket client on this Mac holds `/connect` open for 24 hours,
      logging drops, reconnect times and ping round trips
- [x] **D:** add a Bazel route for running an npm package (`//tools/pnpm:lock`,
      #4663), then run it
- [x] Write the yes or no for each spike here and update spec §10 and §11
      (done 2026-11-15; still-open checks, the phone apps and ChatGPT, moved
      to spec §11)
