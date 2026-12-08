# Claude's questions on a Cast display

Status: built and tested on 2026-12-07 against a test Remote helper, then on a real Nest Hub (the
Lake Office display). Ships off: the owner turns the widget on. It started as a spike; the notes
below keep the order things were found in.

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

**Two problems it found, now fixed:**

1. **One tap could approve.** The first prompt was approved by accident, and in the browser one
   click on a dimmed screen both woke it and pressed "Approve, auto mode". Now:
   - **Approve takes two taps** on a display. The first only arms it ("Tap again: Approve…");
     it disarms after 4 seconds. Deny, Decline and the rest stay one tap.
   - **Taps in a card's first 0.8 seconds are ignored**, so a tap meant for the card that just went
     can't land on the one that replaced it.
   - Checked in the browser: one click on the dimmed plan card only armed it (Claude Code kept
     waiting); two clicks approved it; a tap fired the instant a new card appeared was ignored.
2. **45 seconds was too short to fill a form by touch,** and the card vanished as if sent. Now:
   - **A form or link stays open while someone is using the screen.** Any touch, the on-screen
     keyboard included, tells the helper (at most every 15 seconds), and the helper moves the
     deadline to 45 seconds from then, never past its usual two-minute wait. This needs the helper
     change in #6014; with an older helper the window is simply 45 seconds, as before.
   - **The card shows the time left** ("Moves to the Mac in 35 s unless you keep going"), in red in
     the last 15 seconds.
   - **When a question leaves without this screen answering it, the display says why** until
     someone touches the screen: "Time ran out on this screen, so that question moved to the Mac", or "That question
     was answered somewhere else".
   - Checked in the browser against the updated helper: with a touch every 5 seconds a form lasted
     114 seconds instead of 45, then moved to the Mac about 45 seconds after the last touch, and
     the display said so. A prompt answered through the helper (as the phone would) showed
     "answered somewhere else".

### Second run on the real Nest Hub, with the fixes

