# Vitruvian Pilot Extension (`dev.vitruvian.pilot`)

## Overview

Vitruvian Pilot will be a voice and screen agent for the Mac: you say what you
want, it sees the screen and clicks for you. It is built on the open-source
[Freefall](https://github.com/walidboulanouar/freefall) project (MIT), tracked
as an upstream like our other upstream-backed extensions
([SOP](../../../../docs/guides/upstream-backed-atrium-extensions.md)).

Freefall is a Python **brain** that plans and a native **client** per OS that
captures the screen, reads accessibility, draws a companion overlay and posts
input. They talk over a local WebSocket whose contract is
`upstream/protocol/freefall-protocol.v1.json`. Pilot keeps Freefall's macOS
client (Swift, compiled unmodified from `upstream/app/Sources/`) and replaces
the brain with Rust behind the same contract. Atrium replaces Freefall's
menu-bar shell. See [`UPSTREAM.md`](./UPSTREAM.md) for exactly what is kept.

**This version is a preview you can use.** Type what you want in the island
panel and Pilot plans it with a model and acts:

- **Ask Pilot.** The panel's box takes a task; Pilot starts its Rust brain
  (`bin/pilot-brain`) the way Freefall's app starts its own (a fresh owner
  token and the model's key in the child's environment only; the brain exits
  when `bin/tool` goes away), connects Freefall's client session to it, and
  sends the task. Labels (Thinking, Working, Waiting for you), what Pilot
  says, each step it planned ("Would: …" when a dry run only showed it), and
  the last five tasks show in the panel; Stop ends a task. A dry run keeps
  going while you type: it sends nothing, so your input is no takeover.
- **App.** Pick the app Pilot works in (or the whole screen). Only that
  app's windows are captured, also when other windows cover them, and clicks
  stay in it (Freefall's target app). Background needs it to see what it did
  in an app behind your windows; it also lets the model name the app's fields
  from its accessibility list, which the safety gate needs no OK for.
  The list has the running apps, then installed ones (from /Applications,
  /System/Applications and ~/Applications) most recently used first,
  marked "(not open)", 63 in all (Atrium shows at most 64 options). A
  picked app that is not running is opened when the task starts (in front
  only for Drive and Guide), and the task waits up to 15 s for its window.
  On Whole screen the panel says why to pick an app.
- **Allow or Deny.** A line the safety gate holds back (typing or a key into
  a field it cannot name, a risky-sounding target) waits for you: the panel
  shows "Pilot wants to: …" with Allow and Deny, and a macOS notification
  says the same (clicking it allows that one line), as does the companion's
  own pill on screen. No answer is a no.
  *Only a person's Allow counts* (`Sources/PilotToolCore/ApprovalOrigin.swift`):
  macOS marks each click and key with the program that posted it and the app
  it goes to. Pilot ignores an Allow that another program clicked, or that
  came with no click or key of yours in Pilot, Atrium or a notification just
  before it, and says so in the panel. Vitruvian Remote, Vitruvian Wand,
  Apple's screen sharing and Universal Control still count. For another
  remote desktop, turn off "Only a person can press Allow" in Settings.
  Two gaps: a program that presses the button through accessibility in the
  second and a half after your own click there, and any such press while
  VoiceOver or Switch Control is on, since those press buttons the same way.
  And it is a guard against agents and clickers, not malware: a program that
  replaces Vitruvian Remote's helper on your Mac would pass for it.
  *The screen is checked again after Allow* (patch 010): if the spot, or the
  field that would get the keys, changed since the screenshot you were asked
  about, nothing runs; Pilot looks again and asks again, twice at most.
- **Modes.** Dry run (the default: Pilot shows what it would do and sends
  nothing), Background (it clicks and types inside app windows while your
  pointer and keyboard stay yours) and Drive (it moves your pointer and types;
  Esc twice takes over). Changing the mode starts a new session.
- **Provider and Model.** Two pickers: the provider (on this Mac: Ollama
  or oMLX; Antigravity through agy, Claude Code, GitHub Copilot, the ChatGPT
  plan through Codex; Anthropic, OpenAI, Gemini, OpenRouter; or Other, to
  type `vendor:model`), then its model. Ollama's models are
  read live (`/api/tags`, only those whose `/api/show` capabilities include
  vision), oMLX's too (`/v1/models` with its key, without its speech, voice
  and embedding models), agy's from `agy models` (without its
  orchestrators), Vercel's and TrustedRouter's from their public model lists
  (only models that read images), and the ChatGPT plan's from Codex (`default` first) once
  it is signed in with ChatGPT; a provider not running, not installed or
  not signed in says so. A cloud
  vendor offers Freefall's own default model (`BrainLaunch.providers`), and
  Anthropic the current Claude family. Picking a provider starts on a model
  that works: Gemma 4 26B for Ollama, Helium Medium for agy (the lowest tier
  that aimed right on a 7680-wide screen), the vendor's default for a cloud.
  At most 60 models a list (Atrium shows 64 options). Both stay usable while a task
  runs: a model picked then is used from the next task, once this one (and
  the check that it worked) ends, and the panel says so.
