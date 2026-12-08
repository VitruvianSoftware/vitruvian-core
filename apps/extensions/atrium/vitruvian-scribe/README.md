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
- **Google Colab GPU batch & diarization offload:** Offloads long meetings or audio/video files
  to an ephemeral Google Colab GPU via `google-colab-cli` (`colab`), running `faster-whisper`
  or `whisperx` + pyannote speaker diarization (`[00:00] Speaker 1: ...`) and always tearing
  down the Colab runtime on completion, error, or cancellation.

## Build & Verify (macOS)

```sh
# Build the self-contained Protocol 2 extension folder
bazel build --config=macos-app //apps/extensions/atrium/vitruvian-scribe:tool-folder

# Run Swift unit tests, Protocol 2 conformance, version lockstep, and minos checks
bazel test --config=macos-app //apps/extensions/atrium/vitruvian-scribe:...

# Run offline WAV transcription smoke test (uses Metal on Apple Silicon)
bazel-bin/apps/extensions/atrium/vitruvian-scribe/built/vitruvian-scribe/bin/tool \
  --transcribe-wav /path/to/16khz-mono.wav

# Offload a long meeting or video file to Google Colab GPU with speaker diarization
export HF_TOKEN=hf_...
bazel-bin/apps/extensions/atrium/vitruvian-scribe/built/vitruvian-scribe/bin/tool \
  --transcribe-colab /path/to/meeting.m4a \
  --gpu L4 \
  --model large-v3-turbo \
  --diarize
```

## Colab GPU Batch Offload (`--transcribe-colab`)

Install Google's official `colab` CLI first:

```sh
bazel run //tools/devtool -- install colab
colab auth login
```

CLI usage:

```sh
bin/tool --transcribe-colab <path> \
  [--gpu L4|T4|A100|H100] \
  [--model large-v3-turbo|large-v3|medium] \
  [--diarize] \
  [--language <code|auto>] \
  [--hf-token-env <VAR>] \
  [--no-history] \
  [--json]
```

- When `--diarize` is passed, Scribe reads the HuggingFace token from `HF_TOKEN` (or the
  variable named by `--hf-token-env`) and forwards it only to `colab exec` via `--env`
  without writing it to disk or logs.
- Transcripts are imported into Scribe's local `history.sqlite` under
  `~/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.scribe/history.sqlite`
  (overridable with `VITRUVIAN_SCRIBE_DATA_FOLDER`, or skipped with `--no-history`).
- Corresponding Atrium preferences (`colabGpuTier`, `colabModel`, `colabDiarize`) and the
  `transcribeFileOnColab` command/panel action are configured in Vitruvian Scribe settings.

## Licensing & Brand Compliance

Vitruvian Scribe is MIT-licensed. Only MIT-licensed model catalog data, Silero VAD v6.2
weights, and `transcribe.cpp` C ABI headers are vendored. No Handy logos, icons, or brand
assets are included. See [`UPSTREAM.md`](./UPSTREAM.md) and
[`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).
