---
status: approved
date: 2026-12-12
approved_by: James ("Get started on the design spec and then go straight into implementing all the features so I can start playing and testing the new features.")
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

# Vitruvian Scribe meetings

## Why

Scribe dictates, and it can send a finished recording to a Colab GPU. It cannot record a call. James
wants meeting transcription like [Hex](https://anoma.ly/hex/) (MIT, `anomalyco/hex`): no bot joins the
call, the Mac records it, a local model writes the transcript as the call goes, and notes come out at the
end. He also wants more than Hex has: more than two speakers, summaries from the providers he already pays
for, and the transcripts kept forever unless he says otherwise.

## Decisions

| Question | Decision | Why |
|---|---|---|
| Adopt Hex itself, or build into Scribe? | Build into Scribe, and borrow Hex's design and numbers. | Hex is a whole Rust app with its own windows, hotkeys, paste, history and model runtime. An Atrium extension is a headless program that Atrium draws, so only Hex's ideas carry over, not its UI. Scribe already has the same runtime (transcribe.cpp 0.6.0), the same model catalog (Handy's), the island, history and Colab. |
| How is the far side of the call captured? | A Core Audio process tap: one mono, global tap of every process except Scribe and Atrium, read through a private aggregate device. | It needs no bot and no Screen Recording permission. Excluding Atrium drops its volume mixer's re-render, so an app the mixer adjusts is heard once (what Atrium's own recorder learned, issue #692). |
| Raise Atrium's minimum macOS to 14.2? | No. Scribe checks at run time and offers meetings on macOS 14.4 and later. | Atrium's recorder found that early Sonoma lacks the tap initialisers the SDK claims exist from 14.0, and gates its own taps at 14.4. A runtime gate keeps every other Atrium feature on 14.0. The tap is created through a small Objective-C header (written fresh for Scribe: Atrium's tap code is GPL-3.0 and Scribe is MIT), so the executable never links a symbol early Sonoma lacks. No ScreenCaptureKit fallback. |
| Live transcript: streaming or chunked? | Chunked, as Hex does. Each track is cut at pauses (3–14 s pieces) and each piece is transcribed by a dedicated meeting worker. | Pieces carry their own start and end times, which the transcript, the echo filter and the speaker pass all need. The meeting worker is a second `--transcribe-worker` process, so dictation keeps working during a call. |
| You and Them | The microphone track is "You"; the system track is "Them". | Free, exact, and what Hex does. |
| More than two speakers | After Stop, a diarization model splits the system track into speakers: Nemotron-3-Diarization (up to 8, 109 MB) by default, Streaming Sortformer (up to 4, 139 MB) as the alternative. Both run in transcribe.cpp 0.6.0, which Scribe already pins. Each "Them" segment takes the speaker it overlaps most. People can rename speakers. Colab (whisperX + pyannote) stays available for long or messy recordings. | Hex keeps every far-end voice under "Them". The diarize API (`include/transcribe/diarize.h`) is in the 0.6.0 runtime Scribe already downloads, so no new native code ships. |
| Echo (speaker sound reaching the mic) | A text filter: a "You" utterance that repeats a "Them" utterance within ±2.5 s (3 words in order, the last 2 words of the turn, or 60% word overlap) is hidden, not deleted. | Hex's numbers. It needs no voice processing on the mic, which would duck the call. |
| Storage | SQLite (`meetings/meetings.sqlite`) plus one folder of audio per meeting. | Scribe already uses SQLite for history. Search and the CLI/MCP read it without Atrium running. |
| Retention | Forever by default; 1 day, 7, 30, 90 or 365 days on request. Expired meetings and their audio go to the Trash, never straight to deletion. Exported Markdown is never touched. | James asked for "forever" as the default. The Trash is Hex's safety net. |
| Audio | Kept by default, compressed to AAC (about 11 MB an hour per track) once the meeting is processed. | Needed for re-diarizing, re-transcribing on Colab, and checking a line. |
| Export | A Markdown file per meeting in `~/Documents/Scribe Meetings` by default, written when the meeting is processed. Copy as Markdown, SRT, WebVTT or plain text from the meeting window. | Hex's layout, so tools that read Hex exports read ours. |
| Notes | Title, summary, key points, decisions, action items with owners, and chapters with timestamps. | Hex only writes a title and two sentences. |
| Notes provider | Configurable. Default "Automatic": Apple Intelligence where it is available, otherwise no notes until a provider is chosen. Choices: Apple Intelligence, Claude Code (the `claude` CLI and its subscription), Antigravity (the `agy` CLI and its subscription), Anthropic, OpenAI, Google Gemini and OpenRouter API keys, and Ollama (local). | James asked for subscriptions and API keys, defaulting to Apple Intelligence. Automatic never picks a cloud provider: a transcript leaves the Mac only after the person chooses where it goes. |
| API keys | Stored in `secrets.json` in Scribe's data folder, mode 0600, never logged, shown masked. | Released tool binaries are not code-signed, so a Keychain item would prompt again after every update. |
| Agent access | `bin/tool --meetings list/show/search/export` and `bin/tool --mcp`, a read-only MCP server with Hex's five tools. Settings shows the command, and a button adds it to Claude Code. | Same surface as Hex, so prompts written for one work on the other. |
| Detection | Optional, on by default: when a known call app (Zoom, Teams, Meet in a browser, Slack, FaceTime and about 30 more) holds the microphone, Scribe offers to record. It never records without being asked unless "Record automatically" is chosen. When the call app lets go of the microphone, a meeting started for it stops by itself after 30 s. | Hex's signals and timings: Core Audio's process list says which app is capturing input. |

## How a meeting runs

1. **Start** (island button, command bar, shortcut or a detection offer). Scribe checks macOS 14.4,
   the microphone permission and the speech model, creates the meeting row and its audio folder, opens
   the mic (same device setting as dictation) and the system tap, and starts the meeting worker.
2. **While recording.** Each track's 16 kHz mono audio goes to its WAV file and to a pause segmenter.
   A finished piece is transcribed with Silero VAD trimming (a piece with no speech is dropped, so
   silence and keyboard noise do not turn into words). Each segment is saved, the echo filter runs, and
   the island and meeting window update (at most three renders a second). If the system track is still
   exact silence after 20 s while the mic hears speech, Scribe says System Audio Recording may be off and
   offers its Settings pane.
3. **Stop.** Both tracks flush their last piece and the worker drains its queue. Then, each step showing
   its own progress:
   1. speakers: the diarizer runs on `system.wav` (and on `mic.wav` if "Several people share my
      microphone" is on) and segments are relabelled;
   2. notes, if a provider is set and "Write notes when a meeting ends" is on;
   3. Markdown export, if on;
   4. audio compression, if on.
   A step that fails records its error on the meeting and the rest still run.
4. **Retention** runs at start and hourly.

The diarization model downloads in the background the first time a meeting starts, so it is ready at Stop.

## Notes

The transcript is rendered as `[mm:ss] Speaker: text` lines. Providers with a large context window
(every cloud provider and both CLIs) get the whole transcript in one call, up to 400,000 characters.
Apple Intelligence (about 4,096 tokens) and longer transcripts are summarised in parts of 6,000 characters
(cloud: 300,000), each into terse notes with timestamps, and those notes are then combined. The model
answers with one JSON object; a reply that is not JSON is kept as the summary text. Prompts tell the model
to use only what the transcript says and to answer in the transcript's language.

Anthropic requests use the Messages API (`anthropic-version: 2026-10-21`, default model
`claude-opus-5-5`) with server-side refusal fallback (`fallbacks: "default"`) on the models that support it.

## UI

- **Island page:** a "Meetings" section. Idle: "Record Meeting", the last three meetings and "All
  Meetings…". Recording: the elapsed time, the last lines, Stop and "Live Transcript…". Processing: the
  current step. A detected call: "Record this call?" with Record and Not now.
- **Meetings window** (a new `window` panel): search and list, then one meeting: notes, chapters,
  speakers (tap to rename), actions (copy as Markdown, SRT, VTT or text; export; reveal in Finder; write
  notes again; find speakers again; transcribe on Colab; delete), and the transcript as conversation
  bubbles, "You" on the right.
- **Settings:** a "Meetings" section with the meeting speech model, speaker model, retention, audio,
  export folder, detection, the notes provider with its model, key and a Test button, and the MCP setup.
- **Closed island status:** "Recording meeting" with a running timer.

## Out of scope for this change

- Live speaker labels during the call (the diarizer runs after Stop). Added in a follow-up: see
  "Follow-up" below.
- Calendar matching and browser tab URLs (Hex reads both; Scribe detects by app only). Added in
  the same follow-up.
- Signal-level echo classification (Hex's energy correlation); the text filter covers the common case.
- Choosing one app or one output device to record.

## Verification

- Unit tests (`ScribeToolCoreTests`, macOS CI unit `mac-tools`): segmenter, echo filter, speaker
  assignment, exports, notes prompts and parsing, settings, the SQLite store, retention, detection
  timing, CLI parsing, MCP messages, and the meeting state machine with fake audio, worker and providers.
- Protocol 2 conformance with `VITRUVIAN_SCRIBE_DRY_RUN=1`, which now also fakes the system tap.
- The `minos` test keeps `bin/tool` loadable on Atrium's minimum macOS.
- By hand on a Mac (James): record a call with two or more remote speakers, stop, check speakers, notes,
  the Markdown file, `bin/tool --meetings show latest`, and the MCP tools from Claude Code.

## Follow-up: live speakers, calendar and browser tabs

Asked for once the first version shipped (Scribe 0.1.4).

| Decision | Choice | Why |
|---|---|---|
| Live speakers | Every 20 s, when new call speech has been transcribed, the diarizer runs over the last 4 minutes of the call track (read back from the WAV being written) on a worker of its own, so transcription never waits. `LiveSpeakerTracker` keeps one numbering for the call: a window's voice takes the number of the earlier voice it overlaps most where the windows meet (at least 0.5 s), else the next number. One voice stays "Them". The first time a second voice appears the whole call so far is relabelled; then only the window. A voice quiet for longer than the window shares nothing with the next one and comes back with a new number; the full pass after Stop still has the final say and puts it right. On by default; "Name speakers during the call". | A window keeps each pass short however long the call is; the overlap keeps "Speaker 2" the same person from pass to pass. |
| Browser tabs | Only for a browser already using the microphone, `osascript` reads its tabs' addresses in one Apple Event (Chromium browsers and Safari; Firefox has no AppleScript tabs), every 5 s, off the tool thread. A call address (Meet code, Teams, Zoom `/wc/` or `/j/`, Webex, Whereby, Jitsi, Slack huddle, Discord channel, FaceTime link) makes that browser trusted after 2 s instead of 20 s and names the meeting after the service. A refusal is shown in Settings and asked again after 5 minutes. | The Automation prompt comes up only when it can matter; landing pages and chats are not calls. |
| Calendar | EventKit, through Atrium's calendar permission (its notch calendar already asks for it); Settings › Meetings offers to ask when it has not been. The event under way (or starting within 10 minutes) with a meeting link or guests, the one starting nearest now, names the meeting (`titleSource` "calendar", which notes do not overwrite), adds `attendees` to the Markdown and the notes prompt, and makes any call app's microphone a call after 2 s. All-day events and events without a link or guests are not meetings. | The event's title is the name people use; guests help the notes model tell "Them" apart. |
| Permission prompts | Atrium's System Audio Recording, Microphone, Calendars and Automation prompts name Scribe's meeting uses, in every language (separate Atrium PR). | Tools run as Atrium's children, so macOS shows Atrium's prompts. |

