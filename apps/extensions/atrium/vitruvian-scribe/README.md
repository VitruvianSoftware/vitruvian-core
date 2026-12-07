# Vitruvian Scribe

Offline speech-to-text dictation extension (`dev.vitruvian.scribe`) for Vitruvian Atrium,
powered by the MIT-licensed model catalog and Silero VAD weights from
[Handy](https://github.com/cjpais/handy) and the MIT-licensed
[transcribe.cpp](https://github.com/handy-computer/transcribe.cpp) C ABI runtime (Metal GPU
on Apple Silicon, CPU on Intel).

## Features

- **100% local & offline dictation:** Captures 16 kHz mono audio via `AVAudioEngine`, trims
  silence with Silero VAD v6.2, and transcribes locally in a process-isolated worker
  (`bin/tool --transcribe-worker`) so native inference errors never crash Atrium.
- **Zero-friction model reuse:** Checks HuggingFace's shared cache
  (`~/.cache/huggingface/hub/models--handy-computer--<repo>/snapshots/<rev>/<file>`) first,
  then `ToolData/dev.vitruvian.scribe/models/`, with resumable downloads, `blob.handy.computer`
  mirror fallback, and SHA-256 verification.
- **Live Atrium island integration:** Shows a live elapsed timer (`since`) on the closed
  island while recording, streaming preview text while speaking (throttled to <= 4 Hz),
  download progress, recent transcript history (SQLite), and auto-paste via `keystrokes/paste`
  with graceful clipboard fallback when Accessibility permission is missing (`-32003`).

## Build & Verify (macOS)

```sh
# Build the self-contained Protocol 2 extension folder
bazel build --config=macos-app //apps/extensions/atrium/vitruvian-scribe:tool-folder

# Run Swift unit tests, Protocol 2 conformance, version lockstep, and minos checks
bazel test --config=macos-app //apps/extensions/atrium/vitruvian-scribe:...

# Run offline WAV transcription smoke test (uses Metal on Apple Silicon)
bazel-bin/apps/extensions/atrium/vitruvian-scribe/built/vitruvian-scribe/bin/tool \
  --transcribe-wav /path/to/16khz-mono.wav
```

## Licensing & Brand Compliance

Vitruvian Scribe is MIT-licensed. Only MIT-licensed model catalog data, Silero VAD v6.2
weights, and `transcribe.cpp` C ABI headers are vendored. No Handy logos, icons, or brand
assets are included. See [`UPSTREAM.md`](./UPSTREAM.md) and
[`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).