- **Model.** `vendor:model`, by default `ollama:gemma4:26b` on this Mac (no
  key, no cost). A cloud model (`anthropic:`, `openai:`, `gemini:`,
  `openrouter:`, `deepseek:`, Freefall's `vercel:` gateway and
  `gemini-computer-use:`, OpenSky's `trustedrouter:` and `azure:`) takes an
  API key (Azure also its resource address, `https://<name>.openai.azure.com`,
  in Pilot's settings, and the deployment as the model), saved in your Keychain under
  Pilot's own service and given only to its brain. `omlx:<model>` plans
  with a model oMLX serves on this Mac (for example
  `omlx:Qwen4-35B-A3B-oQ6e-mtp`): the brain reaches it as an
  OpenAI-compatible server at oMLX's own address (`server.host` and
  `server.port` in `~/.omlx/settings.json`, else 127.0.0.1:8000) with the
  key oMLX keeps in `~/.omlx/api-key`; no key field. A thinking model there
  reasons before each reply, so its steps are slower.
  **Agent harnesses** plan on your own sign-in, with no key field:
  `agy:<model>` (Antigravity, over ACP), `claude-code:<model>` (Claude Code,
  print mode, about a second a call) and `copilot:<model>` (GitHub Copilot
  CLI, over ACP; `auto` lets it pick). A harness is an agent that runs
  commands and reads files by itself, before Pilot's safety gate sees
  anything, and its own settings cannot be trusted to turn that off, so the
  brain runs each under a macOS sandbox (`sandbox-exec`,
  `brain/src/providers/harness.rs`): it may start no program but its own and
  `security` (Copilot also `gh`, for its GitHub sign-in), read only system
  files, its own folders and an empty working folder, and never open a
  credential file. On top: agy with every tool held for review, Copilot with
  no available tools and no MCP servers, Claude Code with no tools, no MCP
  servers and no settings; every review is refused. Checked live for each:
  no shell, none of your files, no credential (agy's token, the GitHub
  token), no `curl`. They still reach the network, as any cloud model does.
  agy adds about 40,000 input tokens a call to your plan's usage, Copilot
  about 20,000. `pilot-brain ask <spec> <text>` runs one call by hand
  (`FREEFALL_HARNESS_KEEP=1` keeps its folder and stderr).
  **ChatGPT plan** (`chatgpt:<model>`, `chatgpt:default` lets Codex pick a
  model the plan includes): plans with your ChatGPT plan through the Codex
  CLI you installed, with no key, as Freefall's "Use my ChatGPT plan" does
  (`brain/src/providers/codex.rs`, a port of its `providers/chatgpt.py`).
  Codex runs as `codex app-server` with its shell, apps, plugins, browser,
  computer use, image tools, sub-agents, web search and every MCP server
  off (the running server must then report none on), a read-only sandbox,
  no approvals and threads it does not keep; the model gets one tool that
  hands Pilot its command lines, and any other step stops the turn. Pilot
  adds what it does for the other harnesses: the same macOS sandbox (its
  own native binary only, its own Codex folder only, no credential file)
  and an environment without keys. It must be signed in with ChatGPT: an
  API-key sign-in is refused, so it never bills a key. When your own
  `~/.codex` is on ChatGPT, Pilot uses it; otherwise (it may hold an API
  key you use elsewhere) Pilot keeps its own Codex folder,
  `~/.freefall/codex-home`, and the panel's **Sign in with ChatGPT** runs
  Codex's own sign-in for it (`pilot-brain chatgpt login`; the page opens
  in your browser, and Codex, not Pilot, keeps the sign-in).
  `pilot-brain chatgpt status` prints which folder, its sign-in and the
  models Codex offers. `FREEFALL_CODEX_BIN`, `FREEFALL_CODEX_HOME` and
  `FREEFALL_CODEX_EFFORT` (default `low`) override the program, the folder
  and the reasoning effort.
- **Self-test.** `Pilot: Self-Test` runs the scripted Demo model in dry-run
  on blank frames through the real brain and session, as Freefall's app
  `--self-test` does, so it needs no permission.
- **Talk.** The panel's Talk button, or "Pilot: Talk" (give it a shortcut in
  Atrium's settings), starts listening; press it again to send what you said
  as the task. Speech becomes text on this Mac with Vitruvian Scribe's
  dictation (Atrium's microphone grant, Silero VAD, transcribe.cpp in a
  worker process, `bin/tool --transcribe-worker`), using the speech model
  Scribe uses, from Hugging Face's shared cache first: with Scribe set up,
  nothing more is downloaded except the transcribe.cpp runtime, once.
- **Settings stay.** The mode, the app and the model are kept in Atrium's
  storage for the tool and come back when Pilot starts.
