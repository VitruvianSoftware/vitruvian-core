<!--
  Copyright (c) 2026 VitruvianSoftware
  SPDX-License-Identifier: MIT
-->

# Answer any Claude question from the phone (A2UI)

Status: built, all phases (0–4). Written 2026-12-03.

## In one paragraph

Today the phone can answer one kind of Claude Code question: "may I run this tool?", with
Approve or Deny. Claude also asks multiple-choice questions, asks you to approve a plan, and MCP
servers ask you to fill in small forms. All of those still need you at the Mac. This design sends
every one of them to the phone. The Mac helper turns each question into an A2UI screen
description (plain JSON listing which buttons, choices and text boxes to show). The phone draws
it with its own native controls. What you tap goes back to the helper, which checks it and hands
it to Claude Code as the answer. If nobody answers in time, the normal dialog shows on the Mac,
as it does today.

## What changes for the person using it

| Claude is asking | Today on the phone | After this |
|---|---|---|
| May I run a tool (Bash, Edit, …) | Approve / Deny | Same, drawn the new way |
| A multiple-choice question (`AskUserQuestion`) | Notification only; answer at the Mac | The question, its options as buttons (or checkboxes when several may be picked), and an "Other…" text box |
| Approve a plan (`ExitPlanMode`) | Notification only | The plan text, then **Approve**, or **Keep planning** with an optional note to Claude |
| An MCP server needs details (elicitation) | Nothing | A small form built from what the server asked for: text boxes, switches, pick-lists, then Submit / Decline |

Same single switch as today: "Answer Claude prompts here". On means all four kinds come to the
phone.

## How it works

```mermaid
sequenceDiagram
    participant CC as Claude Code (Mac)
    participant H as Hook command
    participant A as Mac helper
    participant P as Phone
    CC->>H: question as JSON on stdin
    H->>A: POST /v1/claude/questions/ask (loopback, waits)
    A->>A: build an A2UI screen for it
    A-->>P: ntfy "Claude is asking…"
    P->>A: GET /v1/claude/questions
    A->>P: pending questions, each with its A2UI screen
    P->>P: draw it with native controls
    P->>A: POST /v1/claude/questions/answer (what was tapped)
    A->>A: check the answer against the question
    A->>H: the answer
    H->>CC: hook output JSON
```

Nothing new runs on the phone except the screen drawer. The helper already holds questions and
waits for the phone (`permission.rs`); this generalises that queue from "permission" to
"question" and adds a translator in each direction.

### Where the questions come from (Claude Code hooks)

| Kind | Hook | How we answer | Confidence |
|---|---|---|---|
| Tool permission | `PermissionRequest` | `decision.behavior` allow / deny + message (unchanged) | Built and working today |
| Multiple choice | `PermissionRequest` with `tool_name: AskUserQuestion` | allow with `updatedInput` = the original `questions` plus `answers` keyed by question text. A value is one label, a list of labels for multi-select, or any free text ("Other") | **Measured, works** (Phase 0) |
| Plan approval | `PermissionRequest` with `tool_name: ExitPlanMode` | approve = allow **with `updatedInput` = the original input (the `plan`)**, plus `updatedPermissions: [{type: setMode, mode, destination: session}]` to pick the mode Claude carries on in. Keep planning = deny + message; the message becomes Claude's feedback | **Measured, works** (Phase 0). A bare allow without `updatedInput` is ignored |
| MCP form | `Elicitation` | `hookSpecificOutput.action` = accept with `content` keyed by the schema's property names, or decline, or cancel. No output = the normal dialog | **Measured, works** (Phase 0) for `mode: form` |

