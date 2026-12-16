<!--
  Copyright (c) 2026 VitruvianSoftware
  SPDX-License-Identifier: MIT
-->

# Speaking on this Mac

Vitruvian Speaker can speak an announcement on the Mac it runs on, in a natural Siri voice, as well as
(or instead of) the Google Home speakers.

## Settings (`~/.gemini/speaker_broadcast.json`)

| Key | Type | Absent means | Meaning |
|---|---|---|---|
| `speak_home` | bool | `true` | Send announcements to the Google Home target, as today. |
| `home_cast_voice` | bool | `false` | When `speak_home` is on and `local_engine` is `gemini`, cast synthesized Gemini TTS (prebuilt or custom cloned voice) directly to the target speaker over local CastV2 + Bonjour (`_googlecast._tcp`), falling back to Google Home's native broadcast voice for `Whole Home` or if local casting is unreachable. |
| `speak_local` | bool | `false` | Also speak them on this Mac. |
| `speak_phone` | bool | `false` | Also speak them on the paired Android phone through Vitruvian Remote's Mac agent bridge. |
| `phone_voice_engine` | `phone` / `gemini` | `phone` | What speaks on your phone: Android's own text-to-speech (`phone`), or Gemini's speech model (`gemini`) sent as WAV audio alongside the text (falling back to the phone's own voice when no Gemini key is saved or Gemini fails). |
| `phone_pause_media` | bool | `false` | Pause media playing on the phone during a phone announcement. |
| `phone_headphones_only` | bool | `false` | Only speak on the phone when wired or Bluetooth headphones are connected. |
| `local_voice` | string | `com.apple.ttsbundle.siri_Aaron_en-US_premium` ("Aaron (Enhanced)") | `AVSpeechSynthesisVoice` identifier for the Mac. |
| `local_engine` | `apple` / `gemini` / `ai` | `apple` | What speaks on this Mac (and Cast-enabled Home speakers): a system voice, Gemini's speech model (`gemini-3.8-flash-tts`), or the AI voice that runs on this Mac (`ai`, Apple silicon only; it never casts). |
| `ai_voice` | string | `aiden` | The AI voice: a stock speaker (`aiden`, `ryan`, `serena`) or a saved voice's id from `ai-voices/` in the data folder. A saved voice that is gone speaks in the `local_voice`. |
| `gemini_voice` | string | `Kore` | The Gemini prebuilt voice name (`Kore`, `Puck`, `Aoede`, `Charon`, `Zephyr`, `Fenrir`, `Leda`, `Orus`), a built-in custom voice (`voice_vaoo7ayczx69` `Freeman`, `voice_o1be80ujj8bb` `James`), or the ID of a custom cloned voice (`voice_…`). |
| `custom_voices` | array | `[]` | Custom cloned voices (`{id, name, created_at}`), whose audio clips live in `voices/<id>/` alongside `secrets.json`. |
| `announcement_style` | `verbatim` / `listening` / `plain` / `briefing` / `casual` / `custom` | `verbatim` | How a coding agent's reply is worded. `listening` ("Written for listening") has a model say the whole reply for the ear and is used only when every fact survives; `plain`, `briefing`, `casual` and `custom` say it in a sentence or two. |
| `custom_style_prompt` | string | empty | The instruction for `custom`; empty reads the reply as written. |
| `style_model` | `apple` / `omlx` / `gemini` | `apple` | Which model rewords: Apple's on-device model (`apple`), a local oMLX OpenAI-compatible server (`omlx`), or Gemini (`gemini`, `gemini-3.5-flash`). |
| `omlx_url` | string | `http://127.0.0.1:8000/v1` | Base URL for the local oMLX server (`style_model: omlx`). Trailing `/` and optional `/v1` are normalized; calls `POST <baseURL>/chat/completions` and (when `omlx_model` is empty) `GET <baseURL>/models`. |
| `omlx_model` | string | empty | Model ID on the oMLX server (`style_model: omlx`). Empty auto-discovers the first chat model from `GET <baseURL>/models`, skipping `audio_tts`, `audio_stt`, `embedding`, and `reranker` models. |

On the Mac (Settings, the menu bar and the Vitruvian extension) `announcement_style` and `style_model` are one **Style** picker:
"As written", then each style "— on this Mac", then each style "— oMLX", then each style "— Gemini". Picking a row writes
both keys; nothing new is stored. The menu bar lists the Gemini rows only once a Gemini key is
saved, since it has nowhere to type one; oMLX rows are always listed because they need no Gemini key.
When `omlx` needs an API key, Vitruvian Speaker checks the `OMLX_API_KEY` environment variable first,
then `~/.omlx/settings.json` (`auth.api_key`), and omits `Authorization` when neither is set.
The phone still shows `announcement_style` and `style_model` as two pickers (plus `omlx_url` and `omlx_model` when `style_model` is `omlx`).

The Gemini API key is not a setting: it lives in `secrets.json` as `geminiApiKey` (0600, beside
the Slack and Beeper tokens), saved from Settings or with
`bazel run //apps/desktop/vitruvian-speaker:sync-secrets -- --gemini [--extension]`.

Absent keys keep today's behaviour exactly (home only), so an older config or an older phone app
changes nothing.

## Getting the voice

Download **Aaron (Enhanced)** once: System Settings → Accessibility → **Read & Speak** → System
voice → ⓘ → Voice → English (United States) → Aaron (Enhanced) → download (about 130 MB). The
Siri voices listed as "Voice 1…" (`com.apple.siri.natural.*`) are reserved for Apple-signed
processes and are invisible to Vitruvian Speaker; the "(Enhanced)" bundles are the same voices made
available to apps.

## Rules, in order

1. `enabled` false → nothing is spoken anywhere (unchanged).
2. Quiet hours → nothing is spoken anywhere, home or Mac (unchanged rule, now covering both).
3. Neither `speak_home` nor `speak_local` → nothing is spoken; the CLI prints
   "No outputs selected (home speakers and this Mac are both off)" and exits 0.
4. `pause_media` applies once when ANY output speaks: media pauses before, resumes after the
   longer of the two.
5. `announce_volume` applies to the home speakers only. The Mac speaks at the Mac's current volume.
6. Both on → both speak, started together. One failing never stops the other; the result reports
   each.
7. `speech_length` (full / summary …) and the speech-cleaning rules apply to both outputs.
   Cleaning also says code-style names in words, because every voice mangles them as written.
   Each word is rewritten only when the whole word has a strict code shape; email addresses and
   all other writing are left alone: `name@1.27.0` → "name version 1.27.0", `@scope/dashed-pkg` →
   "dashed-pkg", an unmistakable file path (lowercase folders with a dot folder, or three or more with a dashed one, ending in a file name) →
   its last part, `gemma4:26b` / `postgres:16` → "gemma4 26b" / "postgres 16", lowercase names
   with an underscore or three or more dashed parts → words, lowercase `mcp`/`cli`/`sdk`/`api` →
   capitals, ` & ` → "and", ` / ` between words → a pause (`SpeakableNames.swift`).
8. Voice: `local_voice`; if that voice is not installed, the best installed `en-US` voice by
   quality (premium > enhanced > default), and the choice is logged. Never silence because a
   voice is missing.
9. The Vitruvian Speaker process started by `speaker-broadcast` must not exit before the Mac has
   finished speaking.
10. `local_engine: gemini`: the announcement is sent to Gemini and the audio it returns plays from
    memory. No key, an error, or no answer within 12 s → the `local_voice` rule above speaks it
    instead, and why is logged. A paused-media hold is kept alive while Gemini answers, then held
    for the audio's exact length.
10b. `local_engine: ai`: the announcement goes to the local AI voice server, and its audio plays
    as it streams in. When the server is not ready it is started in the background and the
    `local_voice` rule speaks this announcement, logging "Preparing the AI voice"; only when it is
    installed and its model already downloaded does an announcement wait for it, at most 20 s.
    An error, or no audio within 15 s, falls back the same way. A failure after some audio was
    heard is logged and not repeated in the Mac voice; a cancelled announcement says nothing more.
    After the server fails (a model that cannot load, an install that cannot finish), it is not
    started again for a while: one minute, doubling with each failure in a row up to 30 minutes.
    Meanwhile announcements speak in the Mac voice at once; `--ai-voice-prepare`, Prepare now
    and `--ai-voice-design` start it straight away. One model is loaded at a time; a design or
    prepare that is waiting, and a speech in progress, keep their model loaded until they are
    done, so requests for different models that arrive together are each served in turn, first
    come first served: an announcement that arrives while an older request for another model
    waits does not hold that model up, and speaks in the Mac voice if its turn does not come
    within the 20 s. Requests are ordered to the fraction of a second, and an exact tie goes to
    the model already loaded, so a speech in progress never loses its model to a request made
    in the same second. The server stops after 5 minutes without use, counted from when its
    model became ready; installing and downloading never count as idle time. A prepare or
    design that is waiting ends, with the reason, when the server stops on purpose (the other
    Vitruvian Speaker chosen, a quit, idle) instead of starting it again; a server that went
    away without saying why is started again at most 3 times.
    On a Mac without Apple silicon it is never tried.
11. `phone_voice_engine`: defaults to `phone`, which sends only the text to the phone so Android's
    own `TextToSpeech` speaks it — no Gemini audio is generated for the phone (and Gemini is
    skipped completely unless Home Cast or this Mac needs Gemini audio). Choosing `gemini` sends
    synthesized Gemini audio alongside the text, falling back to text-only (the phone's own voice)
    when no key is saved or Gemini fails.
12. `announcement_style` rewords coding agents' replies only (the Stop hook's `--announce`); chat
    messages, Quick Announce and `--say` are read as written. When `style_model` is `gemini` (with
    a key) or `omlx` (local OpenAI-compatible server; strips `<think>...</think>` reasoning blocks
    if emitted), that model is tried first, then Apple's model, each for at most 4 s, then the
    reply as written. Whatever comes back is cleaned for speech again. `listening` gives each model
    its `listeningTimeouts` budget instead (10 s for Gemini, 15 s for oMLX, 30 s for Apple), since
    it says the whole reply, and speaks a rewrite only when `ListeningFidelity` finds every PR
    number, count, name, file and outcome of the reply in it and nothing new; otherwise the reply
    is read as written. Measure it on your own replies with
    `bazel run --config=macos-app //apps/desktop/vitruvian-speaker:style-lab -- --data "<data folder>"`. With a style on, the Stop hook always hands the whole
    reply to a detached `--announce`, since rewording can outlast Claude Code's 10 s hook limit.

## AI voice execution (GPU vs. Neural Engine)

The local AI voice server (`mlx-audio` running 4-bit Qwen3-TTS-12Hz-1.7B) runs
on the Apple silicon GPU through Metal (`mx.default_device() == Device(gpu, 0)`),
not on the Apple Neural Engine (NPU).

- **Why GPU instead of Neural Engine:** Autoregressive 1.7B speech generation is
  memory-bandwidth-bound during token-by-token decoding and uses dynamic
  sequence lengths with KV caching and 4-bit quantization. Apple silicon's GPU
  provides higher unified memory bandwidth and native MLX support for dynamic
  shapes, whereas the Neural Engine via CoreML is optimized for power efficiency
  on smaller, fixed-shape models (such as speech encoders or wake-word models)
  and typically trades away speed, load time, and maintainability for dynamic
  1.7B autoregressive transformers.
- **Expected runtime profile:** At rest with one model loaded, the server holds
  roughly 2.4 GB of unified memory (mostly GPU `IOAccelerator` allocations) at
  0% CPU. During active `POST /v1/audio/speech` synthesis, brief CPU bursts
  (often >100% across cores) and temporary scratch memory spikes are normal—that
  is Python's autoregressive orchestration loop, Metal command encoding, and audio
  encoding—and `ClearCacheMiddleware` (`mx.clear_cache()` + 256 MB Metal cache
  cap in `AIVoiceLauncher.swift`) drains the scratch buffers once the request
  finishes.

## Phone (Vitruvian Remote → Apps → Vitruvian Speaker)

Your paired phone uses its own on-device text-to-speech by default, with Gemini voice as an option
under **Phone voice**. The Mac agent reads and writes these settings in the same file as the Mac
app and extension (see `apps/mobile/vitruvian-remote/macagent/vitruvian-speaker.go`).

**When the phone is not connected** (the relay answers "no phone connected"), the announcement
is dropped for the phone and not queued: announcements are "right now" status, the snooze queue
would replay it on the outputs that already spoke, and it drains when snooze ends, not when the
phone returns. The outage is written to `~/.gemini/speaker_phone_link.json` (the extension's
`phone_link.json` in its data folder) as `{"connected": false, "since": "<ISO 8601 UTC>"}`, logged
once, and shown while phone output is on: "Your phone: not connected (since HH:mm)" with "Open
Vitruvian Remote → Settings → Phone Bridge → Run Phone Bridge" in `--status`, the menu bar and the
extension's island (whose mark turns to attention), and as `phone_connected` in `--state`
(`null` while phone output is off or nothing is recorded). The next announcement the phone takes,
or the running app or extension asking `GET /v1/phone` every 60 s, writes `connected: true`.
