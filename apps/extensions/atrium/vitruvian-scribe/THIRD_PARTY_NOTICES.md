# Third-Party Notices

## Handy (`upstream/`)

- **Upstream project:** https://github.com/cjpais/handy
- **License:** MIT License
- **Copyright:** Copyright (c) 2025 CJ Pais

Vitruvian Scribe vendors only the MIT-licensed model catalog
(`upstream/src-tauri/src/catalog/catalog.json`), Silero VAD v6.2 weights
(`upstream/src-tauri/resources/models/silero-vad-v6.2-F32.gguf`), and license
notice (`upstream/LICENSE`) from `cjpais/handy`. No Handy logos, icons,
trademarks, or brand assets are included or redistributed.

## transcribe.cpp (`third_party/transcribe-cpp/` and provisioned runtime)

- **Upstream project:** https://github.com/handy-computer/transcribe.cpp
- **Version:** v0.6.0
- **License:** MIT License

Vitruvian Scribe includes the C ABI headers (`transcribe.h`, `transcribe/vad.h`,
`transcribe/diarize.h`)
under `third_party/transcribe-cpp/` and downloads the SHA-256-pinned
`transcribe-native-0.6.0-macos-{arm64-metal,x86_64-cpu}.tar.gz` shared libraries
(which include `ggml`, `miniz`, and `silero_vad` MIT notices in their `licenses/`
folder) on first run into the extension's `ToolData` folder.

## Hex (design reference for meetings)

- **Upstream project:** https://github.com/anomalyco/hex
- **License:** MIT License
- **Copyright:** Copyright (c) 2026 Christopher Langton

Scribe's meeting recording follows Hex's published design and tuning values (two
tracks, pause chunking thresholds, echo rule, call detection timing, Markdown export
layout, MCP tool names). No Hex source code, assets or branding are included.
