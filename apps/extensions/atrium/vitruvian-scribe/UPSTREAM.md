# Upstream Tracking — Handy & transcribe.cpp

## Primary Upstream (`upstream/`)

- **Upstream repository:** https://github.com/cjpais/handy
- **License:** MIT (Copyright (c) 2025 CJ Pais)
- **Pinned commit:** `81acb85ccc0a08e920e00264edb0c32a08213066` (2026-12-05, `chore: bump transcribe-cpp to 0.5.2 (#2619)`)
- **Pinned tree:** `e600cc5ee4834b9ce73991a39a9489cf08d3e59a`
- **Last synced:** `2026-12-06`

### Vendored Tree (`upstream/`)

Only the MIT runtime data assets from `cjpais/handy` live under `upstream/` so
`//packages/upstream-track` compares `upstream/` 1:1 against `cjpais/handy`:

- `upstream/LICENSE` — upstream MIT license notice
- `upstream/src-tauri/src/catalog/catalog.json` — model catalog (HF repos, pinned revisions, SHA-256 checksums, `blob.handy.computer` mirror)
- `upstream/src-tauri/resources/models/silero-vad-v6.2-F32.gguf` — Silero VAD v6.2 weights (1.2 MB)

### Excluded Upstream Paths

All Tauri application code, UI assets, and **all Handy brand/trademark assets**
(`src-tauri/icons/`, `src-tauri/resources/*.png`, `sponsor-images/`, `public/`,
`src/`, `src-tauri/src/*.rs`) are excluded and recorded in `local-changes.tsv`.
Vitruvian Scribe uses its own name ("Vitruvian Scribe") and macOS SF Symbols
(`waveform`).

## Inference Runtime (`third_party/transcribe-cpp/`)

- **Upstream repository:** https://github.com/handy-computer/transcribe.cpp
- **Version:** `v0.5.2` (MIT)
- **Headers checked in:** `third_party/transcribe-cpp/include/transcribe.h`, `third_party/transcribe-cpp/include/transcribe/vad.h`, `third_party/transcribe-cpp/LICENSE`
- **First-run native dylibs (SHA-256 pinned in `RuntimeProvisioner.swift`):**
  - `arm64` (Metal): `transcribe-native-0.5.2-macos-arm64-metal.tar.gz` — `e61421afccf8fb3d93154e6c84b518b485fb45a06e33038628555d96f8e720f7`
  - `x86_64` (CPU): `transcribe-native-0.5.2-macos-x86_64-cpu.tar.gz` — `f2aec2d32908ec471ace9fdebc595752117bdb23421837db9d9334263fb976e2`
