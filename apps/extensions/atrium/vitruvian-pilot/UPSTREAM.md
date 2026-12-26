# Upstream Tracking — Freefall

## Primary Upstream (`upstream/`)

- **Upstream repository:** https://github.com/walidboulanouar/freefall
- **License:** MIT (Copyright (c) 2026 Freefall contributors)
- **Pinned commit:** `d39501b304e91aaad5c1e28ef16f0a8408ca9446` (2026-12-26, `Fewer needless confirmations for typed lines in editors and address bars, steadier tests`, Freefall 0.3.1 and after)
- **Pinned tree:** `331436796b8e73908d941b8dad57a640ffa8d914`
- **Last synced:** `2026-12-26`

### What Freefall is, and what Pilot keeps

Freefall is a voice and screen agent: a **brain** (Python) plans, and a
**client** per OS captures the screen, reads accessibility, draws a companion
overlay and posts input. They talk over one local WebSocket whose contract is
written down as JSON Schema in `protocol/freefall-protocol.v1.json`, with tests
on both sides.

Pilot keeps the macOS client and replaces the rest:

| Upstream part | Pilot |
|---|---|
| `app/Sources/FreefallCore/`, `app/Sources/FreefallClient/` (Swift client) | **Vendored and compiled as is** into `bin/tool` (`BUILD`: `:FreefallCore`, `:FreefallClient`) |
| `protocol/` (client-brain contract) | **Vendored**; shipped beside `bin/tool`; the Rust brain will be held to it |
| `app/Sources/FreefallApp/` (menu-bar shell, onboarding, Keychain, updater) | Excluded: Atrium's island, settings and extension catalog do this |
| `src/freefall/` (Python brain) | Excluded: being replaced by a Rust brain behind the same protocol |
| `tests/` (Python brain tests) | Excluded, but watched: the parity reference for the Rust brain |
| `clients/protocol/`, `clients/brain/{pycompat,gate,lines}/` (upstream's own start on a Rust brain) | **Vendored and built as is** (`BUILD`: `:freefall_protocol`, `:freefall_pycompat`, `:freefall_lines`, `:freefall_gate`), with their parity tests against the Python brain's answers |
| `clients/core/`, `clients/windows/`, `clients/linux/` (Rust Windows/Linux clients) | Excluded: Pilot is an Atrium (macOS) extension |
| `assets/`, `app/Resources/` (logos, icons, GIFs) | Strictly excluded (brand) |

### Vendored Tree (`upstream/`)

- `upstream/LICENSE` — upstream MIT license notice
- `upstream/app/Sources/FreefallCore/**` — protocol types, parser, mapping, safety
- `upstream/app/Sources/FreefallClient/**` — capture, accessibility, input, overlay
- `upstream/protocol/**` — the client-brain wire contract (JSON Schema) and its README
- `upstream/clients/protocol/**` — the wire contract as Rust types
- `upstream/clients/brain/pycompat/**` — Python's text and regex semantics in Rust
- `upstream/clients/brain/lines/**` — the command line grammar, with its parity fixture (6.3 MB)
- `upstream/clients/brain/gate/**` — the safety gate's rules, with its parity fixtures (6.3 MB)

The two large fixtures are the Python brain's recorded answers to every input
its test suite feeds the parser and the gate. They are the reference the Rust
code is held to, so they are vendored, not fetched.

Every other upstream path is excluded and recorded in `local-changes.tsv`.

### Local patches

Each is a numbered, env-gated patch under `patches/` with its rows in
`local-changes.tsv`; without its environment variable upstream behaves as it
does upstream. They apply in number order to the pinned commit and together
give the vendored Swift and protocol files.

- **001, `patches/001-brand-name-env.patch`:** text a person sees or hears
  (overlay announcements and labels, note and answer cards, password-check
  notices, the unverified-brain message), and what the model is told about a
  line kept off this client's own windows, and the pill's "Blocked by" note
  when one of those is in the way, names `Brand.name`
  (`app/Sources/FreefallClient/Brand.swift`, added), which
  `FREEFALL_BRAND_NAME` sets. Pilot's `bin/tool` sets it to "Vitruvian
  Pilot". Unset, it is "Freefall". Log lines, error domains and notification
  names keep upstream's name: a person never sees them.
- **002, `patches/002-frame-short-edge-env.patch`:** upstream caps a frame's
  long edge at 1280 pixels, so a 32:9 screen (7680 x 2160) reaches the model
  at 1280 x 360, six times smaller, and small buttons are a few pixels wide.
  `Mapping.frameSize` (`app/Sources/FreefallCore/Mapping.swift`) keeps a
  wide frame's short edge at `FREEFALL_FRAME_MIN_SHORT_EDGE` pixels, its
  long edge growing up to `FREEFALL_FRAME_MAX_LONG_EDGE`; `CaptureOptions`
  (`Capture.swift`) reads both. Pilot's `bin/tool` sets 720 and 2560: a 16:9
  screen is unchanged, a 32:9 one is 2560 x 720. Unset, upstream's sizing.
- **003, `patches/003-activate-before-click-env.patch`:** a Drive click is
  posted as a HID event; when the app under it is not in front, macOS spends
  the click making that app active and the page under it never sees it (a
  YouTube video stayed paused while the Claude app was in front). With
  `FREEFALL_ACTIVATE_BEFORE_CLICK=1`, `Executor.bringClickedAppForward`
  (`app/Sources/FreefallClient/Executor.swift`) brings the app whose ordinary
  window takes the click forward first, waiting up to `frontmostWait`; a
  panel, menu or Freefall's own window on top is left alone. Pilot's
  `bin/tool` sets it. Unset, as upstream.
- **004, `patches/004-motion-never-stops-env.patch`:** OpenSky lets the
  person move the mouse while it works; Freefall reads a short move as
  taking over. With `FREEFALL_MOTION_NEVER_STOPS=1`, `InputArbiter`
  (`app/Sources/FreefallCore/Safety.swift`) ignores pointer motion; a click,
  key, scroll or drag still stops a task and Esc twice still stops
  everything. Pilot sets it only when the person picks "Moving the mouse
  never stops a task" in its settings. Unset, as upstream.
- **005, `patches/005-routines-env.patch`:** Freefall's brain can offer a
  finished task as a routine and replay it without the model, but its Mac
  app keeps none, so it never says it can. With `FREEFALL_ROUTINES=1`,
  `ClientSession` (`app/Sources/FreefallClient/ClientSession.swift`) adds
  the `routines` capability, and `setRoutines` sends the routines Pilot
  keeps (`routines.set`). Pilot sets it unless routines are off in its
  settings. Unset, as upstream.
- **006, `patches/006-exclude-apps-env.patch`:** Freefall's command line
  hides an app from capture (`--exclude-app`); its Mac client only hides its
  own windows. With `FREEFALL_EXCLUDE_APPS` (bundle ids or names,
  comma-separated), `ScreenCapturer.displayFilter`
  (`app/Sources/FreefallClient/Capture.swift`) leaves those apps' windows
  out of the whole-display capture too. Pilot sets it from its settings.
  Unset, as upstream.
- **007, `patches/007-custom-companion.patch`:** lets Pilot render a custom
  companion without replacing Freefall's overlay physics or safety cues.
  `Brand.setOverride(_:)` (`app/Sources/FreefallClient/Brand.swift`) adds a
  thread-safe runtime display-name override on top of `FREEFALL_BRAND_NAME` /
  `"Freefall"`. `CompanionRendererRegistry` (with `CompanionRenderContext`,
  `CompanionOverlayTheme`, and `CompanionRendererObserver` in
  `app/Sources/FreefallClient/UI/BuddyViews.swift` and wired into
  `OverlayRootView` in `app/Sources/FreefallClient/UI/Overlay.swift`) lets a
  host register an optional custom body view and per-state overlay theme (glow,
  trail, click ripple, and body frame size) while keeping the `(3, 3)` click
  hotspot aligned, scaling speech-bubble and pill clearance cleanly
  (`PillPlacement.center` takes the extra height as `extraDrop`), and
  preserving semantic amber (`waiting`/`paused`) and crimson (`error`) safety
  glows. When nothing is registered (`nil`), Freefall renders the exact
  unmodified upstream orange `DropShape`, sizing, glow, trail, and ripple.
- **008, `patches/008-number-badges-env.patch`:** Pilot's "show numbers"
  (OpenSky's choose by number) put one `step K #K` drawing on each control,
  and Freefall's drawing limits (12 a turn, 24 on screen, 6 s each) showed
  only 1 to 12 of them. With `FREEFALL_NUMBER_BADGES=1`, `ClientSession`
  (`app/Sources/FreefallClient/ClientSession.swift`) adds the
  `numbers.badges` capability and draws `ink.draw` shape `numbers` (an
  element table and its numbers) as a badge on each control, all at once,
  none over a password field and, where there is room, none over another
  badge (a packed toolbar moves one beside, above or below its control),
  for 60 s or until the table changes.
  `DrawingStore` and `NumberBadges`
  (`app/Sources/FreefallClient/UI/DrawOverlay.swift`) keep them on their own
  layer, apart from the board's limits; the protocol
  (`protocol/freefall-protocol.v1.json`) allows the `numbers` shape. Pilot
  sets it while choose-by-number is on. Unset, as upstream.
- **009, `patches/009-spoken-pointer-env.patch`:** Pilot's push-to-talk
  transcribes speech on the Mac through Scribe instead of streaming audio to
  the brain, so `sendText` previously sent `spoken: nil` with no cursor
  snapshot. With `FREEFALL_SPOKEN_POINTER=1`, `ClientSession.sendSpokenText`
  (`app/Sources/FreefallClient/ClientSession.swift`) publishes the cursor
  position captured when Talk started and sends `input.text.append` with
  `spoken: true`, so spoken instant commands ("click", "scroll here") act
  where the user pointed. Unset, behaves identically to `sendText`.
- **010, `patches/010-recheck-after-confirm-env.patch`:** the user can take a
  while to allow a line. Upstream forgets a frame after 64 newer ones (16
  seconds of a busy screen) and then lets a click through unchecked, and never
  checks typed text or keys. With `FREEFALL_RECHECK_AFTER_CONFIRM=1`
  `FrameHistory` (`Safety.swift`) keeps 1,024 frames and counts a forgotten
  one as changed, a line the user was asked about gets none of `isStale`'s
  1.5 seconds of grace, a drag's end is checked like its start, and typed text
  or a key the user allowed runs only while the same app, front window and field
  have the keyboard as when they were asked (`KeyTarget`,
  `app/Sources/FreefallClient/ConfirmRecheck.swift`, added). Otherwise the
  line is refused as `stale_target`. When answering brought an app that
  offers Allow to the front (`ClientSession.offersAllow`), Drive first brings
  back the app the user was asked about (`Executor.bringForward`, made public)
  and checks the keyboard focus there; Drive kept to one app compares that app,
  which gets the keys whatever is in front (`KeyTarget.followsFront`);
  and while the question is open that app is not recorded as the one the user
  works in (`askOpen`). `BuddyModel.approvalCheck` lets the app refuse a yes;
  Pilot's `ApprovalOrigin` uses it. `ConfirmSource.panel` names a button in
  the app's own panel, where no pointer can already be resting. Pilot's `bin/tool` sets the
  variable. Unset (and with no `approvalCheck`), as upstream.
- **011, `patches/011-voice-output-env.patch`:** from 0.3.1 on, Freefall writes
  its answers and never speaks them (`Freefall.voiceOutput` in
  `app/Sources/FreefallCore/Protocol.swift` is false), which also silences
  Live. With `FREEFALL_VOICE_OUTPUT=1` it is true and speech works as before.
  Pilot's `bin/tool` sets it, so its spoken replies and Live keep their voice.
  Unset, as upstream.

### Branding

Pilot uses its own name ("Vitruvian Pilot") and SF Symbols (`scope`).

The vendored client names itself in text a person can see or hear: the
companion's VoiceOver announcements and bubble labels (`BuddyModel.swift`,
`BuddyViews.swift`), the header on note and answer cards (`DrawLayer.swift`)
and the password-check and brain notices. Patch 001 takes that name from one
place, so Pilot's companion says "Vitruvian Pilot", and Patch 007 lets a user's
custom companion override that name and artwork at runtime via
`Brand.setOverride(_:)` and `CompanionRendererRegistry`. By default (when no
custom companion is registered), the companion is drawn as upstream's orange
droplet shape (no logo, image or artwork from Freefall's `assets/`, which stay
excluded). On a sync, look for new text naming Freefall in `FreefallClient` and
route it through `Brand.name`.
