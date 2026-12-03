<!--
  Copyright (c) 2026 VitruvianSoftware
  SPDX-License-Identifier: MIT
-->

# Answer any Claude question from the phone (A2UI)

Status: design, not built. Written 2026-12-03.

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
| Multiple choice | `PermissionRequest` with `tool_name: AskUserQuestion` | allow with `updatedInput` = the original `questions` plus `answers` (keyed by question text; a label, or a list of labels for multi-select) and optional free-text `response` | **Not yet proven.** The `answers` shape is documented for the Agent SDK's `canUseTool`; that the CLI hook fires for this tool and honours the same shape is not documented. Phase 0 measures it |
| Plan approval | `PermissionRequest` with `tool_name: ExitPlanMode` | allow = approve; deny + message = keep planning, the message becomes Claude's feedback | **Not yet proven.** Docs say a hook allow skips the prompt; what deny's message does for this tool is not documented. Phase 0 measures it |
| MCP form | `Elicitation` | `hookSpecificOutput.action` = accept with `content` keyed by the schema's property names, or decline, or cancel. No output = the normal dialog | Documented in the hooks reference |

Sources: Claude Code hooks reference and Agent SDK "user input" guide, read against Claude Code
2.1.331 (2.1.335 is the latest; Phase 0 runs on the latest).

**The toggle installs two hook entries now**, `PermissionRequest` (as today) and `Elicitation`,
both pointing at the same `vitruvian-remote-agent permission-hook` command. The one-switch rule
stands: the feature is on exactly when our entries are in `~/.claude/settings.json`. The editing
rules (only our entries, idempotent, `.bak` first, never overwrite an unreadable file) apply to
both. "On" in the API means both entries are present; one present and one missing reads as off,
and turning it on repairs it.

### The A2UI screens

The helper builds one A2UI surface per question, using only the **standard catalog** (Text,
Button, Row, Column, Card, CheckBox, ChoicePicker, TextField, Divider). No custom components and
no web views: the phone can only show what the catalog allows, and runs no code from the Mac.
Component names follow whichever A2UI version the Android library supports when this is built;
the translator is the only code that names them, so a rename touches one file.

| Kind | Screen |
|---|---|
| Permission | Title `Claude wants to: <tool>`, project, the `detail` text (as today, at most 4 KiB), Approve / Deny |
| Multiple choice | Per question: its header and text, a ChoicePicker (single or multi), each option's description under it, an "Other…" TextField. One **Send** button for all questions |
| Plan | The plan as text (at most 16 KiB; when cut, a line says "the full plan is on the Mac"), **Approve**, **Keep planning**, a TextField for the note |
| MCP form | The server name and its message. One control per schema property: string → TextField, boolean → CheckBox, enum → ChoicePicker, number/integer → numeric TextField. Required fields marked. Submit / Decline. A schema the translator cannot map (nested objects, arrays of objects) → no phone screen; the helper answers "ask" at once so the Mac dialog shows |
| MCP link (`mode: url`) | The message and the host of the link. **Open link** opens it in the phone's browser; the helper then answers "ask" so the Mac still owns completion. We never auto-accept a URL elicitation |

Each Button sends an A2UI action with a fixed name: `approve`, `deny`, `answer`, `submit`,
`decline`. Its context is the screen's data model (the picked labels, the typed text).

### The answer check (the helper never trusts the phone)

Before anything reaches Claude Code the helper validates the action against the question it
holds, not against anything the phone sends back about the question:

- The action name must be one the question's kind allows; else `400`, the question stays open.
- Multiple choice: every picked label must be one of that question's options; one label unless
  `multiSelect`; "Other" text at most 1,000 characters. The `questions` sent back to Claude are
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

**Older phones must not leave Claude waiting.** The phone link already reports what the phone
supports; a phone that can draw A2UI adds `a2ui` to that list. If the linked phone has not said
`a2ui`, the helper answers "ask" at once for every kind except permission, so the Mac dialog
shows straight away instead of after a two-minute wait for a screen nobody can see.

The hook subcommand changes in one way: it posts to `/v1/claude/questions/ask` and prints the
reply's hook output as-is. The "never make Claude Code worse" rule is unchanged: any error, a
timeout, or bad JSON prints nothing and exits 0.

### Phone

- Add `androidx.a2ui.compose` (`compose-runtime`, `compose-ui`; `compose-ui-testing` for tests),
  latest release, through the one-version Maven pin. At the time of writing it is
  `1.0.0-alpha01`.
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

0. **Measure the unknowns** on the latest Claude Code: does `PermissionRequest` fire for
   `AskUserQuestion` and `ExitPlanMode`; does allow with `answers` in `updatedInput` answer the
   question; what does deny's message do for `ExitPlanMode`; does `Elicitation` fire for a test
   MCP server. Record versions and results here. **If the CLI does not let a hook answer
   `AskUserQuestion` or `ExitPlanMode`, those rows are dropped and the design ships with
   permission + MCP forms only.** No guessing past this step.
1. **Mac helper:** the question queue, the translator, the answer check, the new endpoints, the
   second hook entry, the `a2ui` capability gate. Golden-file tests: one hook input per kind in,
   the exact A2UI messages out; answer-check tests for every rejection above; a test that a
   phone without `a2ui` gets "ask" at once.
2. **Phone:** the renderer behind the Claude screen, for permission questions first (proves the
   pipe end to end against something that works today), then multiple choice and plans.
   Compose UI tests draw each golden screen and tap through it.
3. **MCP forms**, then URL elicitations.
4. After one release with both paths, the hand-built Approve / Deny card is removed; the old
   endpoints stay for older phones.

## Not in scope

- Answering anything for Antigravity or Codex: their CLIs do not let a hook answer a prompt today
  (see v1.7 in the Mac Agent API).
- Questions about anything other than the current hook payload: the phone never browses the
  transcript.
- Auto-answering. Every answer is a person's tap.