Sources: Claude Code hooks reference and Agent SDK "user input" guide, then measured on Claude
Code 2.1.336 (the latest on 2026-12-04). See [Phase 0 results](#phase-0-results).

**The toggle installs two hook entries now**, `PermissionRequest` (as today) and `Elicitation`,
both pointing at the same `vitruvian-remote-agent permission-hook` command. The one-switch rule
stands: the feature is on exactly when our `PermissionRequest` entry is in
`~/.claude/settings.json`. The editing rules (only our entries, idempotent, `.bak` first, never
overwrite an unreadable file) apply to both. Turning the feature on adds or repairs both entries;
the API's `forms` field says whether the `Elicitation` one is there. (Built this way rather than
"both or off" because the Mac menu app reads only the `PermissionRequest` entry, and an existing
install would otherwise flip to "off" on update.)

### The A2UI screens

The helper builds one A2UI surface per question, using only the **standard catalog** (Text,
Button, Row, Column, Card, CheckBox, ChoicePicker, TextField, Divider). No custom components and
no web views: the phone can only show what the catalog allows, and runs no code from the Mac.
Component names follow whichever A2UI version the Android library supports when this is built;
the translator is the only code that names them, so a rename touches one file.

| Kind | Screen |
|---|---|
| Permission | Title `Claude wants to: <tool>` (`<asker> wants to: <tool>` when another app sends `asker`, v1.32), project, the `detail` text (as today, at most 4 KiB), Approve / Deny |
| Multiple choice | Per question: its header and text, a ChoicePicker (single or multi), each option's description under it, an "Other…" TextField. One **Send** button for all questions |
| Plan | The plan as text (at most 16 KiB; when cut, a line says "the full plan is on the Mac"). The same choices as the Mac dialog: **Approve, auto mode**, **Approve, I'll approve edits**, and **Keep planning** with a TextField for the note |
| MCP form | The server name and its message. One control per schema property: string → TextField, boolean → CheckBox, enum → ChoicePicker, number/integer → numeric TextField. Required fields marked. Submit / Decline. A schema the translator cannot map (nested objects, arrays of objects) → no phone screen; the helper answers "ask" at once so the Mac dialog shows |
| MCP link (`mode: url`) | The message, the link's host on its own line, the link. **Open link** accepts and opens it in the phone's browser, the only place it opens; **Decline**; **Show it on the Mac**. Accepted only on that tap, never by the helper alone. (Built differently from first planned: see [Phase 3 results](#phase-3-results)) |

Each Button sends an A2UI action with a fixed name: `approve`, `deny`, `answer`, `submit`,
`decline`. Its context is the screen's data model (the picked labels, the typed text).

### The answer check (the helper never trusts the phone)

Before anything reaches Claude Code the helper validates the action against the question it
holds, not against anything the phone sends back about the question:

- The action name must be one the question's kind allows; else `400`, the question stays open.
- Multiple choice: every picked label must be one of that question's options; one label unless
  `multiSelect`; or, instead of labels, "Other" text of at most 1,000 characters (Claude Code
  takes any string as an answer, so the check is ours to make). The `questions` sent back to Claude are
  the helper's stored copy, never the phone's.
- MCP form: every value must match its property's type and enum; required properties present;
  unknown properties dropped; strings at most 4 KiB.
- Deny / keep-planning notes at most 300 characters, as today.

### API changes (Mac helper)

New, next to the existing permission endpoints, same auth rules:

- `POST /v1/claude/questions/ask` (loopback + hook-token). Body = the hook's stdin verbatim.
  The helper reads `hook_event_name` to pick the kind. Same wait (`--permission-wait`, default
  120 s, clamped to [5, 140] s), same 64-question cap, same cancel-on-disconnect. Replies with
  the hook output to print, or `{"decision":"ask"}`.
- `GET /v1/claude/questions` (act tier): `{"enabled", "wait_seconds", "pending":[{id, kind,
  session_id, project, created_at, expires_at, summary, a2ui:[…messages…]}]}`.
- `POST /v1/claude/questions/answer` (act tier): `{"id", "action":{"name","context"}}` → `200 {}`,
  `400` (failed the check, with a one-line reason the phone shows), `404` (gone).

Kept for older phones: `/v1/claude/permission/ask`, `/v1/claude/permissions`,
`/v1/claude/permissions/decide`. They see permission questions only.

**Older phones must not leave Claude waiting.** A phone that can draw A2UI says so when it links:
`"capabilities":["a2ui"]` in the `POST /v1/phone/link` body (new in Phase 1; the link did not
carry a capability list before). Calling `GET /v1/claude/questions` counts too, since only such a
phone calls it. If the linked phone has not said
`a2ui`, the helper answers "ask" at once for every kind except permission, so the Mac dialog
shows straight away instead of after a two-minute wait for a screen nobody can see.

The hook subcommand changes in one way: it posts to `/v1/claude/questions/ask` and prints the
reply's hook output as-is. The "never make Claude Code worse" rule is unchanged: any error, a
timeout, or bad JSON prints nothing and exits 0.

### Screen pairing for Vitruvian Hub (API v1.20)

Vitruvian Hub draws these same screens on Cast displays. A screen may answer only once the person
has allowed it, confirmed like a TV sign-in: the screen shows six digits, Hub calls
`POST /v1/hub/pair`, and the phone gets a `pair` question ("Let a screen answer Claude?", the code,
Allow / Deny). Hub polls `GET /v1/hub/pair?id=…` for the decision and calls
`POST /v1/hub/pair/cancel` if the Mac answered first. The question goes through the same broker
and answer route, but never to Claude Code. Details in `macagent/API.md` (v1.20).

### Phone

- Add `androidx.a2ui.compose` (`compose-runtime`, `compose-ui`; `compose-ui-testing` for tests),
  latest release, through the one-version Maven pin. Built on `1.0.0-alpha03`, which reads A2UI
  **v0.9 only**, so the helper's screens are v0.9 (see [Phase 2 results](#phase-2-results)).
- The Claude screen lists pending questions and draws each one's `a2ui` messages with the
  library's renderer, themed with the Vitruvian design tokens.
- A tapped action is POSTed to `/answer`. A `400` shows its reason under the button and keeps the
  screen; `404` removes it ("answered on the Mac").
- Notifications: the ntfy title says what kind of question it is (`Claude wants to: Bash`,
  `Claude has a question`, `Claude's plan is ready`, `<server> needs details`); the click opens
  the Claude screen, as today.

## Why A2UI rather than four hand-built screens

Four screens could be written by hand, and for four alone that is about the same amount of work.
A2UI wins because of what comes next:

- A new kind of question (a new Claude tool, Codex or Antigravity questions if they ever allow
  answering from a hook) is a translator change on the Mac. The phone needs no release.
- The same renderer is what "modules that each Mac app describes itself" needs, so the second
  feature costs far less.
- The Watch can reuse the same screens later, with a small mapping onto watch controls.

The cost: the Android library is an alpha, so expect API changes. Two things contain that. The
translator is the only Mac code that knows A2UI names, and the phone uses the library's renderer
behind one composable, so swapping it for a hand-written renderer of the same nine components is
a contained job if the library stalls.

## Build order

Each phase ships on its own and leaves things working.

0. **Measure the unknowns.** Done 2026-12-04: all four kinds can be answered from a hook. See
   [Phase 0 results](#phase-0-results).
1. **Mac helper.** Done 2026-12-04; see [Phase 1 results](#phase-1-results). First, stop
   forwarding `AskUserQuestion` and `ExitPlanMode` as plain permission questions (see Phase 0,
   finding 2). Then the question queue, the translator, the answer check, the new endpoints, the
   second hook entry, the `a2ui` capability gate. Golden-file tests: one hook input per kind in,
   the exact A2UI messages out; answer-check tests for every rejection above; a test that a
   phone without `a2ui` gets "ask" at once.
2. **Phone:** the renderer behind the Claude screen, for permission questions first (proves the
   pipe end to end against something that works today), then multiple choice and plans.
   Compose UI tests draw each golden screen and tap through it.
3. **MCP forms**, then URL elicitations. Forms shipped with Phase 2; links done 2026-12-07, see
   [Phase 3 results](#phase-3-results).
4. Done 2026-12-07 (see [Phase 4 results](#phase-4-results)). After one release with both paths, the hand-built Approve / Deny card is removed; the old
   endpoints stay for older phones.

## Phase 0 results

Measured 2026-12-04 on Claude Code **2.1.336** (the latest), interactive sessions, model Sonnet
5.5. Method: a throwaway session started with `--setting-sources local`, an extra `--settings`
file that points `PermissionRequest`, `PreToolUse` and `Elicitation` at a logging script, and a
tiny stdio MCP server whose one tool sends `elicitation/create`. The script logged every hook
input and replied from a table, so each row below is one scripted reply and what Claude did next.

| Test | Hook reply | What happened |
|---|---|---|
| One question, two options | allow, `updatedInput` = original `questions` + `answers: {"Which colour do you prefer?": "Blue"}` | No dialog. Claude received "Blue". The transcript shows "Allowed by PermissionRequest hook" |
| Two questions in one call, the first multi-select | `answers` = `["Tea","Juice"]` and `"Something purple and fizzy"` (not an option) | No dialog. Claude received "Tea, Juice" and the free text verbatim |
| Multiple choice, bare allow (no `answers`) | allow, no `updatedInput` | **The normal dialog showed on the Mac anyway.** This is what Remote's current Approve button does today: nothing harmful, but nothing useful |
| Multiple choice, no reply | nothing printed | The normal dialog showed (the fallback works) |
| Plan, keep planning | deny, message "Keep planning: add a step that also creates NOTES.md containing the word PINEAPPLE." | No dialog. Claude saw the message as an error, rewrote the plan to add NOTES.md, and called `ExitPlanMode` again |
| Plan, bare allow | allow, no `updatedInput` (also tried with `setMode`) | **Ignored: the normal plan dialog showed.** |
| Plan, allow with the plan echoed | allow, `updatedInput` = the original `tool_input` | No dialog. Claude left plan mode in the default mode and asked on the Mac before writing the file |
| Plan, allow + mode | as above, plus `updatedPermissions: [{type: setMode, mode: acceptEdits, destination: session}]` | No dialog. Claude switched to accept-edits and wrote the file without asking |
| MCP form | `Elicitation`, accept with `content: {name: "Ada", color: "blue", ok: true}` | No dialog. The MCP server received exactly that content |

What the hooks send, for the Phase 1 golden files:

- `AskUserQuestion` `tool_input`: `{"questions":[{"question","header","options":[{"label","description"}],"multiSelect"}]}`.
- `ExitPlanMode` `tool_input`: `{"plan": "<markdown>"}`.
- `Elicitation`: `mcp_server_name`, `message`, `mode` (`form` here), `requested_schema` (a JSON
  Schema object: `properties` with `type`, `title`, optional `enum`, plus `required`), and the
  usual `session_id`, `cwd`, `transcript_path`, `prompt_id`. `url` and `elicitation_id` were
  absent for a form request.
- `PermissionRequest` also carries `permission_mode` (`plan`, `default`, …).

Two findings that change the design's emphasis:

1. **Auto mode is now Claude Code's default.** In it, ordinary tool calls (our MCP tool included)
   ran with no permission prompt, so the existing Approve/Deny feature fires much less than when
   it was built. Multiple-choice questions and plan approval still always stop and ask, so they
   are now the main reason to have the phone answer at all.
2. **Today's phone already receives these questions and can't answer them.** Remote's hook
   forwards `AskUserQuestion` and `ExitPlanMode` as "Claude wants to: AskUserQuestion" with
   Approve/Deny. Approve does nothing (the Mac dialog shows anyway, after the wait); Deny hands
   Claude a refusal instead of an answer. Phase 1 fixes this first: until the phone can draw them, the
   helper answers "ask" at once for these two tools, so the Mac dialog shows straight away.

Not measured: `mode: url` elicitations, decline and cancel replies, and `setMode` values other
than `acceptEdits`. Phase 1's tests cover them.

## Phase 1 results

Built 2026-12-04 in the Mac helper: `a2ui.rs` (the screens, the only code that names A2UI),
`questions.rs` (the queue, the parsing of each hook input, the answer check, the endpoints), the
`Elicitation` hook entry, and the `a2ui` capability. The API is in
[the Mac Agent API, v1.13](../macagent/API.md).

**Checked end to end** on Claude Code 2.1.336 (Sonnet 5.5): a second copy of the helper on another
port, Claude Code's hooks pointed at it with `--agent-url`, and a script standing in for the
phone (`GET /v1/claude/questions`, then `POST …/answer`).

| Test | Phone sent | What Claude did |
|---|---|---|
| Two questions, one multi-select | first a reply missing question 2 (refused, `400`), then `Red` and `Tea`, `Water` | Received "Red / Tea, Water"; the transcript says "Allowed by PermissionRequest hook" |
| Plan, approve in auto mode | `approve`, `mode: auto` | Switched to auto mode and wrote the file without asking. **`setMode: auto` works** (Phase 0 had only measured `acceptEdits`) |
| Plan, keep planning, then approve with manual edits | `deny` with a note, then `approve`, `mode: default` | Revised the plan to include the note; after approval asked before each edit. Those edit prompts also reached the phone as permission questions and were approved from it |
| MCP form | first without the required name (refused), then name, colour, checkbox | The MCP server received exactly `{"name":"Ada","color":"blue","ok":true}` |
| MCP form, decline | `decline` | The MCP server received `{"action":"decline"}` (not measured in Phase 0) |
| No A2UI phone | (nothing) | The Mac dialog showed within about 2 s and no hook process was left waiting |

What we learned:

- **The Mac dialog stays open while the phone has the question**, for permission prompts,
  multiple-choice questions and plans. Claude Code shows its own dialog as soon as the hook starts
  and closes it when the hook answers, so the Mac and the phone race and either can answer.
  Checked directly: with a question parked on the helper and the hook still waiting, the dialog
  was on screen. So these never delay the Mac, and the `a2ui` capability is remembered after the
  phone's link drops on purpose: a phone that is away with the app closed still gets the
  notification and can answer.
- **MCP forms do delay the Mac, so their phone window is short.** Measured afterwards
  (2026-12-04): for `Elicitation`, Claude Code waits for the hook first and shows "running
  Elicitation hook"; the Mac form appears only once the hook replies. So a form now waits for the
  phone at most 20 seconds (`FORM_PHONE_WAIT`, or `--permission-wait` if shorter; raised to 45
  seconds on 2026-12-07); the other kinds
  keep the full wait, because the Mac dialog is up anyway. Checked live: with a phone present that
  did not answer, the Mac form appeared 20 seconds after the phone got it.
- **Fixed: an answer given on the Mac now clears the phone's copy** (v1.14 of the helper API).
  Phase 1 first left it in `GET /v1/claude/questions` until the deadline, and an answer from the
  phone then did nothing; the old permission prompts had the same gap. Measured on Claude Code
  2.1.336:

  | On the Mac | The waiting hook | What follows |
  |---|---|---|
  | Approve, or answer the question | Left running until its timeout | `PostToolUse` (or `PostToolUseFailure`), same call, `answers` added for a question |
  | No, or Escape | Killed | Nothing (the turn is interrupted; no idle notice either) |

  `PermissionRequest` carries no `tool_use_id`, so the helper matches a finished call by session,
  tool and input. The hook now also runs on `PostToolUse` and `PostToolUseFailure` and reports the
  call to `POST /v1/claude/questions/settled`; a killed hook closes its connection, which the
  helper already treated as "drop it". The helper adds the new entries itself at start for an
  install that has the switch on. Checked live: after a Mac approve, a Mac answer and a Mac "No",
  the question left the phone's list within half a second, and a phone approve still worked.
- **Two older bugs had switched the existing permission feature off entirely** since the Rust port
  of the helper (#3964, 2026-10-26): the hook posted to port 9949 while the helper listens on
  7411, and the helper answered `/permission/decide` while the phone calls `/permissions/decide`.
  Fixed separately (#5874).

Left for later phases, as planned: the phone's renderer (Phase 2), and URL elicitations' "Open
link" (Phase 3; today they get the Mac dialog). Golden files: `macagent/testdata/questions/`.

## Phase 2 results

Built 2026-12-06 in the phone app. `a2ui/VitruvianA2ui.kt` draws each A2UI component with a
design-system control (Text, Column, Row, Card, Divider, Button, TextField, CheckBox,
ChoicePicker; the rest of the catalog says the Mac shows it). `a2ui/ClaudeQuestionCard.kt` is
the one composable that touches the library. `state/ClaudeQuestions.kt` reads the list and
writes the answer, plain Kotlin so the JVM tests reach it. The phone announces
`"capabilities":["a2ui"]` on its link.

**The library reads A2UI v0.9, not v1.0.** `androidx.a2ui` 1.0.0-alpha03, the latest, says v1.0
support "is planned". As this design intended, the helper's screen builder follows the library:
its messages are now v0.9. The components and buttons are identical; four things differ: the
`"version"` string, the catalog id, bindings are `{"path": …}` rather than `{"@path": …}`, and
the starting data comes as its own `updateDataModel` message instead of inside `createSurface`.
No phone read the v1.0 screens, so nothing broke. When the library reads v1.0, the switch back
is `a2ui.rs` and the goldens.

**Checked on the foldable emulator** (Android 17, emulator 37.3.10) against a second helper,
with the hook fed the golden inputs:

| Kind | Did on the phone | Claude Code would get |
|---|---|---|
| Permission | Approve | `allow` |
| Multiple choice | Sent with question 2 empty (the phone showed "question 2 has no answer"), then Juice, Blue | `answers`: `["Juice"]`, `"Blue"` |
| Plan | Keep planning with a typed note; another, Approve in auto mode | deny with the note; allow with the plan and `setMode: auto` |
| MCP form | Submit without the name ("Name is required"), then name, Production, the checkbox | `accept`, `{"name":"web","env":"prod","confirm":true}` |
| Any | Hook killed, as a Mac answer does | The card left within a poll |

Folded, unfolded and tabletop all draw the screens.

What we learned:

- **A2UI disposes of a screen when its message loop stops.** A loop tied to the card lost the
  screen whenever the card left the composition, and a posture change rebuilds the activity,
  so tabletop showed only the summary line. The loops now live as long as the Mac holds the
  question, which also keeps typed answers when the person leaves the screen.
- **Question ids were reused after a helper restart.** Each run counted from 1, so a new `p-3`
  could meet a phone still holding the old `p-3`: it drew the old screen, and an Approve on it
  approved the new, unseen request (found in review). Ids now start at the run's start time in
  milliseconds, and the phone also rebuilds a screen whose content changed under the same id.
- **A2UI v0.9's TextField has no placeholder,** so an MCP field's description was dropped. The
  helper now puts it under the field as a caption.
- **The off-device JSON reader is a stub.** The library's ready-made parser uses
  `android.util.JsonReader`; the JVM test plugs a small reader into the library's own parser,
  so the goldens are checked by the library's real parsing and version check.
- **20 seconds was tight for a form on a phone, so it is now 45.** A script filling three
  controls took 6–13 seconds of the 20; a person who also has to notice the notification would
  often miss it. Raised to 45 seconds on 2026-12-07 (helper API v1.18); the Mac form waits that
  long when the phone doesn't answer.
  On a real Nest Hub even 45 seconds ran out, once before anyone reached the display and once
  while typing one form by touch. v1.19 lets a screen say someone is still answering, and v1.23 makes
  the window `--form-wait`, 90 seconds by default and settable in Remote's settings. Each ping moves
  the deadline one window on, never past `--permission-wait` (120 seconds by default).
- **The repo's vulnerability scan does not read `maven_install.json`.** The seven new artifacts
  were checked against OSV directly (no advisories).

Left for later, then done in Phase 4: removing the v1.6 card once one release has carried both (Phase 4; it still shows for helpers older than v1.13).

## Phase 3 results

Built 2026-12-07: MCP link requests (`Elicitation`, `mode: url`) reach the phone.

**Measured first** (Claude Code 2.1.337, a stand-in MCP server asking to open a page that logs
every visit):

| Who answers | The link opens | Then |
|---|---|---|
| The Mac dialog: Accept | On the Mac (the page logged a Mac browser) | A "waiting for the server to confirm completion" dialog stays until the server confirms or it is skipped |
| The hook: `accept` | Nowhere (no visit) | Nothing more on the Mac; the server gets `accept` |
| The hook: no output | — | The Mac's own dialog, as for forms, only once the hook replies |

The hook input carries `mcp_server_name`, `message`, `mode: url`, `url` and `elicitation_id`.

**So the plan changed.** It said the phone would open the link and then answer "ask", leaving
completion to the Mac. Measured, that would open the link twice (on the phone, then again on
the Mac when Accept is pressed there) and leave the Mac waiting. Instead **Open link** answers
`accept`, and the phone opens the page, so it opens once, where the person is. The rule this
design set still holds: the helper never accepts on its own, only on a person's tap. **Show it
on the Mac** returns no output, so the Mac's dialog appears at once; **Decline** declines.

The screen shows the link's host on its own line before the full link (cut at 300 characters),
so the person sees where it goes. The helper only sends `https://` and `http://` links with a
host and no user name in them (`bank.example@evil.example` hides the real host), and only when
the host is plain ASCII with no escapes (a Cyrillic "а" makes `pаypal.com` look genuine);
anything else stays on the Mac. The phone opens the link from the helper's reply to its answer
(`{"open_url": …}`), the helper's own copy, never from the screen, and checks the scheme again.
A link request uses the forms' 20-second phone window, since the Mac's dialog waits for the hook.

**Checked on the foldable emulator** with real Claude Code and a second helper: Open link
(Claude got `accept`, no Mac dialog, and the phone started Chrome with exactly the link);
Decline (`decline`); Show it on the Mac (the Mac dialog was up straight away). Chrome on a fresh
emulator stops at its own welcome screen, so the page itself was not loaded there; the request
that opened Chrome carried the link.

## Phase 4 results

Done 2026-12-07, after 0.1.64 shipped with both paths. The phone's hand-built v1.6 Approve /
Deny card is gone, with its state and the v1.6 list and decide calls; permission prompts are
drawn from the helper's screen like every other kind. A phone paired with a helper older than
v1.13 says "Update the Mac helper to answer Claude prompts here." and asks again about once a
minute, so an update is noticed without a restart. The helper keeps the v1.6 endpoints
(`/v1/claude/permission/ask`, `/v1/claude/permissions`, `/v1/claude/permissions/decide`) for
older phones.

Checked on the foldable emulator: against a helper built from before Phase 1 the section showed
the update line; after switching to the current helper it noticed within a minute, a permission
prompt arrived as a card, and Approve sent `allow`.

## Not in scope

- Answering anything for Antigravity or Codex: their CLIs do not let a hook answer a prompt today
  (see v1.7 in the Mac Agent API).
- Questions about anything other than the current hook payload: the phone never browses the
  transcript.
- Auto-answering. Every answer is a person's tap.
