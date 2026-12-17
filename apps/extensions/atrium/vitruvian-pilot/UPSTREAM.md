# Upstream Tracking — Freefall

## Primary Upstream (`upstream/`)

- **Upstream repository:** https://github.com/walidboulanouar/freefall
- **License:** MIT (Copyright (c) 2026 Freefall contributors)
- **Pinned commit:** `9f629e494186bab87a19731037c3d03981a15d91` (2026-12-16, `Safety: Return in a focused chat or text field asks first, …`)
- **Pinned tree:** `292cc087fa3d002fc235d3c7cf8f8aa1326454f0`
- **Last synced:** `2026-12-16`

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

None. Upstream's Swift is compiled unmodified. When a change is needed, add a
numbered, env-gated patch under `patches/`, list it here, and add a `modified`
row to `local-changes.tsv`.

### Branding

Pilot uses its own name ("Vitruvian Pilot") and SF Symbols (`scope`).

The vendored client names Freefall in text a person can see or hear: the
companion's VoiceOver announcements and bubble labels (`BuddyModel.swift`,
`BuddyViews.swift`), the "Freefall" header on note and answer cards
(`DrawLayer.swift`) and connection notices (`CompanionNotice.swift`). This
preview avoids every one of them: its overlay check only flies the companion
to the middle of the screen, with no label, bubble or card. **Before Pilot
shows any of that UI**, add an env-gated patch that takes the name from one
place (upstream's default stays "Freefall"), and decide whether the
companion's drawn look needs Vitruvian artwork too.
