# Third-Party Notices

## Freefall (`upstream/`)

- **Upstream project:** https://github.com/walidboulanouar/freefall
- **License:** MIT License
- **Copyright:** Copyright (c) 2026 Freefall contributors

Vitruvian Pilot compiles Freefall's macOS client libraries
(`upstream/app/Sources/FreefallCore/` and `upstream/app/Sources/FreefallClient/`)
into its program, and ships Freefall's client-brain protocol
(`upstream/protocol/`) and license notice (`upstream/LICENSE`) beside it.
No Freefall logos, icons, artwork, trademarks or promotional assets are
included or redistributed. Vitruvian Pilot is not affiliated with or endorsed
by the Freefall project.

## Opensky (`brain/src/instant/opensky_phrases.json`)

- **Upstream project:** https://github.com/saadkamal/opensky
- **License:** MIT License
- **Copyright:** Copyright (c) 2026 Saad Kamal and Opensky contributors

Vitruvian Pilot's brain includes the "scroll down", "scroll up", "open the
calculator" and "open the browser" phrases from Opensky's `app/phrases.json`
(commit 4c1b65e199a25457c8016cfb10d27100ceb5aba6), so those instant commands
work in 67 languages; its license is beside them (`brain/src/instant/OPENSKY_LICENSE`, shipped as `upstream/OPENSKY_LICENSE`). No Opensky logos, artwork or trademarks are included.
Vitruvian Pilot is not affiliated with or endorsed by the Opensky project.

## Handy (`voice/upstream/`), through Vitruvian Scribe

- **Upstream project:** https://github.com/cjpais/handy
- **License:** MIT License
- **Copyright:** Copyright (c) 2025 CJ Pais

Push-to-talk reuses Vitruvian Scribe's dictation, so Vitruvian Pilot ships the
same MIT-licensed files Scribe vendors from `cjpais/handy`: the model catalog
(`voice/upstream/src-tauri/src/catalog/catalog.json`), the Silero VAD v6.2
weights (`voice/upstream/src-tauri/resources/models/silero-vad-v6.2-F32.gguf`)
and its license notice (`voice/upstream/LICENSE`). No Handy logos, icons,
trademarks or brand assets are included or redistributed.

## transcribe.cpp (provisioned runtime)

- **Upstream project:** https://github.com/handy-computer/transcribe.cpp
- **Version:** v0.6.0
- **License:** MIT License

Vitruvian Pilot compiles in Vitruvian Scribe's dictation code with
transcribe.cpp's C ABI headers, and on the first push-to-talk downloads the
SHA-256-pinned `transcribe-native-0.6.0-macos-{arm64-metal,x86_64-cpu}.tar.gz`
shared libraries (which carry `ggml`, `miniz` and `silero_vad` MIT notices in
their `licenses/` folder) into the extension's `ToolData` folder, as Scribe
does.
