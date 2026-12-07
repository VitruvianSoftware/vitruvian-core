# Claude's questions on a Cast display (spike)

Status: spike, built and tested on 2026-12-07 against a test Remote helper, then on a real Nest Hub
(the Lake Office display).

**Verdict: it works, and it is worth keeping.** A Nest Hub can show and answer every kind of
Claude Code question the phone can: tool permissions, multiple-choice questions, plans and MCP
forms. It draws the same A2UI screens the Vitruvian Remote helper already builds for the phone, so
there is one source of questions and whichever screen answers first wins. MCP link requests show
too, but a display can't open a web page, so for those it offers "Show it on the Mac" or "Decline".

```mermaid
flowchart LR
  CC[Claude Code] -- hook --> H[Remote helper]
  H -- A2UI screens --> P[Phone]
  H -- A2UI screens --> HUB[Hub server on the Mac]
  HUB -- state --> D[Nest Hub]
  D -- tap --> HUB -- answer --> H -- reply --> CC
```

## How it fits

- **One new DashHub plugin, nothing changed in DashHub.** `upstream/plugins/claude_questions/` is
  only added files (listed as `added` in `local-changes.tsv`), so the weekly upstream sync never
  conflicts with it. It is off until turned on (`opt_in`).
- **No second Claude hook.** DashHub ships its own agents plugin with its own Claude Code hook
  (permissions, choices and plans, no MCP forms). Vitruvian Hub keeps that hook off, and this
  plugin doesn't add one: it reads the helper's question list, the same one the phone reads.