Same setup (the helper built from #6014's branch). What it showed:

- **One tap on Approve sends nothing.** James tapped Approve exactly once; the helper received
  nothing, and the prompt later expired to the Mac (`ask`). Not a single `allow` came from a single
  tap. The first prompt of the run *was* approved, which takes two taps within 4 seconds, and the
  armed "Tap again" label was not noticed. So the second tap is a real safeguard against a stray or
  waking tap, but someone tapping twice on purpose gets through by design.
- **A full form typed by touch went through:** `accept` with every value, 28 seconds after it was
  sent. That is inside the original 45 seconds, so this run does not prove the hold on the device;
  the browser run (114 seconds) does.
- **New finding: the first 45 seconds also have to cover noticing the question and walking over.**
  One form ran out before James reached the display. The hold starts only at the first touch.
  Fixed both ways, each with a setting:
  - **A longer first window:** the helper's form/link window is now `--form-wait`, 90 seconds by
    default (was 45), set on Remote's settings page in Atrium ("Screen wait for MCP forms and
    links", 10–140 seconds). A follow-up to #6014.
  - **A chime on the display:** "Sound when Claude asks" (DashHub's 23 built-in sounds, default
    "Question", or "No sound") and "Repeat the sound" (never, or every 15, 30 or 60 seconds while
    the question waits and nobody has touched the screen) in the widget's settings.
  - Checked in the browser: with the doorbell set to repeat every 15 seconds, it played when a form
    arrived and 15 seconds later, and stopped at the first touch; the form arrived with a
    90-second window.
  - **On the real Nest Hub the chime is silent.** Third run (2026-12-07, Lake Office display): no
    sound with the page untouched, none after a touch, none with the media volume confirmed up.
    Sound played by the page doesn't reach the Nest Hub's speaker through DashCast. DashHub itself
    assumes it does: its Google Home plugin plays sounds on a display that is showing DashHub
    through the page, because casting audio would close the dashboard. So DashHub's own screen
    sounds are likely silent there too. The chime still works on screens that are a normal browser
    (a tablet, a laptop).
  - **So on a Nest Hub, Vitruvian Speaker announces instead.** A Google Assistant broadcast does
    play on the display while the dashboard stays on screen (checked by hand on the Lake Office
    display). New widget settings: "Announce on a Google display" (a display or speaker's name as
    Vitruvian Speaker lists it; empty means off, the default) and "What to announce" (default
    "Claude has a question for you."). When the Hub sees a new question it runs Speaker's tool,
    `--broadcast-cli --home-only -t <display> -- <text>`, once per new question, never twice at
    once. `--home-only` (Speaker #6025) says it on that one display, by Assistant broadcast, even
    when Speaker's own "Home speakers" output is off; Speaker's quiet hours and snooze still apply.
    With a display named, the Hub keeps checking for questions even with no screen open, since
    DashHub otherwise polls only while someone is looking. If Speaker isn't installed or fails,
    the widget's status says why.
  - Checked end to end (2026-12-07, Hub run with a Speaker built from #6025, "Home speakers" off,
    no screen open): two questions parked a few seconds apart; Speaker's history shows "Claude has
    a question for you." sent to "Lake Office display" for each, at 16:43:42 and 16:43:52. A Hub
    restart announces questions that are still waiting, once.
- **New finding: an 8-second "moved to the Mac" notice was gone before anyone looked.** Fixed: it
  now stays until someone touches the screen or another question arrives (at most 30 minutes).
  Checked in the browser: still showing 15 seconds after a link expired, cleared by one tap.

## The three questions

### 1. Who may answer? (security)

DashHub decides access by the requester's network address: this Mac is admin, registered Cast
displays get control, and every other device gets the "others" setting (none by default, but the
owner can set it to view or control for the whole network).

Approving a Claude tool call is not a dashboard tap, so the answer route is stricter: **only this
Mac, or a screen the owner paired.** An address alone never counts: not the blanket "others"
setting, not a client set to "control", and not a display's address without its key. A view-only
screen sees how many questions wait, not what they say.

**Pairing a screen** works like signing a TV in to a streaming service:

```mermaid
sequenceDiagram
  participant S as Screen (Nest Hub, tablet)
  participant H as Hub server
  participant R as Remote helper
  participant P as Phone
  participant A as Atrium on the Mac
  S->>H: Pair this screen (sends its key)
  H-->>S: code 572 335, good for 2 minutes
  H->>R: POST /v1/hub/pair {screen, code}
  R->>P: "Lake Office display wants to answer Claude: 572 335"
  A->>H: GET /p/claude_questions/screens (admin token)
  P->>R: Allow (or Allow in Atrium's Vitruvian Hub panel)
  H->>R: GET /v1/hub/pair?id=…  → allow
  H-->>S: paired: answers now reach Claude
```

- The screen shows a six-digit code. The owner allows it on the phone (a card from the Remote
  helper, API v1.20) or in Atrium's Vitruvian Hub panel on the Mac ("Screens That Answer Claude",
  with a badge while one waits), after checking the codes match. Matching codes are what stop the
  wrong screen getting paired when two ask at once.
- The name the owner sees comes from Hub ("Lake Office display", or "Screen at 192.168.86.40"),
  never from the screen.
- Which screen is which: a registered Cast display by its address plus its display key (below), so
  it stays paired across recasts and Hub restarts; any other screen by a random key it makes and
  keeps in its browser (`localStorage`), so a tablet stays paired when its address changes.
- On the Mac only Atrium decides, with the Hub's admin token: the routes refuse other programs on
  the Mac and every other device. Pairings are kept in the widget's storage. "Forget" in Atrium
  unpairs a screen; removing a Cast display from Hub unpairs it too.
- Codes last two minutes, at most four screens may wait at once, and a refused screen is told.
  An older helper (no `/v1/hub/pair`) just means the phone isn't asked; Atrium still can.

![A screen showing its pairing code](claude-questions/pair-code-1024x600.jpg)

**The display key** (`upstream/server/dashhub/screen_key.py`, patch 007) is how Hub tells a paired
Cast display from a device that later gets its address: a DHCP lease handed on to a guest's phone,
or someone on the network faking the address.

```mermaid
flowchart LR
  T[Hub admin token<br/>fresh each Atrium start] --> K["key = HMAC(token, display address)"]
  K -- "in the cast address: ?k=…" --> D[Nest Hub page]
  D -- "answer + X-Vitruvian-Screen-Key" --> P{plugin}
  P -- "registered display + right key" --> H[Remote helper]
  P -- "anything else" --> X[403, with a reason on screen]
```

- Hub adds the key to the address it casts (`?k=…`). The widget sends it back with each answer and
  each "still answering" ping.
- The key is an HMAC of the display's address under the Hub's admin token, with its own label. Only
  Hub can make one, a key works for one address only, and it reveals nothing about the token.
- The admin token is made fresh each time Atrium starts Hub, so keys change then too. A display
  showing a page without the right key is reported as "not showing the right page", so Hub recasts
  it with its key by itself. That also covers displays cast before this change: no manual step.
- Removing a display takes its answering away, even if something kept the key.
- Plain DashHub (no admin token) has no keys, and then only this Mac may answer.

Checked live against the test DashHub, with the test helper:

| Request from | DashHub setting | Result |
|---|---|---|
| This Mac (127.0.0.1) | any | reaches the helper |
| Another address (192.168.86.23) | "others" = control | dashboard loads (200); answer refused (403) |
| Same address, registered as a Cast display, no key | "others" = control | refused (403), with the reason as JSON |
| Same, with a wrong key | | refused (403) |
| Same, with its key | | reaches the helper; Claude Code got `deny` |

The Hub's cast status showed that display's address as `http://192.168.86.23:8799/?k=<32 hex>`.

Pairing, checked live the same way (2026-12-07): the pretend display asked to pair and got code
762 049; the screen list refused a request without Atrium's token (403) and listed it with the
token; allowing it there paired it; then a different screen key was refused (403) and the paired
display's answer reached Claude Code. In a browser at 1024×600, "Pair this screen" showed the code
(above), and once allowed the banner went away. (On the first try the allow went to the wrong
waiting screen, because the codes weren't compared: the reason the code is there.)
On the real Nest Hub (Lake Office display, 2026-12-07): Hub cast it with its key, the display's
page came back with the key (cast status "confirmed"), and a permission approved there with two
taps reached Claude Code as `allow`.
`scripts/claude_questions_test.py` holds the same rules as unit tests. Breaking them on purpose
(accepting a display with no key, never marking an unkeyed page, leaving the key out of the cast
address, a key that ignores the address) fails at least one test each (checked).

**What the key does not stop:** the page talks to Hub over plain http, so someone who can read the
home network's traffic can copy a key. And DashCast, the public receiver app that loads Hub's page
on the display, can see the address, key included. Both need someone already able to watch the
network or to change DashCast; a key that worked for one address only is no use outside it.
A tablet or laptop pairs with a key of its own (above), so it needs no display key.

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

- **The announcement uses a released Speaker only once #6025 ships.** An older Speaker refuses
  `--home-only` and the widget's status shows its error.
- **Deny wording:** with no note, the helper tells Claude "Denied from the phone" even when a display answered.
- **Real Claude Code.** Questions came from the helper's test inputs, not a live Claude session.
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
