# Upstream Tracking — Handy & transcribe.cpp

## Primary Upstream (`upstream/`)

- **Upstream repository:** https://github.com/cjpais/handy
- **License:** MIT (Copyright (c) 2025 CJ Pais)
- **Pinned commit:** `cbde284ecdd9c157a9fea81ee7459b4967f9d840` (2026-12-21, `fix: keep model table column headers inside their columns (#2692)`)
- **Pinned tree:** `d372a11b8204a90fd6ee92045fe7dfadb1c8bedc`
- **Last synced:** `2026-12-28`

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
- **Version:** `v0.6.0` (MIT)
- **Headers checked in:** `third_party/transcribe-cpp/include/transcribe.h`, `third_party/transcribe-cpp/include/transcribe/vad.h`, `third_party/transcribe-cpp/include/transcribe/diarize.h` (meetings' speaker separation), `third_party/transcribe-cpp/LICENSE`
- **First-run native dylibs (SHA-256 pinned in `RuntimeProvisioner.swift`):**
  - `arm64` (Metal): `transcribe-native-0.6.0-macos-arm64-metal.tar.gz` — `fd0449374270bf29e38669dbb503d9ab646b0ee6f04a6fff208f2e76c41bde2a`
  - `x86_64` (CPU): `transcribe-native-0.6.0-macos-x86_64-cpu.tar.gz` — `0b5382a82b973c6d2bed58a6fb309af0eb863fc3296a220d5f548dc2c7c3967f`