- **Hub → helper:** every 2 seconds while a screen is open, the Hub server calls the helper on
  `127.0.0.1` with the helper's pairing token, read from `ToolData/dev.vitruvian.remote/config/token`
  (Atrium's copy) or `~/.config/vitruvian-remote-agent/token`. The token stays in the Hub
  process; screens never see it. Only a loopback helper address is accepted.
- **Drawing:** Google's A2UI core (`@a2ui/web_core` 0.17.0) reads and checks the helper's v0.9
  messages, holds what the fields write and resolves each button's answer. The widget draws the
  nine components the helper uses with DashHub's own controls, so a text field opens DashHub's
  on-screen keyboard on a display. Google's Lit renderer was not used: it draws plain browser
  inputs, which get no keyboard on a Cast device.

## On a real Nest Hub

The test Hub from this branch cast to the Lake Office display (the real Hub's cast to it was stopped
first, so the two did not fight over it), with questions from the test helper. James answered on
the display:

| Test | What Claude Code got |
|---|---|
| Permission, tapped Approve (by accident) | `allow` |
| Permission, typed a note on DashHub's on-screen keyboard, Deny | `deny`, message "Some note" |
| MCP form, everything filled in | `ask`: the 45 s ran out before Submit, and the card vanished, which looked like it had gone |
| MCP form, only the name typed, Submit | `accept`, 30 s after it was sent |
| Two-question choice, scrolled inside the card, Send | `answers`: `["Tea"]`, `"Blue"` |

**Two problems it found, both to fix before this ships:**

1. **One tap can approve.** The first prompt was approved by accident. In the browser test, one
   click on a dimmed screen both woke it and pressed "Approve, auto mode", so the tap that wakes a
   display can press whatever is under it. Whether the Nest Hub was dimmed at that moment is not
   known. Approve needs to be harder to hit by accident on a display, for example by ignoring taps
   while the screen wakes, or asking to hold or confirm.
2. **45 seconds is too short to fill a form by touch.** Typing on the on-screen keyboard is slow;
   one field took about 30 s. Worse, when time runs out the card just disappears, so it looks as if
   Submit worked. A display needs either a longer window for forms (the helper decides it) or a
   clear "this moved to the Mac" message when a question expires on screen.

## The three questions

### 1. Who may answer? (security)

DashHub decides access by the requester's network address: this Mac is admin, registered Cast
displays get control, and every other device gets the "others" setting (none by default, but the
owner can set it to view or control for the whole network).

Approving a Claude tool call is not a dashboard tap, so the answer route is stricter: **only this
Mac, a registered Cast display, or a client the owner set to "control" by name**. The blanket
"others" setting never counts, even at control. A view-only screen sees how many questions wait,
not what they say.

Checked live against the test DashHub:

| Request from | DashHub setting | Result |
|---|---|---|
| This Mac (127.0.0.1) | any | reaches the helper |
| Another address (192.168.86.23) | "others" = control | dashboard loads (200); answer refused (403) |
| Same address, registered as a Cast display | "others" = none | reaches the helper |

`scripts/claude_questions_test.py` holds the same rules as unit tests; making the blanket setting
count fails two of them (checked).

**What this does not stop:** someone on the home network who spoofs a Cast display's address.
That weakness is DashHub's whole access model (the same spoof already controls music, lights and
everything else on the dashboard), but approving tool calls raises the stakes. A per-display
token would close it. It is not in the spike because the token would have to travel in the Cast
URL, which DashCast (the public receiver app that loads Hub's page) can read, and adding it means
patching DashHub's `cast.py`. **Recommended before this ships to anyone but us.**

### 2. Touch and typing

- **Touch works:** buttons, choices and checkboxes answered correctly in every test.
- **Typing works, through DashHub's own keyboard.** DashHub switches its `TextField` to an
  on-screen keyboard on a Cast device (`CrKey` or `Fuchsia` in the user agent). Confirmed on the
  real Nest Hub: a note typed there reached Claude Code.

![DashHub's on-screen keyboard at 1024×600](claude-questions/keyboard-1024x600.jpg)

### 3. Fit at Nest Hub sizes

Permission, plan, form and link screens fit a 1024×600 Nest Hub without scrolling. A choice
question with two questions scrolls. Everything fits at 1280×800 (Nest Hub Max).

| | |
|---|---|
| ![Permission at 1280×800](claude-questions/permission-1280x800.jpg) | ![Plan at 1024×600](claude-questions/plan-1024x600.jpg) |
| ![Form at 1024×600](claude-questions/form-1024x600.jpg) | ![Choice at 1024×600](claude-questions/choice-1024x600.jpg) |
| ![Link at 1024×600, Open link refused](claude-questions/link-1024x600.jpg) | |

## What was tested end to end

Each question was parked in a test helper (`127.0.0.1:7499`, scratch config) through its hook
endpoint with the golden inputs from `macagent/testdata/questions/`. It was answered on the test
DashHub's display page, and the reply Claude Code would get was read back:

| Kind | Answer on the display | What Claude Code got |
|---|---|---|
| permission | Deny with a typed note | `deny`, message "Use make clean instead" |
| permission | Approve | `allow` |
| choice | Tea + Juice, Blue | `answers`: `["Tea","Juice"]`, `"Blue"` |
| plan | Approve, auto mode | `allow` plus `setMode: auto` for the session |
| plan | Keep planning | `deny`, "Keep planning" |
| form | Name, Production, 3, checkbox | `accept` `{"name":"api-gateway","env":"prod","replicas":3,"confirm":true}` |
| form | Decline | `decline` |
| form | none, for 45 s | `ask`: the Mac form shows (the helper's form window) |
| link | Open link | refused on the display with a reason; the question stays open |
| link | Show it on the Mac | `ask` |

## Findings worth knowing

1. **A2UI's web core breaks under the repo's zod.** A workspace override (`"zod@3": "^4.6.7"`,
   #4496) gives every zod 3 user zod 4, because zod 3 has no fix for GHSA-mrhx-c7xc-m3w5. The
   A2UI core is written against zod 3 internals, so under zod 4 its resolver never recognises
   child components: every screen drew as a column of "Shown on the Mac". The bundle now points
   the core's `zod` imports at the zod 3 API that zod 4 still ships (`zod/v3`), the stopgap
   upstream proposes (a2ui-project/a2ui#4192; bug a2ui-project/a2ui#3812, both open). Remove it
   when a release supports zod 4.
2. **The core is big for a widget.** About 515 KB minified (it was 966 KB while zod 3 and 4 were
   both inside), mostly zod. It loads only when the widget is on, from the Mac over the home
   network. A hand-written reader for the nine components the helper uses would be a few KB, at
   the cost of following the A2UI spec by hand.
3. **A2UI has moved on to v1.0 for the web.** `@a2ui/web_core` reads v1.0 and v0.9; Google's
   Android library (`androidx.a2ui` 1.0.0-alpha03) still reads only v0.9. The helper stays on v0.9
   until the Android library moves.
4. **Under Atrium the helper's token isn't in `~/.config`.** Atrium starts the helper with
   `--config-dir ToolData/dev.vitruvian.remote/config`, so the plugin looks there first.
5. **The installed Hub runtime on this Mac predates today's DashHub sync** (#6001), which added
   the `quickjs` Python package. The test used a fresh environment from
   `python/requirements-arm64.lock`; an installed Hub picks the new package up when it updates.
6. **DashHub's `.key` button fills its whole tile** (`position: absolute; inset: 0`). Inside a card
   the widget sets it back to normal flow, or every button covers the card.

## Not done

- **The two problems the real Nest Hub found** (accidental approve, the 45 s form window).
- **Real Claude Code.** Questions came from the helper's test inputs, not a live Claude session.
- **The per-display token** (see question 1).
- **A narrower helper token.** The Hub server holds the helper's full pairing token, which can
  also run commands and take screenshots through other endpoints. A token limited to Claude
  questions would be better, and needs a helper change.
- **Locales:** English only (`locales/en.json`).

## Files

- `upstream/plugins/claude_questions/plugin.py`: polling the helper, the answer route, access rule.
- `upstream/plugins/claude_questions/widget.js`, `widget.css`: drawing the screens.
- `upstream/plugins/claude_questions/a2ui-core.js`: generated by
  `bazel run //apps/extensions/atrium/vitruvian-hub:update_a2ui_bundle` from `a2ui/`; a diff test
  fails when it drifts.
- `scripts/claude_questions_test.py`: unit tests (`bazel test //apps/extensions/atrium/vitruvian-hub:claude_questions_test`).