- **Settings (Atrium's Settings, Pilot).** Freefall's and OpenSky's options,
  each off unless both turn it on by default; a change applies from the next
  task. *Ask before sending, deleting, paying or entering a password* (on;
  off, quitting an app and closing a window or tab still ask). *Ask before
  every click and keystroke* (OpenSky's; off): the brain holds each click,
  keystroke, scroll, drag, focus or open for a yes
  (`FREEFALL_ASK_EVERY_ACTION=1`). *When I move the mouse while Pilot
  works*: a short move stops the task (Freefall's Standard), the smallest
  move, an assistive pointer (drift ignored, a deliberate move stops it), or
  OpenSky's *moving never stops it* (patch 004; a click, key, scroll or
  drag still does, and Esc twice still stops everything). *Speak replies
  aloud with this Mac's voice* (off). *Pilot sees its own drawings* and *the
  companion flies to each step* (both on). *Choose a control by number*
  (OpenSky's; on): "show numbers" puts a numbered badge on each control in
  the app's accessibility table (up to 99, all at once, for 60 s or until
  the app's controls change; none over a password field), "click 2"
  presses control 2, "hide numbers" clears them; no model is called and a
  press goes through the safety gate (`brain/src/numbers.rs`,
  `FREEFALL_NUMBERS=1`; the badges are patch 008's layer,
  `FREEFALL_NUMBER_BADGES=1`). *Offer to keep
  a finished task as a routine* (on): a task that finished in one app comes
  back with the routine it can be kept as; the panel offers **Keep** (name
  it) and lists kept routines with **Run** and **Delete**. They are kept in
  Atrium's storage, sent to the brain at each session (patch 005,
  `routines.set`), and replay without the model ("run <name>"), as
  Freefall's brain does. *Memory* (Freefall's): what Pilot should know about
  you; while it is set, the session's last six tasks are context for
  follow-ups too ("make it shorter"). Both reach only the planner prompt,
  fenced and labelled untrusted (`brain/src/memory.rs`); clearing Memory
  forgets the earlier tasks. *The language I speak to Pilot* (Freefall's
  `--stt-language`; Detect it): push-to-talk transcribes in it and the
  model is told so (Freefall's language line), while commands stay English.
  *Never show Pilot these apps*: names or bundle ids, comma-separated; the
  whole-screen capture leaves their windows out (patch 006, Freefall's
  `--exclude-app`).
- **Instant commands in 67 languages** (OpenSky's): "Desplázate hacia
  abajo", "مرر للأسفل", "向下滚动" and the like scroll, and "Abre la
  calculadora" opens Calculator, with no model call
  (`brain/src/instant/i18n.rs`, OpenSky's phrase list, MIT).
- **A small local model in one click** (OpenSky's): with Ollama as the
  provider, *Get a small local model* pulls `qwen3-vl:2b-instruct`
  (1.9 GB) through Ollama and plans with it; without Ollama, a link to get
  it.
- **Timings** (Freefall's six clocks): each step's observation, network,
  model, line, dispatch, app response and feedback times go to
  `~/Library/Logs/Vitruvian Pilot/clocks.jsonl`, and the panel shows each
  one's median over the last 50 steps.
- **Live mode** (Freefall's; off unless picked in the settings): one
  realtime model, Gemini Live (`gemini-live:gemini-live-1`, your Gemini key),
  Gemini Live Duplex (`gemini-duplex:gemini-live-duplex-1`, full-duplex over
  Google's Live Interactions API WebSocket with continuous zero-PCM keepalive,
  overlapping speech, smooth barge-in, and automatic reconnection, your Gemini
  key), or OpenAI Realtime (`openai-realtime:gpt-realtime-2.1`, your OpenAI
  key), hears you and watches the screen while it is on, answers in a voice,
  and acts through Freefall's Live tools (act, find, check, say, draw, task)
  and the same safety gate and mode (`brain/src/live/`).
  **Go live** in the panel starts it (Freefall's microphone streamer sends
  your voice; its player plays the answer) and **End live**, "stop" or Esc
  twice ends it. The panel says, every time, which company hears and sees
  you while it is on. Live costs what the vendor charges for realtime audio
  and video.
- **Voice Output (Vitruvian Speaker integration).** When *Speak replies aloud*
  is enabled for non-Live tasks, Pilot's **Voice Output** section in
  **Vitruvian Atrium -> Settings -> Extensions -> Vitruvian Pilot** defaults to
  **Auto**, routing spoken replies and Guide answer cards through **Vitruvian
  Speaker** (`--no-history --say`) whenever installed so Pilot uses your
  configured Qwen3-TTS local AI voice, Gemini TTS custom voice, or home/Mac
  output, and falls back seamlessly to macOS speech synthesis when unavailable
  or if you choose **Mac system voice**. Settings persist at
  `<ToolData>/voice/settings.json`.
- **Fast-Lane Tools & Web Research.** When a request asks to fetch/summarize a
  URL, search the web, run an allow-listed macOS Shortcut (`run shortcut
  "..."`), or call an allow-listed outbound stdio MCP server (`use mcp
  <server> ...`), Pilot answers directly in the Rust brain (`brain/src/fastlane/`)
  before opening a browser or running the multi-turn GUI screenshot/click loop.
  Headless web research is **on by default** using SSRF-safe HTTPS fetches (blocking
  private, loopback, link-local, metadata, and CGNAT addresses across DNS and
  redirects) plus optional **Firecrawl** enrichment when you save a
  `FIRECRAWL_API_KEY` in Keychain. macOS Shortcuts and outbound stdio MCP
  servers are **off by default** and strictly opt-in via allow-lists stored in
  `<ToolData>/fastlane/settings.json` (0600); mutating calls go through Pilot's
  native `confirm.request` approval gate, are previewed without execution in
  Dry run, and are blocked in Guide mode.
  **Hybrid GUI + Fast-Lane chaining:** when a compound request mixes research
  with desktop actions (for example, *"research Rust 2024 features and paste it
  into Slack"*), the GUI planner and Live mode (`fastlane` tool) can invoke
  `web_search`, `web_fetch`, `shortcut`, or `mcp` mid-task (capped at 2 calls
  per task, under the same SSRF, allow-list, dry-run, and confirmation gates)
  and feed the fenced result straight into the next GUI turn.
- **Point-and-Speak Push-to-Talk.** When you trigger **Talk** / **Pilot: Talk**,
  Pilot snapshots your current pointer coordinates at the moment you start
  speaking and forwards them with the spoken task (`FREEFALL_SPOKEN_POINTER=1`,
  patch 009) so spoken instant commands like *"click"* or *"scroll down"* act
  where you pointed instead of defaulting to the screen center.
- **Multi-App Parameterized Workflows.** In addition to single-app recorded
  routines, Pilot supports multi-app workflows with `{{variable}}` placeholders
  stored in `<ToolData>/routines/workflows.json` (`FREEFALL_PILOT_WORKFLOWS`).
  Promote any recorded routine to a workflow or create one in Pilot's Island or
  Settings panel, run it from **Pilot: Run Routine** (`runRoutine`, command bar
  or shortcut) or by saying `"run <workflow> with <value>"`, and Pilot steps
  across `open_app`, `plan`, and `fast_lane` steps under the same safety gate.
- **Per-App Notes & Precision Pointer Lane (Dexter) Settings.** Manage
  `~/.freefall/app-notes.json` directly from Pilot's Settings panel (backed by
  `pilot-brain notes --json`) and configure a Dexter pointing server (`wss://`
  or loopback `ws://`, optional Keychain `FREEFALL_DEXTER_KEY`, and guard box)
  without editing environment variables.
- **Usage, Cost & Reliability Telemetry.** Pilot tracks per-task outcomes,
  latency, turn count, token usage across OpenAI, Anthropic, Gemini, and Chat
  Completions providers, and estimated USD cost in
  `<ToolData>/telemetry/metrics.jsonl` (`FREEFALL_METRICS_LOG`), displays a live
  summary in the Island and Settings panels, and optionally exports non-blocking
  OTLP/HTTP JSON metrics (`FREEFALL_OTLP_ENDPOINT`).
- **Use it from other agents (MCP)** (Freefall's `freefall mcp`):
  `pilot-brain mcp` is an MCP server over stdio with Freefall's tools as
  `pilot_observe`, `pilot_run_task`, `pilot_task_status`, `pilot_tasks`,
  `pilot_act`, `pilot_point`, `pilot_decide`, `pilot_stop` and
  `pilot_set_mode`. It reaches the brain Pilot is running through its
  owner-only control socket (a 0600 socket in a 0700 folder of yours,
  `brain/src/control.rs`), so everything goes through the same safety gate
  and mode; a task an agent starts is the model's, never yours, and it never
  drives without the app's consent. Add it to Claude Code with
  `claude mcp add --scope user vitruvian-pilot -- "$HOME/Library/Application Support/com.vitruviansoftware.vitruvian/Tools/dev.vitruvian.pilot/bin/pilot-brain" mcp`.
- **Session log.** `~/Library/Logs/Vitruvian Pilot/session.log` has each
  run line by line (labels, tasks, steps and how each ran, confirmations,
  errors); `brain.log` has what the brain printed.

The earlier checks stay: `Check screen capture` captures one frame with
Freefall's `ScreenCapturer` through Atrium's Screen Recording grant, and `Show
the overlay` shows Freefall's companion overlay for three seconds.

- **The companion (customizable).** By default, Pilot draws Freefall's
  classic orange droplet and calls itself Vitruvian Pilot (patch 001, see
  `UPSTREAM.md`). You can customize how your companion looks, what it is
  called, and how it speaks without changing Pilot's safety checks or action
  accuracy:
  - **In-chat prompting:** Ask Pilot directly in the **Ask Pilot** box or by
    voice (for example, *"customize your companion to a sleepy purple cosmic
    owl named Luna"* or *"turn yourself into a mint cyber robot named Byte"*).
    Pilot intercepts explicit companion requests before touching your screen,
    generates a live preview card with **Apply**, **Try again**, and
    **Cancel**, and keeps your active companion untouched until you apply.
    Ordinary desktop tasks (such as *"open Chrome and draw a fox"* or
    *"change my avatar in Slack"*) pass through to the screen agent normally.
    Say *"reset your companion"* anytime to return to the default orange
    droplet.
  - **Companion Studio & Settings panel:** Open **Companion** inside Pilot's
    island panel, run **Pilot: Customize Companion** from the Command Bar, or
    open **Vitruvian Atrium -> Settings -> Extensions -> Vitruvian Pilot** to
    preview your current companion, pick its on-screen **Companion size**
    (`Small (42 pt)`, `Medium (64 pt)` default, `Large (96 pt)`, or
    `Extra Large (128 pt)`, updating the live companion immediately while the
    default droplet stays 28 pt), describe a new one, pick an image engine,
    upload your own PNG/JPEG/WebP/HEIC image (with on-device background
    removal on macOS 14+), run a 4-second **Test on screen** flight preview,
    or **Reset to default**.
  - **Free out of the box (Living Character Engine):** With zero API keys or
    extra downloads, Pilot synthesizes a 60 Hz animated character (10
    sculpted silhouettes, 3D-style shading, blinking and gaze-tracking eyes,
    headgear, flair, custom particle trails, and all 8 state expressions with
    amber waiting and crimson error safety halos). Prompt-to-design synthesis
    runs through on-device Apple Intelligence (`FoundationModels` on macOS
    26+, weak-linked), then your active Pilot model (`pilot-brain ask`), then
    a built-in offline keyword designer.
  - **Optional raster image engines & upload:** Choose **Free: Apple Image
    Playground** (when available on macOS 15.1+, weak-linked), **On this Mac:
    Ollama**, **On this Mac: oMLX**, **Gemini** (defaults to `Auto (Latest)`,
    currently `gemini-nano-banana-3` with native transparent backgrounds),
    **OpenAI** (`gpt-image-1` / `gpt-image-1-mini`), **OpenRouter**, or a
    **Custom OpenAI-compatible URL** (HTTPS or loopback HTTP only). Cloud API
    keys stay in your macOS Keychain under `dev.vitruvian.pilot` and reuse
    Pilot's existing planner keys automatically. Active companion files are
    stored locally in `<ToolData>/companion/` (`profile.json`, `settings.json`,
    and optional `avatar.png`).

- **Guide.** Ask how to do something and Pilot answers in writing, points
  and draws on screen (numbered steps, boxes, arrows), and stops: you do the
  clicking and typing. It never acts; a click or key it plans is refused
  and it is told to show it instead. A follow-up question sees your last six
  questions and what Pilot showed. Its written answer also shows in the
  panel.

## Interface

- **Island panel `pilot`:** the task box, any pending companion draft preview
  (Apply / Try again / Cancel), the mode, the app, what Pilot is doing, Allow
  and Deny, its steps, the last tasks, Stop, the expandable **Companion**
  studio, the model and its key; then both permissions (Screen Recording,
  Accessibility) with links to their System Settings panes, the last result of
  each check, and a button for each.
- **Settings panel `settings`:** **Fast Decider & Safety** (choosing Auto /
  Gemini Decision 2 / Match active planner / OpenAI Decisions / Local offline,
  toggling batched on-screen prompt-injection screening, and saving a shared
  Gemini or OpenAI Keychain key), **Voice Output** (Auto / Vitruvian Speaker /
  Mac system voice), **Fast-Lane Tools & Web Research** (headless web research,
  optional Firecrawl Keychain key, allow-listed macOS Shortcuts, and opt-in
  outbound stdio MCP servers), **Per-App Notes**, **Precision Pointer Lane (Dexter)**,
  **Multi-App Workflows**, **Usage & Cost Telemetry** (local `metrics.jsonl`
  summary and optional OTLP endpoint), plus **Companion Studio** inside **Vitruvian
  Atrium -> Settings -> Extensions -> Vitruvian Pilot** for configuring the
  companion size, image engine, model, custom base URL, API key, uploaded image,
  on-screen test, and reset.
- **Commands:** `talk` ("Pilot: Talk"), `runRoutine` ("Pilot: Run Routine", also
  a shortcut), `checkScreen` ("Pilot: Check Screen
  Capture"), `selfTest` ("Pilot: Self-Test"), `showOverlay` ("Pilot: Show the
  Overlay"), `stop` ("Pilot: Stop", also a shortcut), `reconnect` ("Pilot:
  Reconnect Brain": ends the brain; the next task starts a fresh one), and
  `customizeCompanion` ("Pilot: Customize Companion"), in the command bar.
- **Closed-island status:** busy while a check runs, attention when Atrium
  lacks a permission, failure when a check failed, otherwise ok.
- **Activation:** `onLaunch`. The tool stays running so its status is current,
  and later so push-to-talk and the brain can live in it.

## Invariants

- **Permissions are Atrium's.** A tool has exactly Vitruvian Atrium's macOS
  permissions and never prompts as itself (`writing-a-tool.md`, "Not a
  permission"). Pilot only reads them and links to Settings.
- **No capture without Screen Recording.** The screen check fails at once,
  without starting ScreenCaptureKit, when Atrium lacks the permission.
- **AppKit on the main thread.** `bin/tool` answers Atrium on a thread of its
  own (`Tool.serve()`), so the main thread runs `NSApplication` for the
  overlay. Results come back to the toolkit's thread through `tool.waker`.
- **Upstream unmodified.** `upstream/` equals Freefall at the pinned commit
  plus the rows in `local-changes.tsv` (`:upstream_test`, `track_upstream check`).
- **No Freefall branding.** No upstream logos, icons or artwork are vendored,
  and Pilot avoids every upstream UI string that names Freefall (see
  `UPSTREAM.md`, Branding).

## Side Effects

- `Check screen capture` captures one frame of the main display in memory and
  discards it. Nothing is written or sent anywhere.
- `Show the overlay` shows a transparent, click-through overlay for three
  seconds. It takes no input and posts none.
- With `VITRUVIAN_PILOT_DRY_RUN=1` (the SDK conformance suite in CI) neither
  check touches the screen and AppKit is not started.

## Verification

```sh
# Upstream tracking: upstream/ is Freefall at the pinned commit plus local-changes.tsv
bazel run //apps/extensions/atrium/vitruvian-pilot:track_upstream -- check

# Linux-safe checks
bazel test //apps/extensions/atrium/vitruvian-pilot:version_test \
  //apps/extensions/atrium/vitruvian-pilot:publish_tool_lib_test \
  //apps/extensions/atrium/vitruvian-pilot:upstream_test

# macOS: upstream's Swift client, Pilot's unit tests, folder limits + SDK
# conformance, and the oldest-macOS check
bazel test --config=macos-app //apps/extensions/atrium/vitruvian-pilot:PilotToolCoreTests \
  //apps/extensions/atrium/vitruvian-pilot:vitruvian_pilot_test \
  //apps/extensions/atrium/vitruvian-pilot:minos_test

# Validate the built folder
bazel build --config=macos-app //apps/extensions/atrium/vitruvian-pilot:tool-folder
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-pilot/built/vitruvian-pilot
```

Upstream sync: [`SYNC.md`](./SYNC.md).

## The Rust brain (`brain/`, in progress)

`pilot-brain` serves Freefall's protocol on `ws://127.0.0.1:8765/v1/session`
(loopback only) and plans tasks the way Freefall's Python brain does. It is
built from upstream's own Rust crates (the protocol types, the command line
grammar and the safety gate's rules, `upstream/clients/`) plus Pilot's session
code (`brain/src/`).

**What it does today:** sessions in dry-run, Background and Drive, planned by a real model or by
Freefall's scripted ones (`fake:demo`, the default, and `fake:script`): the handshake, screen
frames, client state, and a typed task planned over up to six turns. Each
turn builds Freefall's prompt (the system prompt and the turn's context:
task, task list, notes, screenshot, confirmed commands, feedback, client
state), reads the reply as the model writes it, feeds rejected lines back,
and runs each line as soon as it is complete: it checks the line (the
safety verdict and the repeat guard), sends it and waits for its result,
while the rest of the reply is still arriving. The
model can keep notes on the active task and manage a task list (`task add`,
`task activate`, `task done`), zoom into part of the screen (`inspect`: the
crop comes back as an extra image next turn) and copy part of it as a
picture (`copy`), as in Freefall. A command the client refuses stops the
task, unless it is a refusal the model can work around (an unknown app
name, for one): then the model is told why, twice in a row at most. A task ends done,
asked (the model asked the user something), after six turns, stuck
(repeating itself), stopped (a denied line, or Esc twice), on its time limit
or on an error, with Python's messages ("Model call failed (...)" when the
model's server refuses or breaks off).

**Done is checked, not taken on trust:** when the model writes `done`, the
decider looks at the newest screenshot and answers how likely it is that
the claimed effect happened (Freefall's `step_done` question, with the
target app's element names and values when it has them). Below 0.5 the task
ends unverified, its note "Not verified: <the model's claim>", so it never
reads as a success. A decider that fails or says nothing leaves the task
done, as in Freefall. In dry-run the screen never changes, so a decider that
cannot see the effect says so.

**Background and Drive:** a client offers the modes it supports in
`session.create` and asks for one. Drive needs the user's consent, and only
the app that started the brain may give it (any other client only when the
brain is started with `FREEFALL_DRIVE_ALLOWED=1`); a refused session is
closed with Freefall's reason. Withdrawing consent mid-session stops the
task. A scripted model never acts outside dry-run (`dry_run_only`), except in
Background for a client bound to one app, as in Freefall. When a line really
acts, the brain:

- asks the user in the app before a line the safety gate would ask about
  (`confirm.request`), and runs it only when they say yes;
- refuses system-wide shortcuts in Background (and screenshot chords in
  Private Drive), with the rest of that turn, and tells the model why;
- refuses a Windows Drive `type` line over 1,000 characters;
- waits for the screen to react after a turn (a frame that changed, captured
  after the input), and tells the model when a click or Return changed
  nothing; a done whose own action changed nothing is not done;
- asks the decider whether the task is already done while the model plans
  the next turn, and stops there when it is (p >= 0.8);
- watches for an unexpected screen change while a turn runs and asks the
  decider whether the plan is stale;
- waits while the app holds frames (a password field it cannot hide), up to
  30 seconds;
- reports when the app responded to each line, and says once per task when
  a `copy` replaced the clipboard;
- never lets go of a held mouse button over whatever the drag reached: when
  a run ends mid-drag (done, an error, a stop or Esc twice, an interrupt, a
  timeout) or a `release mouse` is refused, it first moves back to
  where the button went down, then lets go there. Both lines skip the gate,
  as they undo a press it allowed. When the move back is not answered
  within 3 seconds, the release still goes out after it. A `hold mouse`
  with no `move` or click before it is refused, since there would be no
  safe place to let go.

A refusal the model can work around (an unknown app name) gets another turn
in Background, never in Drive, where the real pointer and keyboard are in
play. Drive gets 10 turns, the other modes 6.

**Guide mode:** the teaching prompt (with drawing, or say, point and four
plain marks for a client that cannot draw), "User asks" in place of "Task",
and every line outside say, done, note, task, wait, inspect, point and the
drawings refused before it gets a command id, with feedback that tells the
model to show it instead. A turn that showed something ends the task as
done (with its done text, else the last two things said, else "answered"),
unless it only asked to inspect a region: then the next turn sees the zoom.
A turn whose lines were all refused gets another turn. Each finished Guide
task is kept as (question, what was shown) for the next six questions; an
instant command ("scroll down") in Guide does not run and says so.

**Each line once, even over a bad connection:** a reply can reach the brain
with a piece sent twice, pieces out of order, or the whole reply started
over after a reconnect. Freefall's stream guard (`brain/src/stream_guard.rs`)
puts it back together so every line runs once, in order. A piece that
arrives early waits for the gap before it. A reply that starts over passes
on only what is new, and only if it agrees with the lines that already ran;
if it does not, it is a different plan, so the turn stops and the model is
told to look at the screen again. If a gap never fills, the lines after it
do not run and the model is told. A reply that breaks off with an error ends
the task; lines planned but not yet run when it broke off do not run. When
the model's server could not read the model's own reply (Ollama's tool-call
parser choking on XML-like text, Freefall's public #1060) and nothing of the
turn was planned, the turn is planned once more with a note to answer in
plain lines; a second time ends the task.

**Models:** `--provider VENDOR:MODEL` plans with a real model, through
Freefall's adapters ported to Rust (`brain/src/providers/`):

| Spec | Model API | Key from |
|---|---|---|
| `openai:<model>` | OpenAI Responses | `OPENAI_API_KEY` |
| `anthropic:<model>` (or `claude:`) | Anthropic Messages | `ANTHROPIC_API_KEY`, `CLAUDE_API_KEY` |
| `gemini:<model>` (or `google:`) | Gemini | `GEMINI_API_KEY`, `GOOGLE_API_KEY` |
| `openrouter:<vendor>/<model>` | OpenRouter | `OPENROUTER_API_KEY` |
| `deepseek:<model>` | DeepSeek | `DEEPSEEK_API_KEY` |
| `ollama:`, `lmstudio:`, `vllm:`, `openai-compatible:<model>` | a Chat Completions server on this Mac | `OPENAI_COMPATIBLE_API_KEY`, if it needs one |

Base URLs come from `FREEFALL_<VENDOR>_BASE_URL`, as in Freefall, with its
refusal of a URL that would send a key or a screenshot unencrypted (plain
`http://` to another machine) or that holds a password. Errors are scrubbed
of keys before anyone sees them. Gemini, Qwen3-VL and Gemma 4 models write
coordinates on a 0-1000 grid and the rest in pixels; `--coordinates
pixels|norm1000` overrides that. Gemma 4 is Pilot's addition: on a 640x400
test screen, `gemma4:26b` answered with the OK button's centre on the grid
every turn, which Freefall refuses as off screen.

**Safety checks on each line, as Freefall's gate makes them:** typed text that
runs dangerous shell commands is refused; key combinations that delete,
send, close or quit ask first; a line that starts another Freefall agent
asks, and one that turns its checks off is refused; Space or Return into an
unknown field asks. The gate remembers what was typed since the last Return
across the session's tasks, so a command typed in pieces (`type "su"`,
`type "do ls"`, `press return`) is refused when the Return would run it,
and a line continued with a backslash is read joined, as the shell reads
it.

**Accessibility elements:** a client bound to one app (session.create
`target_app`) sends that app's elements (`ax.elements`): buttons, fields,
links, with their names and where they are. The model gets them next to the
screenshot and may act on one by number (`press #12`, `type #7 "Jev"`,
`focus #3`) instead of guessing pixels. A table from a client without a
target app is refused, and elements outside the frame never reach the model.
The gate reads them too:

- a target whose name says delete, send, pay, buy, sign in and the like, in
  any of eight languages, by title, label, id or tooltip, always asks first,
  whether the line names it (`press #3`) or clicks on it (`click 110 7`);
- so does OK in a dialog that says "Delete ...?", but not its Cancel;
- Return into a field where it may send (a message box, a form) asks; a
  search or address field does not;
- typing one plain line into an ordinary named field takes Freefall's fast
  path (no decider call, and the client acts only through accessibility),
  unless the field's name could be for a password, a card, a code or
  identity details, in any language Freefall's lists cover.

The client also reports which element has keyboard focus and which app is
in front (client.state `ax_focus`, `frontmost_bundle`). The gate reads both
as Freefall does: Space or Return checks the focused element it names
(button "Delete selected" asks, a search field does not), and a plain
Return in a Notes document or in a code editor's own text area starts a new
line instead of asking. A report counts only when it can be trusted: not
while a line planned this turn may have moved focus, not until 1.2 s after
a line that moved it ran, not when it names a command older than that line
or one never sent; the front app counts only from a report read after the
last command, and only until a planned line (a click, a shortcut, a move
over no known element) may have sent keys elsewhere.

**Drawing and pointing:** the model can show things instead of acting on
them. It draws on the client's overlay (`box`, `circle`, `ellipse`, `line`,
`arrow`, `stroke`, numbered `step` badges, `label`, `card`, `text`, `pen`
and `marker` ink, the `answer` card, `erase`, `clear`), on a place or on an
element (`box #3 "Delete it"`, which follows the element), and points
(`point 40 40 "here"`, `point #2`). As in Freefall:

- only a client that says it draws (capability `draw`) gets shapes, cards
  and ink; any other gets the four plain v1 drawings (circle, arrow,
  highlight without a label, clear), and the model hears why the rest were
  not drawn;
- the brain limits drawing before anything reaches the client: 12 drawings
  a turn, 24 in any 10 seconds, 8 kept at once, 2 answer cards a turn;
- drawing with the mouse in an app (`drag`, `hold mouse` with `move`s) is
  held to 6 strokes and 40 move points per stroke in one turn; the rest of
  that turn is skipped, except letting go of the button, and the model
  finishes next turn;
- a drawing the client could not show (a secure field, drawing paused) is
  feedback for the model, and the run goes on;
- what the user does to the drawings (clears them, dismisses one, pauses
  drawing) and a drawing that moved with its window reach the model as one
  line each: the running task's feedback, or the next task's hints.

`point` followed by an instruction goes to Freefall's pointer model when
one is set up (see the pointer lane below); without one, as in Freefall,
the model is told to use click, move and scroll lines instead.

**Instant commands:** short requests run at once, without a model call, as
in Freefall: "scroll down", "scroll up 5", "page down", "scroll down two
pages", "next tab", "zoom in", "press cmd+shift+t", `type "hello"`, "open
Notes", "open amazon.com" (a real domain becomes an https link), and, right
after a scroll, "again" or "a little more". "go back", "reload", "find" and
"new tab" run only when the app in front is a known browser, since those keys
mean something else elsewhere (cmd+r is Run in Xcode); "undo" runs anywhere.
Some Spanish works too ("atrás", "recargar", "deshacer"). Anything longer,
or that reads like a task ("open the settings and turn on dark mode"), goes
to the model. The lines go through the safety gate and the client like a
model's, and a refused or failed one ends the task with a short message.
Typed text carries no pointer, so "click" asks you to point and say it
(speech is not ported yet) and a scroll lands at the middle of the screen.

**Per-app notes:** short instructions for one app ("In Mail, sign emails
with 'Best, Sam'") reach the model only while that app is the session's
target app, or else the app the client reports in front, as in Freefall.
They are kept in Freefall's own file (`~/.freefall/app-notes.json`, or under
`FREEFALL_DATA_DIR`), so Pilot and Freefall on one Mac share them: at most
10 apps, 5 notes each, 200 characters a note, one owner-only file changed
under a lock. `pilot-brain notes` lists, adds, removes and clears them as
`freefall notes` does, and `--json` prints the answer the Swift client's
Settings reads. In the prompt each note is cleaned of anything that could
pass for instructions (code fences, chat-template tokens, role tags), and
the prompt says notes never override the safety rules; the gate does not
read them. A client turns them off for a session with session.create
`app_notes: false`; `FREEFALL_APP_NOTES=0` turns them off for the brain.
Unlike Freefall, Pilot reads no config file, so the two variables are the
only settings.

**Routines:** a task that finished in a client bound to one app, capturing
only that app (Private mode), comes back with the routine it may be saved
as, when the client says it keeps routines (session.create capability
`routines`): the request, the app, and its steps, each a press, focus or
search-field type on an element named by role and label, or "plan" for
anything else. Nothing raw is kept: no coordinates, keys, typed text or
values, and a request that names a password, or any text that looks like a
key, is never offered. The client sends the routines it saved
(`routines.set`); "run <name>" (or the Run button) replays one without a
model, in its own app only: each step must match exactly one enabled element
outside a dialog, and goes through the safety gate and the client like any
line. A step that cannot be found, or that the client refuses without
acting, hands the task to the model with what already ran; a step the gate
denies or the client fails stops it. History replays never run or record
routines. As in Freefall.

**Pointer lane:** Freefall can hand a `point "Click Apply"` line to a fast
pointing model, a dexter-server, that watches the app's frames and answers
with mouse rows. Set `FREEFALL_POINTER=dexter` and `FREEFALL_DEXTER_URL`
(or `FREEFALL_POINTER=dexter:ws://host:port/ws`), as for Freefall; the
server's key goes in `FREEFALL_DEXTER_KEY`. A bad setting stops the brain
at start. Only a client capturing one target app (Private capture) gets the
lane, and the model is told about `point` only then. The lane streams that
app's frames at the server's rate, each with a small arrow where its last
point was (Pillow's drawing of Freefall's arrow, pixel for pixel), asks for
a step every few frames, and turns each step into an ordinary line (`move`,
`click`, `double`, `click X Y right`, `scroll`, and a hold sent only as one
`drag` when released). Each line gets a command id, the safety gate and the
client's answer like any other, one at a time while frames keep going. In
dry-run it ends at the first press, since nothing on screen changes for
Dexter to see; otherwise at Dexter's done or impossible, after 20 seconds,
or when Dexter would click a third time or scroll an eleventh (pressing
again because nothing happened). The model hears how it went (`pointer pressed, 2 steps, ...`).
A ws:// URL to another host is refused unless
`FREEFALL_DEXTER_ALLOW_CLEARTEXT` is set, and with
`FREEFALL_POINTER_GUARD_BOX` a frame more than 2% lit outside that box never
leaves the brain. Not as in Python: the JPEG around the arrow is this
crate's encoder, not libjpeg's, and a line the lane stops waiting for (after
10 seconds) is not cancelled; the session finishes it. Pilot tells the
server it is `vitruvian-pilot`.

**Risk scores:** every line that could change something (a click, a key,
typing, a drag) is scored for risk from 0 to 4 by a decider, which sees the
action, the task, the last four confirmed lines and the screenshot. At 0.6
of the scale or above, the line asks first. `--decider` picks it, as in
Freefall:

| Spec | Decider |
|---|---|
| `gemini-decision[:gemini-decision-2]` (or `gemini:gemini-decision-2`) | Google's Gemini Decisions API (`POST /v1beta/decisions`, ~150 ms, zero output tokens), key from `GEMINI_API_KEY` / `GOOGLE_API_KEY`; also answers Live `ax_choice` picking over macOS Accessibility elements and batches on-screen prompt-injection screening (`FREEFALL_PROMPT_INJECTION_GUARD=1`) in the same risk pass |
| `openai` (Freefall's default with a real model) | OpenAI's Decisions API, key from `OPENAI_API_KEY` |
| `structured:<provider spec>` | any model `--provider` takes, answering in JSON (`structured:ollama:gemma4:26b` keeps it on this Mac) |
| `local` | the offline keyword check |
| `fake` (the default with the demo) | every score 0 |

In Pilot's Settings panel, **Fast Decider & Safety** defaults to **Auto**: whenever
`GEMINI_API_KEY` is saved in Pilot's Keychain (`dev.vitruvian.pilot`), Pilot uses
`gemini-decision:gemini-decision-2` automatically even when your main planner is
Ollama, oMLX, Antigravity, Claude Code, Copilot, or ChatGPT. You can override it
anytime to Match active planner, OpenAI Decisions, or Local offline.

A decider that fails, or takes longer than 2.5 seconds, is replaced by the
offline keyword check. The check is deliberately cautious: it reads the
task too, so in a task like "send the report" every click asks. A decider that
answers nonsense (a score out of range, a string) gives no score, and the
line asks.

**One agent at a time, and only the models you chose:** two parts of
Freefall's safety are ported ahead of the modes that need them:

- *The acting lock:* a run that posts real input holds an exclusive lock on
  `~/.freefall/acting.lock`, Freefall's own file, so Pilot and a Freefall
  install on one Mac exclude each other. Another run that would act
  meanwhile refuses ("Another agent (Vitruvian Pilot or Freefall) is acting
  on this computer ..."). Dry-run never posts input, so today no run takes
  it; it switches on with the first mode that does.
- *The provider allow-list:* a caller that names a model (an MCP client, the
  client's Live mode) gets only what the user chose, what their
  `allowed_providers` / `allowed_deciders` list, or a model that stays on
  this computer (the offline deciders, the scripted model, a self-hosted
  server at a loopback address). Pilot has no such caller yet; this is
  ready for the first.

**Only the app that started the brain may loosen its safety:** the app
can start the brain with a fresh random token in `FREEFALL_OWNER_TOKEN`, as
Freefall's app does. The brain takes the token out of its environment at
once, then serves that app only: any other local program that connects is
closed before it gets a session ("this brain serves only the app that
started it"). The token itself never crosses the connection. The app proves
it holds it with a one-time code and a signature of it (HMAC-SHA256), and
the brain signs the code back in `session.created`, so each side knows the
other is real and a captured message cannot be replayed. A brain started
by hand, with no token, serves any local client.

**Turning confirmations off:** with confirmations off, a line that would
ask first runs instead, noted "(confirmations off)". Quit and close
shortcuts (Cmd+Q, Cmd+W, Alt+F4, Ctrl+W and the like) still ask, and deny
rules still hold. Only the app that started the brain can turn them off,
in its `session.create`; any client can turn them back on.
`FREEFALL_CONFIRMATIONS=false` turns them off for every session.

**How it is held to Python:** `:pilot_brain_parity_test` replays 199
sessions recorded from the Python brain (Freefall 0.3.0, the pinned commit;
`brain/tests/fixtures/scenarios/`) and requires the same events, in order
and field for field, and the same messages to the model, turn for turn. It
lists every session that differs in one run, so a sync shows its whole size. Only what differs between two Python
runs may differ (ids, timestamps, measured times, when the frame arrived,
how many milliseconds a pointer run took),
plus the brain's name and the agent's name in the prompt (Vitruvian Pilot,
not Freefall). It replays the scripted sessions a second time with the
replies streamed, a few characters at a time, from a model server over
HTTP. `:pilot_brain_gate_parity_test` runs 61 sequences of lines (196
lines, on macOS, Windows and Linux, 19 of them with confirmations off)
through the gate one after another and requires Python's verdict, reason
and risk for each, plus Python's deny and
agent rules on 66 texts. `:pilot_brain_risk_parity_test` holds the keyword
check to Python's on 86 texts (eight languages, fullwidth and lookalike
letters, invisible characters, accents) and the gate's risk verdicts to
Python's in 45 decider cases, with the requests the JSON and Decisions
deciders send, and the done check's question in 72 cases (offline, fake, failing, structured and
Decisions deciders; good, fenced, out-of-range, wrong-type, incomplete and refused answers), each
with the screenshot and the request sent. `:pilot_brain_instant_parity_test` holds the instant commands to Python's on
1,278 cases (phrases in six contexts: platform, the app in front, a recent scroll),
the lines planned for every match on several frames, links, browser names and
pointer positions. `:pilot_brain_element_gate_parity_test` holds the element checks to
Python's on 407 lines against one element table. `:pilot_brain_app_notes_parity_test` holds the per-app notes
to Python's: 28 notes files read, 64 changes with the file's exact bytes after each, 31 runs of the
`notes` command (text and JSON), name matching and the cleaning of 47 notes.
`:pilot_brain_routines_parity_test` holds routines to Python's: reading 27 steps, 14 routines and 18
catalogs, 17 "run" matches, 22 steps resolved on an element table, 18 recorded tasks and the handoff hint.
`:pilot_brain_pointer_parity_test` holds the pointer pieces to Python's: 29 client messages and 54
msgpack values byte for byte, 81 server messages decoded or refused with Python's message, 26
gestures, 11 lanes, 48 URLs, 18 hosts and 26 pointer settings. `:pilot_brain_pointer_lane_parity_test`
holds the pointer client to Python's: 720 steps of request pacing, 7 run summaries, 87 frames as
Dexter sees them (cut out, arrow drawn, at every edge) pixel for pixel, the lit area of 14 frames,
18 privacy checks, and 33 whole runs against a scripted dexter-server (done, pressed, impossible,
timeouts, refusals, limits, keepalives, a button exactly at the threshold, a guard tripping mid-run,
a resized window), each recorded five times in
Python and only what every run agreed on kept. The replayed sessions include 9 with the lane on,
7 that turn confirmations off or on, as the app that started the brain or as another client,
and 12 whose replies arrive through Freefall's unreliable transport (repeats, reordering, a restart
that agrees and one that does not, a gap, a break part way) or that its model server cannot read,
and 8 whose done check passes, fails, sits on the threshold or rounds, reads the app's elements
or carries a long claim, with every done question compared word for word, and 17 in Background
or Drive (a click that changes the screen, one that does not, a frame captured before the input,
the same frame again, a frame that arrives after the input but was captured before it (and one captured after), the early done check, the verifier saying not yet until the turns run out, a
refused shortcut, confirmations answered yes and no, a recoverable refusal, the clipboard notice,
an instant command, and a scripted model refused). Which lines got an app response is compared as
a set: when it is reported depends on timing, in Python as here.
`:pilot_brain_modes_parity_test` holds each mode's line rules to Python's: 1,104 `press` lines on
three platforms (refused in Background, in Private Drive), 134 `type` lines around the Windows Drive
limit counted in characters, and which client refusals each mode lets the model work around.
`:pilot_brain_stream_guard_parity_test` holds the stream guard to Python's on 251 chunk sequences
(3,805 chunks), the guard's whole state compared after every chunk.
`:pilot_brain_server_test` holds the owner check to Python's: its signatures match Python's,
strangers (no proof, a wrong token, a replayed or relabelled proof, a bad code) are closed, a
proof is good once, and the confirmations setting reaches the gate only from the app. It also
checks that a line reaches the client while the model is still writing the rest of its reply.
`:pilot_brain_egress_parity_test` holds the allow-list to
Python's on 258 checks and the acting lock to Python's file, permissions
and refusals, with another process holding it. `:pilot_brain_provider_parity_test` holds each adapter to Python's:
for 32 recorded calls (replies, refusals, broken streams, keys echoed in
errors), the same request and the same text or error; plus Python's
reading of provider specs, its base URL checks and its key scrubbing.
Upstream's crates carry their own parity tests against the Python brain's
answers.

**Not yet ported, so refused or not done:**

- Realtime voice models as the typed-task planner (`--provider
  openai-realtime:`, `gemini-live:`): refused by name, as Live mode is
  where they run (see above). The Gemini duplex Live backend
  (`gemini-duplex:`) is refused by name too. (The ChatGPT plan,
  `chatgpt:`/`codex:`, the Vercel gateway and Gemini computer use are
  ported: see above.) No proxy is used.
  The TypeSafe Jev and Nemotron deciders (refused by name).

```sh
bazel run //apps/extensions/atrium/vitruvian-pilot:pilot-brain -- --port 8765
bazel run //apps/extensions/atrium/vitruvian-pilot:pilot-brain -- --provider ollama:gemma4:26b
bazel test //apps/extensions/atrium/vitruvian-pilot:pilot_brain_parity_test \
  //apps/extensions/atrium/vitruvian-pilot:pilot_brain_provider_parity_test \
  //apps/extensions/atrium/vitruvian-pilot:pilot_brain_server_test \
  //apps/extensions/atrium/vitruvian-pilot:freefall_gate_parity_test \
  //apps/extensions/atrium/vitruvian-pilot:freefall_lines_parity_test
bazel run //apps/extensions/atrium/vitruvian-pilot:pilot-brain -- notes add Mail "Sign emails with 'Best, Sam'"
```

**From Freefall 0.3.0 (synced 2026-12-18), as the Python brain does it:**

- A model blip (busy, HTTP 429 or 5xx, a dropped connection) before any
  line of the turn ran: the turn is planned once more after a second, with
  its feedback; a second failure ends the task with what to do next ("Try
  again in a minute or pick another model.").
- A rejected line stops the rest of its reply: the lines after it were
  written as if it ran, so they are skipped and the model is told which.
- Three turns in a row whose every line was refused stop the task as stuck
  instead of using up every turn (public #1226).
- Background: an app the model opens stays behind your windows, and the
  model is told so instead of opening it again; the prompt says the same.
- An instant scroll is done only when the screen shows it moved.
- A blank reply is a failed model call. Lines of the reply already in when a
  failed line interrupts the turn are reported to the model as skipped.
- `session.created` names the brain's speech-to-text (`--stt`, "none": this
  brain transcribes nothing; Pilot turns speech into text on the Mac).
- The typed-text rules are the vendored gate crate's own now (it has every
  part of them): new in them, text spelled in shell escape codes
  (`$'\x73'h -c id`) asks first.
- Gemini: a model that may think gets 2048 tokens of room on top of the
  turn's own, as Gemini counts thinking against the output cap.

## Roadmap

1. **This preview:** prove capture and overlay work inside Atrium.
2. **Rust brain, part 1 (in progress):** upstream's Rust crates vendored and
   tested; dry-run sessions over up to six turns with Freefall's prompt,
   matching the Python brain event for event and prompt for prompt, with
   notes, the task list, inspect, copy and refused commands, planned by real
   models through Freefall's adapters ported to Rust.
3. **Rust brain, part 2:** the rest of the safety gate, then the lines still
   refused (point, drawing).
4. **Pilot drives (in progress):** Freefall's Swift client session connected
   to the Rust brain inside `bin/tool`, with typed tasks in Dry run,
   Background and Drive; next, push-to-talk through Atrium's shortcut surface
   and speech-to-text from Vitruvian Scribe's engine.
5. **Live mode** (realtime voice and screen), which is a preview upstream.
