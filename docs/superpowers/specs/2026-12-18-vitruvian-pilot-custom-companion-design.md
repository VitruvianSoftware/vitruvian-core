---
status: approved
date: 2026-12-18
author: James + Antigravity
---
<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->

# Vitruvian Pilot Customizable Companion

## Why

Vitruvian Pilot currently shows upstream Freefall's orange droplet (`DropShape`) as its on-screen
companion. While clean and functional, letting users prompt Pilot to customize their companion's
appearance, name, and speaking tone (similar to Meta Muse) gives Pilot a memorable, personal feel.

Every user should get an impressive, free experience out of the box with zero API keys or extra
downloads, while users who want bespoke raster artwork can configure their own image generation
model (cloud or local) or upload an image of their own. Fresh installs continue to default to the
existing orange droplet, and resetting back to default is always one click or one chat prompt away.

## Decisions

| Question | Decision | Why |
|---|---|---|
| What does customization change? | Visual companion art, matching glow and particle trail colors, custom display name, and optional speaking tone in replies (`say` bubbles, `done` messages, `answer` cards). | Gives the companion a cohesive identity without touching Pilot's command syntax, coordinate accuracy, or safety confirmations. |
| Free out-of-the-box visual engine | A native 60 Hz **Living Character Engine** in SwiftUI/Core Graphics with 3D-style shading, composable silhouettes/accessories, blinking and target-tracking eyes, and 8 state animations, driven by structured JSON synthesized from the user's prompt. | Works on every Mac (macOS 14+), is free with zero API keys or downloads, runs in ~1-2 seconds, and feels genuinely alive at 42 pt instead of looking like flat clip art or broken raw LLM SVG. |
| How does prompt-to-design synthesis run for free? | Cascade: weak-linked Apple Intelligence (`FoundationModels`, macOS 26+) -> Pilot's already-configured model/harness (`pilot-brain ask`) -> deterministic offline keyword designer. | Every user gets prompt-driven customization immediately, even offline or without cloud API keys, following `vitruvian-scribe`'s proven `FoundationModels` pattern. |
| Configurable image generation models | First-class support in `pilot-brain` for **Gemini** (auto-latest, currently `gemini-nano-banana-3`), **OpenAI** (`gpt-image-1` / `gpt-image-1-mini`), **OpenRouter**, **On this Mac: Ollama**, **On this Mac: oMLX**, and **Custom OpenAI-compatible URL** (`/v1/images/generations`), plus local image upload. | Reuses Pilot's existing Keychain keys, `~/.omlx` settings, HTTPS/loopback `check_base_url` guard, and secret redaction with one unified Rust image generation module. |
| Gemini image model selection | Default to `auto` (latest): query `/v1beta/models` (cached) and select the highest-version Gemini image generation model (`gemini-nano-banana-*` preferred by version, then `gemini-*-image`), falling back to `gemini-nano-banana-3`. Power users can still pin a specific model ID. | Honors "use Gemini's latest model always" automatically as Google ships newer Nano Banana / Gemini image models, and takes advantage of `gemini-nano-banana-3`'s native RGBA transparency. |
| Apple Image Playground (Free on-device 3D/Illustration) | Weak-link `ImagePlayground.framework` (macOS 15.1+) and offer `ImagePlaygroundViewController` in Companion Studio only if an early runtime feasibility spike confirms it presents cleanly from Pilot's non-bundled `bin/tool` executable. | Apple deprecated programmatic `ImageCreator` in macOS 27 and forbids background generation. Gating `ImagePlaygroundViewController` on live verification prevents shipping a broken button; the Living Character Engine, Ollama, oMLX, cloud models, and upload all work independently. |
| Background removal for raster images | Skip cutout when an image already has meaningful alpha transparency (e.g., `gemini-nano-banana-3`, `gpt-image-1` transparent PNGs); otherwise run macOS Vision (`VNGenerateForegroundInstanceMaskRequest`, built into macOS 14.0+) on-device. | Matches `APP_OLDEST_MACOS = 14.0` with zero third-party native dependencies and produces clean floating desktop stickers automatically. |
| Where do users prompt and manage companions? | Both **in-chat prompting** right inside "Ask Pilot" (detected before launching a screen task, showing an Apply / Try again / Cancel draft preview) and a dedicated **Companion Studio** view in Pilot's island panel plus a `Pilot: Customize Companion` Command Bar command. | Combines Meta Muse's effortless conversational flow with an explicit control surface for picking image models, uploading images, testing on screen, and resetting. |
| Upstream Freefall isolation | One small, gated patch (`007-custom-companion.patch`, or next free number after open PR #7026 merges) adding a live display-name override on `Brand` and an optional custom companion hook on `BuddyView` / `OverlayRootView` / `Theme`. Unset, Freefall renders the exact upstream orange droplet. | Keeps weekly upstream Freefall syncs low-friction and preserves upstream test parity. |
| Compatibility with macOS 14.0 (`minos_test`) | Weak-link `FoundationModels` (macOS 26+) and (if used) `ImagePlayground` (macOS 15.1+) with `-Wl,-weak_framework,...` and verify via `atrium_extension_scripts::weak_links` in `minos_test.rs`. | Guarantees `bin/tool` continues to launch on every Mac Vitruvian Atrium supports (macOS 14.0+). |

## User Experience & Flows

### Default State

- On a clean install (or after reset), `CompanionProfile.mode == .default`.
- Pilot draws the exact upstream orange `DropShape`, uses `"Vitruvian Pilot"` as `Brand.name`, and injects no personality tone into the planner prompt.

### In-Chat Prompting (Inside "Ask Pilot")

1. Before routing a prompt submitted in the **Ask Pilot** field (or via Talk push-to-talk) to a screen task, `CompanionIntent.classify(_:)` checks for explicit companion customization or reset intent.
   - **Customize patterns:** explicit phrasing targeting Pilot's companion/avatar/look/persona (e.g., *"customize your companion to ..."*, *"change your look/avatar to ..."*, *"turn yourself into ..."*, *"make your companion a ..."*). Ordinary desktop tasks (e.g., *"open Chrome and draw a fox"*, *"change the avatar in Slack"*) are **never** intercepted.
   - **Reset patterns:** explicit reset phrasing (e.g., *"reset your companion"*, *"go back to your default companion/look/avatar"*).
2. On a reset prompt, Pilot restores the default orange droplet immediately and confirms in the panel.
3. On a customization prompt, Pilot keeps the active companion untouched while generating a **draft companion** using the selected image engine (defaulting to the free Living Character Engine).
4. Pilot renders the draft in the island panel as a preview `ImageBlock` alongside the drafted name, tone summary, and three actions: **Apply**, **Try again**, and **Cancel**.
   - **Apply** saves the profile atomically, updates `Brand.name` and the live overlay immediately, restarts an idle brain (or applies on the next task if busy) so the new `FREEFALL_COMPANION_NAME` and `FREEFALL_COMPANION_TONE` take effect right away, and plays a brief happy reaction on screen if the overlay is visible.
   - **Try again** re-runs generation with a fresh variation seed.
   - **Cancel** discards the draft and keeps the current companion.

### Companion Studio (Panel Section + Command Bar)

- Accessible via a **Companion** button in Pilot's island panel or the `Pilot: Customize Companion` Command Bar command (`customizeCompanion`).
- Shows:
  - **Current companion card:** live rendered PNG preview (`ImageBlock`, height 96 pt, <40 KB base64 PNG), display name, speaking tone preview, and active engine label.
  - **Prompt box:** *"Describe your companion (look, name, vibe)..."* with submit action **Create preview**.
  - **Image Engine picker:**
    - `Free: Living Character (Built-in)` (default)
    - `Free: Apple Image Playground` (shown only on macOS 15.1+ Apple Silicon if runtime feasibility passes)
    - `On this Mac: Ollama` (live model picker from local Ollama; defaults to pulled image models like `x/z-image-turbo`, `x/flux2-klein`)
    - `On this Mac: oMLX` (live model picker via `~/.omlx/settings.json` + `~/.omlx/api-key`)
    - `Gemini` (defaults to `Auto (Latest: gemini-nano-banana-3)`, plus live discovered Gemini image models or manual pin)
    - `OpenAI` (`gpt-image-1`, `gpt-image-1-mini`)
    - `OpenRouter` (live image-output models from `/api/v1/models` or manual model ID, defaulting to `google/gemini-3.1-flash-image`)
    - `Custom OpenAI-compatible URL` (base URL + model ID + optional API key)
  - **API Key field** (shown only for cloud/custom engines that need a key, noting *"Saved (reused from Pilot)"* when `GEMINI_API_KEY`, `OPENAI_API_KEY`, or `OPENROUTER_API_KEY` is already in Keychain).
  - **Upload image...** button: opens `NSOpenPanel` for `.png`, `.jpeg`, `.webp`, `.heic`, runs local background removal when opaque, and opens the Apply/Cancel draft preview (preserving or letting the user edit name/tone).
  - **Test on screen** button: shows the overlay for 4 seconds with a lively flight arc, state cycle (`listening` -> `thinking` -> `working` -> `done`), and custom particle trail.
  - **Reset to default** button (shown whenever a custom companion is active).

### Companion Settings Panel & Persistence (`<ToolData>/companion/settings.json`)

Because Vitruvian Atrium Protocol 2 manifests cap `preferences` at 16 entries (which Pilot already uses across its existing 12 titled + 4 untitled settings), Pilot keeps its 16 manifest preferences untouched and persists companion image engine settings atomically in `<ToolData>/companion/settings.json` beside `profile.json`:
- `engine` (`companionImageEngine`): string (`living` default, `apple-playground`, `ollama`, `omlx`, `gemini`, `openai`, `openrouter`, `custom`)
- `model` (`companionImageModel`): string (default `""`; for Gemini empty/`auto` resolves to latest)
- `baseURL` (`companionImageBaseURL`): string (for `custom`, validated by `CompanionImageSettings.isValidBaseURL` / `check_base_url`: HTTPS or loopback HTTP only)

Pilot also contributes a Protocol 2 `"placement": "settings"` panel (`id: "settings"`, matching `vitruvian-scribe`) in `vitruvian-tool.json` so users can configure the companion image engine, live-discovered models, custom base URL, API key, image upload, on-screen test, and reset in both **Atrium Settings -> Extensions -> Vitruvian Pilot** and the island's **Companion Studio**.

## Data Model & Storage

Pilot stores active companion assets in Atrium's persistent `ToolData` directory (`<ToolData>/companion/`):

- `<ToolData>/companion/profile.json` (written atomically via temp file + rename):
  ```json
  {
    "version": 1,
    "mode": "living",
    "prompt": "a sleepy purple cosmic owl named Luna with golden stardust wings",
    "name": "Luna",
    "tone": "Warm, observant, slightly playful, concise.",
    "palette": {
      "primary": "#7C5CFF",
      "highlight": "#C4B5FD",
      "shadow": "#3B1D8F",
      "accent": "#FBBF24",
      "trail": "#A78BFA"
    },
    "living": {
      "silhouette": "owl",
      "eyes": "starry",
      "mouth": "beak",
      "headgear": "none",
      "flair": "wings"
    },
    "trailStyle": "sparkles",
    "imageFilename": null,
    "engineUsed": "living"
  }
  ```
- `<ToolData>/companion/avatar.png`: 256x256 RGBA PNG (present only when `mode == "image"`). Top-level `trailStyle` applies to both `living` and `image` modes.
- Draft previews stay in memory (or `<ToolData>/companion/draft.png`, cleaned up on cancel/apply) so canceling never overwrites the active companion.
- No API keys or credentials are ever written to `profile.json` or logs.

## Engine 1: Free Out-of-the-Box Living Character Engine

### Prompt-to-Profile Synthesis Cascade

Given a user prompt (and optional variation hint for **Try again**):

1. **Apple Intelligence (`FoundationModels`, macOS 26+):** Weak-linked (`-Wl,-weak_framework,FoundationModels`) and availability-checked via `SystemLanguageModel.default`. Requests a single JSON object matching the closed enums and hex palette schema.
2. **Pilot's Configured Model (`pilot-brain ask <spec> <prompt>`):** Used when Apple Intelligence is unavailable (macOS 14-15, Intel, or Apple Intelligence off) and Pilot has a runnable model/harness (Ollama, oMLX, agy, Claude Code, Codex, Copilot, OpenAI, Anthropic, Gemini, OpenRouter).
3. **Offline Keyword Designer (Deterministic Fallback):** Parses species/shape cues (`cat`, `fox`, `owl`, `robot`, `ghost`, `dragon`, `star`, `plush`, `orb`, `drop`), color words (`purple`, `gold`, `neon`, `mint`, `crimson`, etc.), headgear/flair keywords (`crown`, `halo`, `wizard`, `wings`, `headphones`, `glasses`, `flame`), tone keywords (`playful`, `concise`, `pirate`, `calm`, `witty`), and `"named <Name>"` extraction so customization succeeds even with zero network and zero models installed.

Every synthesized JSON response is strictly validated and clamped:
- `name`: trimmed, single line, 1-32 chars, stripped of control chars; defaults to `"Vitruvian Pilot"` if absent.
- `tone`: sanitized single line, max 240 chars.
- Hex colors: validated 6-digit `#RRGGBB`, falling back to harmonious curated defaults per palette mood.
- Enums: unknown values map cleanly to safe defaults (`silhouette: .plush`, `eyes: .kawaii`, `mouth: .smile`, `headgear: .none`, `flair: .sparkles`, `trailStyle: .sparkles`).

### 60 Hz Living Character Renderer (`LivingCompanionView.swift`)

- Rendered in a **42x42 pt** canvas (with the click hotspot preserved at `(3, 3)` via a crisp directional pointer pip tinted to `palette.accent`, and body centered beside it so click targets remain visually obvious).
- **Visual craft:**
  - **10 sculpted silhouettes:** `plush` (rotund Meta Muse Jolly-like form), `orb`, `drop` (glossy stylized droplet), `cat`, `fox`, `owl`, `robot`, `ghost`, `dragon`, `star`.
  - **3D-style lighting:** multi-stop radial gradient (`highlight` -> `primary` -> `shadow`), inner rim light, top-left specular gloss ellipse, subtle rosy cheeks when `blush` flair is set, crisp outer white/ink contrast stroke (honoring `Theme.Accessibility.increaseContrast`).
  - **10 headgear layers:** `none`, `halo`, `crown`, `wizardHat`, `headphones`, `antenna`, `leaf`, `horns`, `beanie`, `bow`.
  - **9 flair layers:** `none`, `wings`, `cape`, `sparkles`, `flame`, `cyberRings`, `blush`, `scarf`, `glasses`.
  - **6 eye styles + 5 mouth styles:** `kawaii` (glossy dark eyes with twin catchlights), `round`, `visor` (glowing LED eyes inside dark faceplate), `starry`, `catSlit`, `minimal`; mouths `none`, `smile`, `cat`, `beak`, `visor`.
- **Living 60 Hz animation (driven by existing `BuddyModel.pose` and `state`):**
  - **Blinking:** periodic smooth blink every ~3.5-5 s (disabled under Reduce Motion).
  - **Gaze tracking:** eyes smoothly shift up to +/-2.5 pt toward the current pointer/flight direction.
  - **State expressions:**
    - `idle`: calm open eyes, gentle breathing bob and subtle ear/wing sway.
    - `listening`: wide attentive eyes, pulsing mic-reactive aura rings in `palette.primary`.
    - `thinking`: side-glancing squint, shimmer sweep, and tiny orbiting stars/dots.
    - `working`: determined angled brows/lids, forward flight tilt, energized custom particle trail (`dots`, `sparkles`, `bubbles`, `embers`, `neon`).
    - `waiting` / `paused`: gentle inquisitive expression + unmistakable **amber safety halo and pause indicator** (preserving Freefall's safety cue).
    - `done`: joyful curved smiling eyes (or stars/hearts) + celebration burst in `Theme.Palette.landed`.
    - `error`: surprised/dizzy eyes + unmistakable **crimson error halo and shake**.

## Engine 2: Configurable Image Generation & Upload Pipeline

### Rust Image Generation Subcommand (`brain/src/image_gen.rs`)

Add two CLI subcommands to `pilot-brain` (reusing `providers/http.rs`, `providers/redact.rs`, and `check_base_url`):

1. `pilot-brain image models --provider <gemini|ollama|omlx>` -> JSON list of discovered image models (and resolved latest model for Gemini).
2. `pilot-brain image generate --provider <engine> [--model <id>] [--base-url <url>] --prompt <text> --out <png-path>` -> writes raw generated PNG/JPEG bytes to `--out` and prints compact JSON metadata (`{"model": "...", "has_alpha_hint": true|false}`) to stdout.

#### Provider Specifications

| Engine | Endpoint & Auth | Model Selection | Notes |
|---|---|---|---|
| **Gemini** | `POST {base}/models/{model}:generateContent` with `x-goog-api-key` (`GEMINI_API_KEY`) and `generationConfig.responseModalities: ["IMAGE"]` | Default `auto`: queries `GET {base}/models` to pick highest-version `gemini-nano-banana-*`, then `gemini-*-image`, falling back to `gemini-nano-banana-3`. Explicit model ID also supported. | `gemini-nano-banana-3` supports native RGBA transparency; prompt explicitly requests an isolated mascot on a transparent background. |
| **OpenAI** | `POST {base}/images/generations` with `Bearer OPENAI_API_KEY` | `gpt-image-1` (default) or `gpt-image-1-mini` | Sends `background: "transparent"`, `output_format: "png"`, `size: "1024x1024"`. |
| **OpenRouter** | `POST {base}/chat/completions` with `Bearer OPENROUTER_API_KEY`, `modalities: ["image", "text"]` | Live image-output models from `GET {base}/models` or manual model ID (default `google/gemini-3.1-flash-image`) | Extracts base64 `image_url` / inline image data from the response message. |
| **On this Mac: Ollama** | `POST http://127.0.0.1:11434/v1/images/generations` | Live list from local Ollama (prioritizing image models such as `x/z-image-turbo`, `x/flux2-klein`) | Sends `response_format: "b64_json"`, `size: "512x512"`. Zero cost, stays on Mac. |
| **On this Mac: oMLX** | `POST http://{host}:{port}/v1/images/generations` using `~/.omlx/settings.json` and optional `~/.omlx/api-key` | Live list from oMLX `/v1/models` | Sends `response_format: "b64_json"`. If the running oMLX build returns HTTP 404/405/501, returns a clear user-facing error explaining that this oMLX server does not expose `/v1/images/generations` yet. |
| **Custom OpenAI-compatible** | `POST {base_url}/images/generations` with optional `Bearer CUSTOM_IMAGE_API_KEY` | User-specified model string | Base URL is validated via `check_base_url` (refuses cleartext HTTP to non-loopback hosts). Works with Draw Things, ComfyUI wrappers, LiteLLM, and self-hosted FLUX/SD servers. |

Before calling any raster image provider, `CompanionDesigner` still synthesizes `name`, `tone`, `palette`, and a clean sticker prompt (*"Single cute stylized desktop companion character: <user prompt>. Centered, full body visible with clear silhouette, expressive face, soft studio lighting, isolated on a transparent or plain solid contrasting background, no text, no watermark, no frame."*).

### Local Cutout, Normalization & Rendering (`CompanionImageCutout.swift`)

1. Decode generated or uploaded image via ImageIO / Core Graphics (`CGImage`).
2. **Alpha check:** Sample border pixels; if the image already has transparent margins (e.g., native RGBA PNG from `gemini-nano-banana-3`, `gpt-image-1`, or a user's transparent PNG), keep its original alpha untouched.
3. **On-device cutout (macOS 14.0+):** For opaque images, run `VNGenerateForegroundInstanceMaskRequest` (`Vision.framework`) to extract the foreground subject with soft alpha edges. If Vision finds no foreground subject (e.g., abstract icon), fall back to a clean circular/squircle soft-masked sticker rather than failing.
4. **Trim & resize:** Compute tight non-transparent bounding box with 8% breathing padding, render into a centered 256x256 RGBA PNG (`avatar.png`), and also produce a compact 128x128 preview PNG (<40 KB base64) for Atrium's `ImageBlock`.
5. **Color extraction:** If no palette was synthesized (e.g., direct image upload), extract a harmonious primary/accent/trail color from saturated foreground pixels.
6. **Overlay rendering:** Render the 256x256 asset at 42x42 pt inside `BuddyView` with the `(3, 3)` directional pointer pip, subtle rim glow, and Pilot's full 60 Hz physics (breathing, flight tilt, custom particle trail, mic listening rings, thinking shimmer + orbiting sparkles, done burst, amber waiting halo + pause badge, and crimson error halo + shake).

### Apple Image Playground (Optional Free On-Device Raster Option)

- Weak-link `ImagePlayground.framework` (`-Wl,-weak_framework,ImagePlayground`).
- During the first implementation milestone, run a live check on this Mac verifying whether `ImagePlaygroundViewController` presents cleanly from `bin/tool` (an `.accessory` non-bundled executable).
- If it succeeds, expose `Free: Apple Image Playground` on macOS 15.1+ Macs where `ImagePlaygroundViewController.isAvailable == true`, pre-seeding `.text(prompt)` and feeding the returned URL directly into `CompanionImageCutout`.
- If macOS refuses presentation from a non-bundled executable, omit that picker option cleanly rather than exposing a broken flow (documented in code and README).

## Personality & Brand Name Integration

- **Live display name:** Update `Brand.swift` (via upstream patch) so `Brand.name` checks an atomic/locked runtime override first, then `FREEFALL_BRAND_NAME`, then `"Freefall"`. VoiceOver announcements, label pills, confirmation pills, note cards, and answer cards immediately reflect the custom companion's name without restarting `bin/tool`.
- **Planner system prompt (`brain/src/prompt.rs`):**
  - Read optional `FREEFALL_COMPANION_NAME` (replaces `AGENT_NAME` in the opening identity line when non-empty) and `FREEFALL_COMPANION_TONE` (sanitized through `plain_note`, capped at 240 chars).
  - Append a bounded personality block only when `FREEFALL_COMPANION_TONE` is non-empty:
    > `Companion voice: <sanitized tone>. Apply this tone ONLY to user-facing prose in say "...", done "...", and answer "..." lines. Never change command syntax, coordinates, tool names, or safety behavior.`
  - Never alter the safety gate (`freefall_gate`), risk decider (`decide/`), or confirmation rules. Existing `turn_parity` tests remain byte-for-byte identical when these environment variables are unset.

## Upstream Freefall Isolation

Add one numbered, cleanly gated patch (`patches/007-custom-companion.patch`, or next available number after PR #7026 merges), recorded in `local-changes.tsv` and `UPSTREAM.md`:

- `upstream/app/Sources/FreefallClient/Brand.swift`: add `Brand.setOverride(_ name: String?)` (thread-safe via `NSLock`) while keeping `FREEFALL_BRAND_NAME` and `"Freefall"` fallback intact.
- `upstream/app/Sources/FreefallClient/UI/BuddyViews.swift` & `Overlay.swift`: add a `public enum CompanionRendererRegistry` (main-actor callback returning an `AnyView?` for the companion body + optional custom glow/trail/ripple colors and particle drawing). When unset (`nil`), `BuddyView` and `OverlayRootView` render the exact unmodified upstream `DropShape`, palette, and trail.

No upstream Freefall image assets (`assets/`, `app/Resources/`) are ever included.

## Error Handling & Security

- **API keys:** Stored only in macOS Keychain under `dev.vitruvian.pilot` (`OPENAI_API_KEY`, `GEMINI_API_KEY`, `OPENROUTER_API_KEY`, `CUSTOM_IMAGE_API_KEY`) and injected into the `pilot-brain` child process environment only (matching `AgentRunner`). Reuses Pilot's existing keys automatically; never logged, never saved in `profile.json`, and scrubbed via `providers/redact.rs` in every error message.
- **Network safety:** All image generation HTTP calls pass through `check_base_url`, refusing cleartext `http://` to any non-loopback host, and enforce explicit connect/read timeouts (90 s for image generation, 10 s for model listing) and response size caps (25 MB max image payload).
- **Graceful degradation:**
  - If a configured image model fails (missing key, network timeout, oMLX endpoint unsupported, rate limit), Companion Studio shows the redacted error clearly with a one-click **Use Free Living Character instead** action and never corrupts the active companion.
  - If `profile.json` or `avatar.png` is missing or corrupted on launch, Pilot logs a warning and falls back cleanly to the default orange droplet.
  - In `VITRUVIAN_PILOT_DRY_RUN=1` (SDK conformance tests), no AppKit windows, `NSOpenPanel`, Vision requests, or network calls run.

## Verification & Testing

- **Rust (`//apps/extensions/atrium/vitruvian-pilot:pilot_brain_test`):**
  - Mock HTTP server tests for every image provider: Gemini auto-latest model ranking + `gemini-nano-banana-3` `generateContent` response decoding, OpenAI `images/generations` transparent PNG decoding, OpenRouter image modality extraction, Ollama `b64_json`, oMLX `b64_json` + 404 friendly error, Custom URL + cleartext non-loopback refusal, and API key redaction on errors.
  - Prompt & parity tests verifying `FREEFALL_COMPANION_NAME` / `FREEFALL_COMPANION_TONE` sanitize prompt-injection markers via `plain_note`, stay inactive when unset (`turn_parity` untouched), and do not weaken safety gate verdicts.
- **Swift (`//apps/extensions/atrium/vitruvian-pilot:PilotToolCoreTests`):**
  - `CompanionIntentTests`: verifies customization and reset phrases match accurately while ordinary screen tasks (including ones mentioning "avatar", "fox", or "change") pass through untouched.
  - `CompanionProfileTests`: JSON round-trip, clamping/validation of malformed LLM JSON, atomic persistence, reset, and fallback on corrupt files.
  - `CompanionDesignerTests`: offline keyword synthesis for diverse prompts, JSON extraction from markdown-fenced LLM output, and cascade fallback order.
  - `CompanionImageCutoutTests`: preserves existing alpha PNGs, trims and scales to 256x256, produces <40 KB Atrium `ImageBlock` previews, extracts dominant color, and handles Vision cutout gracefully.
  - `LivingCompanionSnapshotTests`: uses `//packages/macos-test-support:MacTestSupport` to render light/dark PNG snapshots of multiple silhouettes (`plush`, `owl`, `fox`, `robot`, `dragon`) and key states (`idle`, `thinking`, `working`, `waiting`, `done`, `error`), verifying non-empty distinct renders and contrast safety cues.
- **Release & conformance checks (`//apps/extensions/atrium/vitruvian-pilot:...`):**
  - `minos_test`: verifies `bin/tool` and `bin/pilot-brain` still satisfy `APP_OLDEST_MACOS` (14.0) and that `FoundationModels` (and `ImagePlayground` if linked) are weak-loaded (`atrium_extension_scripts::weak_links`).
  - `vitruvian_pilot_test`: Atrium Protocol 2 manifest validation and conformance suite passes cleanly with the new command, preferences, and studio UI blocks.
  - `upstream_test`: confirms `local-changes.tsv` matches the single new patch cleanly.

## Out of Scope

- Continuous cloud video streaming avatars (such as Meta Muse's *Realtime Avatar*).
- Multi-pose 2x2 generated raster sprite sheets (can be added in a follow-up once single-sprite image generation and cutouts are battle-tested).
- Automatic macOS TTS voice matching when spoken replies are enabled.
