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

## Meetings

Record a call without a bot joining it: **Record Meeting** on the island (or the
`Start or Stop Meeting Recording` command or shortcut). Needs macOS 14.4 or later.

- **Two tracks:** your microphone is "You"; everything the Mac plays, through a Core Audio
  process tap of every app but Scribe and Atrium, is "Them". macOS asks once for
  System Audio Recording for Vitruvian Atrium.
- **Live transcript:** each track is cut at pauses (3–14 s pieces) and transcribed on this Mac
  by a dedicated worker, so dictation keeps working during a call. Microphone lines that only
  repeat the call (speaker echo) are hidden.
- **Speakers:** Nemotron-3-Diarization (up to 8 voices, 109 MB) or Streaming Sortformer (up
  to 4) splits "Them" into Speaker 1, 2, …: during the call, every 20 s or so over its last four
  minutes on a worker of its own (keeping each voice's number from pass to pass; a voice quiet
  for longer than that may come back with a new one), and again over the whole call after Stop,
  which has the final say. Tap a speaker in the meetings window
  to name them. **Transcribe on Colab** re-does a long or messy call with whisperX + pyannote.
- **Notes:** title, summary, key points, decisions, action items and chapters. Automatic uses
  Apple Intelligence on this Mac when it is available. Or choose Claude Code (`claude`, your
  subscription), Antigravity (`agy`, your subscription), an Anthropic, OpenAI, Gemini or
  OpenRouter API key, **oMLX** (local MLX server at `http://127.0.0.1:8000/v1`, single-pass
  full-meeting summary, auto-discovering the first chat model and optional API key from
  `secrets.json`, `OMLX_API_KEY`, or `~/.omlx/settings.json`), or Ollama. API keys are stored in
  `secrets.json` in Scribe's data folder (owner read/write only).
- **Kept:** forever by default (or 1 day to 1 year: older meetings go to the Trash with a
  Markdown copy). Audio is kept and compressed to AAC. A Markdown file per meeting goes to
  `~/Documents/Scribe Meetings`; copy as Markdown, text, SRT or WebVTT from the window.
- **Call detection:** when Zoom, Teams, Meet in a browser, Slack, FaceTime or another call app
  takes the microphone, Scribe offers to record (or records, if you choose), and stops a
  meeting it started for that call 30 s after the call ends. A browser or chat app is trusted
  after 20 s, a call app after 2 s; a browser with a Google Meet, Teams, Zoom, Webex, Whereby,
  Jitsi, Slack huddle or Discord call open in a tab is trusted after 2 s too, and the meeting is
  named after the service. Scribe reads the tab addresses (with AppleScript; Chrome, Edge, Brave,
  Arc, Vivaldi, Opera and Safari, not Firefox) only of a browser using the microphone, so macOS
  asks for Automation for that browser only then.
- **Calendar:** the event under way that has a meeting link or guests names the meeting (notes
  keep that title) and lists who was invited, in the Markdown and for the notes model; during
  one, any call app is trusted after 2 s. It uses Atrium's calendar access (the notch calendar's),
  or asks for it from Settings › Meetings.

### Meetings from the command line and AI agents

```sh
bin/tool --meetings list --since 7d
bin/tool --meetings show latest --md        # --text, --srt, --vtt, --json, --from 10:30 --to 25:00
bin/tool --meetings search "launch date"
bin/tool --meetings export latest --out notes.md
bin/tool --meetings notes latest            # write notes now, with the provider in Settings
```

`bin/tool --mcp` is a read-only MCP server over stdio with `list_meetings`,
`search_transcripts`, `get_transcript`, `get_meeting_notes` and `get_chapters`. Settings ›
Meetings shows the `claude mcp add` command for your installed copy and has **Add to Claude Code**.

Design: [`docs/superpowers/specs/2026-12-12-scribe-meetings-design.md`](../../../../docs/superpowers/specs/2026-12-12-scribe-meetings-design.md).
Meeting behaviour (two tracks, pause chunking, echo rule, detection timing, export layout,
MCP tools) follows [Hex](https://github.com/anomalyco/hex) (MIT); no Hex code is included.

## Licensing & Brand Compliance

Vitruvian Scribe is MIT-licensed. Only MIT-licensed model catalog data, Silero VAD v6.2
weights, and `transcribe.cpp` C ABI headers are vendored. No Handy logos, icons, or brand
assets are included. See [`UPSTREAM.md`](./UPSTREAM.md) and
[`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).
