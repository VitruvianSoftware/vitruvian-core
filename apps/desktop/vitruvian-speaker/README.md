# Vitruvian Speaker

Formerly **HomeSpeaker**. Releases up to 1.41.0 are tagged `home-speaker-v*`; later ones are `vitruvian-speaker-v*`.

<p align="center">
  <img src="docs/hero_banner.jpg" alt="Vitruvian Speaker Hero Banner" width="100%" />
</p>

A macOS menu bar app (and Vitruvian extension) that reads things aloud across
your **Google Home speakers and Nest displays**, **this Mac**, and **your
paired Android phone**: a spoken summary of each coding agent reply (Claude
Code, Antigravity, OpenCode, Codex), new Slack, Google Chat or Beeper messages, or
anything you type into the Quick Announcement box.

It lives in the menu bar (no Dock icon), talks straight to Google's hosted
Home API over HTTPS (or casts synthesized Gemini/custom-voice audio directly
to local Chromecast speakers on your LAN), and needs nothing else installed.

> **Deep dive:** [Shipping Qwen3-TTS on Apple Silicon Inside a Native Mac App](https://vitruviansoftware.dev/blog/2026/12/03/shipping-qwen3-tts-on-apple-silicon-inside-a-native-mac-app/)

---

## How it works at a glance

### 1. Control Surfaces, Mac Agent & Audio Outputs (Including Vitruvian Remote)

Vitruvian Speaker can be controlled from **five UI surfaces**—two in the standalone
macOS app, two in the Vitruvian desktop extension, and **from your phone via
[Vitruvian Remote](../../mobile/vitruvian-remote/README.md)**—and
can speak across **three independent audio outputs** (Google Home speakers, this
Mac, and your paired Android phone):

```mermaid
flowchart LR
    subgraph Surfaces["5 Control Surfaces"]
        S1["macOS Menu Bar Popover\n(MenuBarView.swift)"]
        S2["macOS Settings Window\n(SettingsView.swift)"]
        S3["Vitruvian Dynamic Island\n(Pages.swift · island)"]
        S4["Vitruvian Extension Settings\n(Pages.swift · settings)"]
        S5["Vitruvian Remote App\n(Apps → Vitruvian Speaker\nRemoteState.kt / AppsScreen.kt)"]
    end

    subgraph Agent["Mac Agent Bridge"]
        MA["macagent (vitruvian-speaker.go)\nGET/POST /v1/speaker\nPOST /v1/speaker/say\nPOST /v1/speaker/phone-say"]
    end

    subgraph Core["Vitruvian Speaker Active Door (App or Extension)"]
        CFG["Shared Config Contract\n(speaker_broadcast.json /\nToolData settings.json)"]
        ENG["Announcer + Stylist\n(Coding Agents · Slack ·\nGoogle Chat · Beeper · --say)"]
    end

    subgraph Outputs["3 Audio Outputs"]
        O1["Google Home & Nest Displays\n• Cloud Broadcast API, or\n• Local CastV2 WAV (home_cast_voice)"]
        O2["This Mac (speak_local)\n• Gemini TTS (Prebuilt + Custom Voices)\n• Apple System Voice"]
        O3["Your Android Phone (speak_phone)\n• Phone's own TextToSpeech (default) or\n  Gemini voice WAV over Vitruvian Remote Bridge"]
    end

    S1 & S2 & S3 & S4 --> CFG
    S5 <-->|"Tailscale HTTPS"| MA
    MA <--> CFG
    MA -->|"--say"| ENG
    CFG --> ENG
    ENG --> O1
    ENG --> O2
    ENG -->|"POST /v1/speaker/phone-say"| MA -->|"WebSocket phone.speak"| O3
```

### 2. Progressive-Disclosure Configuration Hierarchy

Across all five surfaces (macOS menu-bar popover, macOS Settings window,
Vitruvian Dynamic Island, Vitruvian Extension Settings, and **Vitruvian Remote**),
settings follow a single **progressive-disclosure hierarchy**—every dashed
branch stays hidden until its parent toggle is switched on, and single-select
lists render as compact dropdown selectors:

```mermaid
flowchart TD
    Surfaces["All 5 Control Surfaces\n(macOS Menu Bar · macOS Settings · Vitruvian Island · Vitruvian Settings · Vitruvian Remote)"] --> Master["Broadcasting (enabled)"]
    Master -- "OFF" --> Collapsed["Collapsed State: 'Broadcasting is off' + Quick Announce & Recent"]
    Master -- "ON" --> Outputs["Where to Speak (Outputs)"]
    Master -- "ON" --> Sources["What Speaks (Sources)"]
    Master -- "ON" --> Quiet["Quiet Hours (quiet_hours_enabled)"]

    Outputs --> SpeakHome["Home speakers (speak_home)"]
    Outputs --> SpeakMac["This Mac (speak_local)"]
    Outputs --> SpeakPhone["Your phone (speak_phone · Vitruvian Remote)"]

    SpeakHome -. "ON" .-> HomeControls["• Speaker Dropdown (1 row, not N rows)\n• Volume & Set Announce Volume\n• Cast Selected Voice (when Gemini TTS)\n• Manage Discovered Speakers (collapsible)"]
    SpeakMac -. "ON" .-> MacControls["• Pause Mac Media (+ Extra Seconds when ON)"]
    SpeakPhone -. "ON" .-> PhoneControls["• Phone Voice (Phone's own voice / Gemini voice)\n• Pause Phone Media\n• Headphones Only"]

    SpeakHome & SpeakMac -. "Any uses Voice Engine" .-> VoiceGroup["Voice Engine Dropdown (Apple / Gemini TTS)"]
    VoiceGroup -. "Gemini TTS" .-> GeminiControls["• Gemini Voice Dropdown (Prebuilt + Custom Voices)\n• API Key Status ('Saved · Replace…')"]
    VoiceGroup -. "Apple" .-> AppleControls["• Mac System Voice Dropdown"]

    Sources --> Agents["Coding Agents (Claude, Antigravity, OpenCode, Codex)"]
    Sources --> Chats["Chat Apps (Slack, Google Chat, Beeper)"]

    Agents -. "Any Agent ON" .-> AgentStyle["• Speech Length Dropdown\n• Style Dropdown (As written, then each style on this Mac, then each style with Gemini)"]
    AgentStyle -. "A Custom or Gemini row" .-> StyleModel["• Custom Prompt (only for Custom)\n• Gemini API Key (only for a Gemini row)"]

    Chats -. "Slack ON" .-> SlackCfg["• Slack Token ('Saved · Replace…')"]
    Chats -. "Google Chat ON" .-> GChatCfg["• Read Via Dropdown + Compact Auth Status"]
    Chats -. "Beeper ON" .-> BeeperCfg["• Announce Mode Dropdown\n• Beeper Token ('Saved · Replace…')\n• Network Filter Chips"]

    Quiet -. "ON" .-> QuietTimes["• Start Time & End Time"]
    Master -- "ON" --> SnoozeCfg["Snooze\n• Preset / Custom Length (snooze_default_minutes)\n• Queue While Snoozed (snooze_queue)"]
```

---

## Two ways to run Vitruvian Speaker

You can use Vitruvian Speaker as this menu bar app, as a Vitruvian extension, or
both installed, though only one of them speaks.

| | The app | The Vitruvian extension |
|---|---|---|
| What you see | A menu bar icon and a Settings window | A mark on Vitruvian's closed island, and pages in its island and Settings |
| Needs the other one installed | No | No. It runs on its own and does not use the app's files, except to copy them when you ask |
| Keeps its files in | `~/.gemini/` and `~/Library/Application Support/Vitruvian Speaker/` | The extension's own data folder (see [What's stored where](#whats-stored-where)) |

With only one installed, nothing changes. With both installed, both ask which
one to use, and nothing is announced twice. Until you answer, the app keeps
working as before and the extension waits. (The app only starts asking once
the updated extension has run once.)

- **Use the extension:** you see both sides and can copy your settings and
  sign-ins across. The app is then quit, and you are offered to turn off its
  Open at Login and to move it to the Trash.
- **Use the app:** the extension goes quiet by itself. The app cannot remove
  an extension, so it tells you how, in Vitruvian's Settings › Extensions.

Once you have chosen, only that one speaks on its own, reads chat and answers
the Claude Code hook. You can change your mind from either one's *Which
Vitruvian Speaker* row in Settings.

---

## Before you start

You need all three of these. The app cannot work without them.

| Requirement | Why |
|---|---|
| **macOS 14 (Sonoma) or newer**, Apple Silicon or Intel | The app is a universal binary. |
| **A Google Home with at least one speaker or display**, and a **Google Home Premium Advanced** subscription (US, English) | Google gates the Home API behind this plan. Without it the sign-in succeeds but the speaker list comes back empty. |
| **A Google Cloud project of your own** with the Home API enabled (and the Chat API, if you want chat announcements) — or an existing Antigravity login | Google requires every app that touches your home to identify itself, and the app is built so that identity is yours, not a shared one. See [Signing in](#signing-in). |

Optional, only for the features you turn on:

- **Claude Code, Antigravity, OpenCode or Codex** — for spoken summaries of each reply.
- **A Slack user token** with the `search:read` scope — for Slack announcements.
- **Google Chat access** — for Google Chat announcements. Either a second Google sign-in from the app (Google refuses to grant Home and Chat in one consent, so they are separate logins), or the `gws` CLI already installed and signed in.
- **Beeper Desktop**, running on the same Mac with its Desktop API on — for WhatsApp, Signal, Telegram, Google Messages and the other chats Beeper bridges. Make an access token in Beeper Desktop under *Settings → Integrations*, with **+** next to *Approved connections*.

---

## From your phone (Vitruvian Remote on Android)

If you also run [Vitruvian Remote](../../mobile/vitruvian-remote/README.md), its
**Vitruvian Speaker** module (`Apps → Vitruvian Speaker`) is a first-class remote control
and audio endpoint for Vitruvian Speaker through the paired Mac agent
([`macagent/vitruvian-speaker.go`](../../mobile/vitruvian-remote/macagent/vitruvian-speaker.go)):

- **Full remote configuration with dropdowns & progressive disclosure**: toggle
  master `Broadcasting`, switch outputs (`Home speakers`, `This Mac`, `Your
  phone`), toggle `Cast selected voice` (`home_cast_voice`), pick the default
  speaker from a single dropdown, choose `Local voice engine` (`Apple` or
  `Gemini TTS`), select any prebuilt or custom cloned `Gemini voice`, pick
  `How much to say` and `Announcement style` (`Verbatim`, `Plain`, `Briefing`,
  `Casual`, `Custom`) + `Style model`, control speaker/announce volume, toggle
  per-agent and per-chat sources (including Beeper network filters), and send or
  replay announcements.
- **Phone as an audio output (`speak_phone`)**: when **Your phone** is turned
  on, your phone speaks announcements aloud using Android's own text-to-speech by
  default—free and controlled by your phone's voice settings—or you can switch
  **Phone voice** to **Gemini voice** to stream synthesized Gemini audio alongside
  the text through `POST /v1/speaker/phone-say` (with automatic fallback to the
  phone's own voice if no key is saved or Gemini fails), with optional **Pause
  media on your phone** and **Only with headphones on** controls.
- **When the phone is not connected**: announcements made while the phone's
  link to Vitruvian Remote is down are dropped for the phone (the other outputs
  still speak) and are not replayed later, since they are "right now" news.
  Vitruvian Speaker says so once per outage: one log line, plus "Your phone: not
  connected" in `--status`, the menu bar, the extension's island and `--state`
  (`phone_connected: false`). To fix it, open Vitruvian Remote → Settings →
  Phone Bridge → Run Phone Bridge. The warning clears on the next announcement
  the phone takes, or within a minute of it reconnecting.
- **Zero-lag file sync**: `macagent` reads and atomically rewrites the active
  door's config (`~/.gemini/speaker_broadcast.json` or the Vitruvian extension's
  `ToolData/dev.vitruvian.speaker/settings.json`), and Vitruvian Speaker watches
  that file, so changes made on the phone appear in the Mac menu bar / Dynamic
  Island within a second.

---

## Permissions

The first time the app runs, a short step lists the macOS permissions Speaker
can use. Both are optional, and nothing is asked until you click a row.

| Permission | Why | Needed? |
| --- | --- | --- |
| Automation | Pauses what is playing while your speaker talks, then resumes it. Only used when "Pause media while announcing" is on. | Optional |
| Local Network | Finds your Google Home and Nest speakers on this network. Only used when "Use selected voice on Home speakers (Cast)" is on. | Optional |

The app is signed with the Automation entitlement, because without it macOS refuses the prompt silently.

To look at them again, or to turn one on later, open Settings > Permissions.
The step only appears when the app is the side in use. If Speaker is asking
which copy to run (the app or the Atrium extension) at launch, the permissions
step waits until the next launch. When the Atrium extension is the chosen side,
the step never shows in the app; Atrium's own Permissions settings cover it then.

## Speaker volume

The menu bar shows the selected speaker's volume, with a slider and a mute
button. Google reports a new level a few seconds after it changes, so the
slider waits for the speaker to confirm before settling.

**Announce at a set volume** (*Settings → General*, off by default) sets the
speaker to one level for each announcement and puts it back afterwards —
useful when a speaker is left at 10 % overnight, or loud from music. It only
puts the volume back if nobody changed it during the announcement, and it only
changes the volume at all while the menu bar app is running, since that is
what puts it back.

Not every speaker offers volume control through Google Home, and "Whole Home"
has no single volume; the menu says so rather than showing a number. An offline
speaker shows as offline, not with its last known level.

From a script: `VitruvianSpeaker --volume`, `--set-volume 0-100`, `--mute` and
`--unmute` print the default speaker's volume as JSON.

---

## Pause media while announcing

Optional, off by default: *Settings → General → Pause media while announcing*.
When Vitruvian Speaker is about to speak, it pauses whatever this Mac is playing —
YouTube in a browser, Music, Spotify, QuickTime — and resumes it once the
speaker has finished. Only what was actually playing is paused, and only that
is resumed; a video you restart by hand in the meantime is left alone.

- **Browsers need one setting**, because they only accept this through page
  scripts: Chrome, Brave, Edge, Arc and Vivaldi — *View → Developer → Allow
  JavaScript from Apple Events*; Safari — *Settings → Advanced → Show features
  for web developers*, then *Develop → Allow JavaScript from Apple Events*.
- **macOS asks once per app** ("Vitruvian Speaker wants to control Google Chrome").
  The *Test* button next to the setting pauses whatever is playing for three
  seconds, so you can answer those prompts before a real announcement.
- **Only sound counts.** A muted or silent video (the autoplay previews on
  GitHub, X, Reddit or YouTube's home page) is never paused; Vitruvian Speaker
  looks past it, in the tab in front and in background tabs, for what is
  actually playing.
- **Resume time is an estimate.** Google reports when it accepted an
  announcement, not when the speaker stopped talking, so Vitruvian Speaker allows
  for the chime and the speech, counted from the moment Google accepts it,
  and adds the *Resume N s after* margin. Raise it if media comes back before
  the speaker is done.
- Works for every announcement — Claude Code replies, Slack and Google Chat
  messages, Quick Announce and `VitruvianSpeaker --say` (so `speaker-broadcast`).
  `--say` hands the pause to whichever Vitruvian Speaker is in use, the app or the
  Vitruvian extension; with neither running, it pauses and resumes the media
  itself and returns once the media is back.

---

## Who an announcement is from

With several agent sessions running, every announcement sounds the same. *Settings → AI Agents → Say who it's from* can start each agent's announcement with where it came from:

- **Off** (the default): spoken as before.
- **App name**: "Claude: the build passed." (also "Antigravity:", "OpenCode:", "Codex:").
- **App and session name**: the same, plus the session when another session of the same app has spoken in the last 30 minutes: "Claude, Courier: the build passed." With one session running, you hear just "Claude:".

The session name is at most three words. For Claude Code it comes from the session's title, with the project prefix dropped ("vitruvian-core: Courier" is "Courier"), else its folder. For Antigravity, OpenCode and Codex it is the folder the agent works in. Only agents' announcements get a label: chat messages, Quick Announce and your own `VitruvianSpeaker --say` never do. Recent Broadcasts lists the message without the label.

## Speaking on this Mac

Vitruvian Speaker can read announcements aloud on this Mac too, or instead of the
Google speakers: *Settings → Speakers → Where to speak* has two switches,
**Home speakers** and **This Mac**, and a voice picker with a *Preview* button.
The menu bar shows where announcements go ("Speaking on Lake Office + This Mac").

- Off by default. An older config keeps behaving exactly as before: home
  speakers only.
- Both on: both start together, and one failing never stops the other. Quiet
  hours and *Pause media* cover both; media resumes after whichever finishes
  last. *Announce at a set volume* is for the home speakers only — the Mac
  speaks at its own volume.
- If the chosen voice is not installed, the best installed US English voice is
  used instead. More voices: *System Settings → Accessibility → Spoken Content
  → System Voice → Manage Voices*.
- `VitruvianSpeaker --say` waits until the Mac has finished speaking before it exits.

The settings, the rules and the phone side are in
[docs/local-speech.md](docs/local-speech.md).

### The AI voice (on this Mac)

Apple's Mac voices can sound flat. The **AI voice** is a third choice under
*Voice engine*, next to *Apple* and *Gemini*. It is an open speech model,
Qwen3-TTS, that runs entirely on this Mac through the Python package
mlx-audio. Nothing you hear is sent anywhere.

- **Needs a Mac with Apple silicon** (M1 or later) and about **9 GB of free
  disk**: a private Python environment, the 4-bit voice models at about
  2.3 GB each, and the listen-back check's model (below) at about 2.5 GB, all
  in `~/.cache/huggingface`. On an Intel Mac the choice is not
  offered; a copied settings file that asks for it speaks in the Apple voice
  and says why.
- **The first time takes a few minutes.** Vitruvian Speaker sets up the
  environment with [uv](https://github.com/astral-sh/uv) from a locked,
  hash-checked list of packages, then downloads the model. This happens in the
  background. Until it is ready, announcements are spoken in the Apple voice,
  so the Mac is never silent. *Prepare now* in Settings (or
  `VitruvianSpeaker --ai-voice-prepare`) starts it early. Settings shows
  whether it is *Not installed*, *Preparing…*, *Ready*, or what went wrong.
- **It frees its memory when idle.** The voice runs as a small local server
  that keeps one 4-bit model in memory at a time, about 2.4 GB (and caps MLX's
  Metal buffer cache). It stops after 5 minutes without an announcement (counted from
  when the last announcement finished, or from when it became ready, so a long
  first download never cuts it off), when the app
  quits, and when you switch between the app and the extension. The next
  announcement starts it again within seconds.
- **Runs on the Apple silicon GPU (Metal), not the Neural Engine.** MLX executes
  Qwen3-TTS on the GPU (`Device(gpu, 0)`) because autoregressive 1.7B
  token-by-token generation is memory-bandwidth-bound and relies on dynamic
  sequence lengths and 4-bit quantization—where the GPU has higher throughput
  and flexibility than CoreML/ANE (the Neural Engine shines on smaller,
  fixed-shape models). Brief CPU spikes during synthesis are expected from
  Python's token loop, Metal command dispatch, and audio encoding, and drop
  back to 0% once a clip finishes.
- **Only you can reach it.** The server listens on a socket file in a folder
  only your account can open, not on a network port, so web pages and other
  users on the Mac cannot use it.
- **The app and the extension each keep their own.** Each has its own copy of
  the environment and its own saved voices (in its own data folder, below);
  the models are downloaded once and shared through `~/.cache/huggingface`.
  Only the one you chose speaks.
- **Any failure falls back.** If the AI voice is still starting, breaks, or
  sends no audio within 15 seconds, that announcement is spoken in the Apple
  voice instead. If it breaks after you have started hearing it, the rest is
  dropped rather than the whole announcement being said again.
- **Each part is listened to before you hear it.** The model now and then
  garbles words, drops a phrase, or runs on into babble. So a long
  announcement goes in parts, and before a part plays, a speech-recognition
  model (Parakeet, run by the same local server) writes down what the audio
  says and compares it with the words. A part that does not match well enough
  is made again once; if it still does not, that part is said in your Apple
  voice, playing as it is made, and the rest goes on in the AI voice. Audio
  the check judged wrong never plays: if the Apple voice cannot say the part
  either, the better take plays only up to where its words stopped matching,
  or, when that is less than half the part, the part is left out. The next part is made and
  checked while the one before plays, so you only wait for the first, which is
  kept short: usually about 2 seconds before the first word, never more than
  4. A part that is not ready in time (a long first sentence, or another
  program busy on the GPU) plays unchecked as it arrives, as before, so the
  check never adds a gap. Once downloaded, the check is loaded each time the
  server starts, just before the voice, so the announcement that wakes the
  server is checked too; that adds under a second to its wait. The check's
  model is downloaded after the voice model the first time (Settings shows
  *Ready; downloading the listen-back check*), takes about 1.5 GB of memory
  next to the voice, and is skipped on Macs with less than 16 GB. Until it is
  ready, or if it cannot run (or takes more than 10 seconds to load),
  announcements play unchecked, as before.

**Voices.** Three stock voices come with it: Aiden, Ryan and Serena. You can
also make your own, from the command line for now (making them from Settings
is planned):

```sh
# From a description. Saves an 8-second sample of the new voice.
VitruvianSpeaker --ai-voice-design "Narrator" "An older American man with a deep, warm voice, speaking slowly and calmly."

# From 3 to 20 seconds of someone speaking, with the exact words they say.
VitruvianSpeaker --ai-voice-clone "Mum" ~/Desktop/mum.m4a "Hello love, it's only me, ring me back when you can."

VitruvianSpeaker --ai-voice-list          # stock and saved voices, with their ids
VitruvianSpeaker --ai-voice-remove mum-1a2b
```

**When one sounds wrong.** Every AI-voice announcement keeps a record on
this Mac from the moment it starts: `clip.json` with the exact words sent to
the voice, the voice and model, which agent or app it was for, how fast the
audio arrived, how long playback took, how it ended, and a timeline of how
far playback had got, what the listen-back check heard in each part (its
score, whether the part was made again, said in the Apple voice, cut where
its words stopped matching or left out, and why the Apple voice could not
say it), plus
`received.wav`, the audio as it played (at most ten minutes of it;
`clip.json` says how much was kept). One the Mac voice said instead, because the AI voice was not ready or
failed before you heard it, is kept too, as "fell back to the Mac voice",
with no audio. Only the newest 20 are kept. If one sounded wrong, press
**That one sounded wrong** (under *Recent Broadcasts* in the island, *Sounded
wrong?* in the menu bar app, the Atrium command *That announcement sounded
wrong*, or `VitruvianSpeaker --sounded-wrong`). That moves the latest one,
even one still playing (it moves when it ends), to `spoken-clips/flagged/`,
which keeps the newest 100 flagged clips. One left "playing" for over an
hour (the program stopped, or its last save failed) is marked abandoned,
keeping what audio it has, and is flagged or trimmed like any other. Each
entry in the history names the clip its announcement kept, and flagging
goes by that: the newest announcement heard on this Mac is the one flagged.
If it kept no clip (it was not in the AI voice, or could not be saved),
flagging says so and flags nothing, rather than the one before. Every flag names the
announcement it flagged, by time and first words, so you can see it is the
one you meant. The words tell whether the text
going in was bad, `received.wav` whether the voice garbled it, and the
timeline whether playback stretched or stalled it.

**This stores what was said.** The words and audio of your announcements,
which can include chat messages and agents' replies, are kept in your data
folder, readable only by your account (folders 0700, files 0600). Nothing is
sent anywhere. To stop it, turn off *Keep the last 20 AI-voice
announcements* under the AI voice in Settings (the setting
`keep_spoken_clips`), and delete `spoken-clips/` if you want the ones
already kept gone.

Then pick the voice in *Settings → Speakers*. A saved voice is a short sample
plus its transcript; the model copies the voice in the sample. **Only clone a
voice with the speaker's consent.** Use a clear recording of one person, with
no music behind them, and give the transcript word for word: a wrong
transcript makes the copy worse.

### Opt-in Colab GPU TTS Work Sessions (`--colab-tts`)

When you want full BF16 CUDA speech quality on Google Colab (or want to run AI
voices on an Intel Mac), you can start an opt-in Colab work session over a
loopback-only SSH tunnel (`127.0.0.1`). It requires `google-colab-cli`
(`colab`, installed via `bazel run //tools/devtool -- install colab`) and an
authenticated Colab account with an ed25519 or ECDSA SSH key.

```sh
# Start an L4 GPU session running Qwen3-TTS 1.7B BF16 (auto-expires after 60 min)
VitruvianSpeaker --colab-tts start --gpu L4 --model qwen3-tts-bf16 --idle-minutes 60

# Check live tunnel PID, expiry, and /health status (supports --json)
VitruvianSpeaker --colab-tts status [--json]

# Tear down the SSH tunnel and stop the Colab VM
VitruvianSpeaker --colab-tts stop
```

While a non-expired session is active, `AIVoiceSpeaker` streams 24 kHz PCM from
the loopback tunnel (including sending `ref_audio_base64` for saved cloned
voices). If the session is off, expired, or fails before the first audio chunk,
Vitruvian Speaker transparently falls back to the local Apple Silicon MLX runtime
or the Apple system voice. Session metadata is stored with `0600` permissions in
`<data>/colab-tts-session.json`.

### Offline Voice Lab & Regression Testing (`--voice-lab`)

Use `--voice-lab` to evaluate candidate Colab GPU models side-by-side (for
example against announcements you flagged with `--sounded-wrong`), or to offload
voice design and clone verification to an ephemeral Colab GPU job that always
runs `colab stop` when finished:

```sh
# Evaluate all flagged clips across Qwen3-TTS BF16, OmniVoice, and F5-TTS
VitruvianSpeaker --voice-lab eval --flagged --models qwen3-tts-bf16,omnivoice,f5-tts --gpu L4

# Or evaluate specific phrases with a chosen voice and output folder
VitruvianSpeaker --voice-lab eval --text "The build is green." --voice aiden --output ~/Desktop/voicelab

# Offload VoiceDesign or clone verification to an ephemeral Colab GPU job
VitruvianSpeaker --voice-lab design "Narrator" "A calm, warm American baritone." --gpu L4
VitruvianSpeaker --voice-lab clone "Mum" ~/Desktop/mum.m4a "Hello love, ring me back when you can." --gpu L4
```

`--voice-lab eval` downloads the synthesized WAVs and `report.json` (recording
`generation_seconds`, `audio_seconds`, `rtf`, `peak_amplitude`, `rms_db`, and
`clipped_samples`), and writes a self-contained `index.html` side-by-side audio
player in the output directory.

---

## Install

Vitruvian Speaker is **not notarized** — there is no paid Apple Developer ID behind
it — so macOS blocks a normal browser download on first launch. Use the
install script, which downloads the release, checks its published SHA-256,
and clears the quarantine flag:

```bash
curl -fsSL https://raw.githubusercontent.com/VitruvianSoftware/vitruvian-core/main/apps/desktop/vitruvian-speaker/scripts/install.sh | bash
```

Prefer to do it by hand? Download `VitruvianSpeaker-x.y.z-macOS.zip` from the
[Releases page](https://github.com/VitruvianSoftware/vitruvian-core/releases?q=vitruvian-speaker),
unzip it, drag `Vitruvian Speaker.app` to Applications, then **either**:

- open the app once, dismiss the warning, and click **Open Anyway** under
  *System Settings → Privacy & Security*; **or**
- run `/usr/bin/xattr -dr com.apple.quarantine "/Applications/Vitruvian Speaker.app"`
  (the full path matters: the `xattr` Python package shadows the system one
  and does not support `-r`).

You only do this once per install. Verify a download with
`shasum -a 256 -c VitruvianSpeaker-x.y.z-macOS.zip.sha256`.

---

## First run

Click the speaker icon in the menu bar. The popup walks you through two steps:

1. **Sign in to Google Home** — opens your browser; approve access; come back.
2. **Find speakers** — loads every speaker and display in your home.

That's it. Pick a default speaker, type something in *Quick Announcement*,
press Return.

### Signing in

Vitruvian Speaker talks to Google as *you*, through an OAuth client you control.
That is deliberate: a shared client would make one project the gatekeeper for
everyone's home, cap it at 100 users until Google verifies it, and put every
user's consent on someone else's screen. So the normal path is your own
Google Cloud project. It is a few minutes, once, and *Settings → Google Cloud*
walks through it:

1. **Create or pick a project** at console.cloud.google.com, on the Google
   account that owns your home.
2. **Enable the Home API** (APIs & Services → Library). Enable the **Google
   Chat API** too if you want chat announcements.
3. **Consent screen → External → Publish.** Left on *Testing*, Google expires
   the login every **7 days** — the app will tell you if that is what is
   happening.
4. **Create an OAuth client.** *Desktop app* needs nothing else. *Web
   application* must list every callback the app can use:
   `http://127.0.0.1:8765/callback` through `:8768/callback`.
5. **Paste the client ID and secret** into *Settings → Google Cloud*, then
   press **Sign In** under *General*.

Two shortcuts, when they apply:

- **Reuse an Antigravity login.** If the Antigravity Google Home connector is
  already signed in on this Mac, *Settings → General → Import Antigravity
  login* copies that session — and the OAuth client behind it — into
  Vitruvian Speaker's own owner-only secrets file. Nothing else is needed; the
  login refreshes on its own. (That client was registered with Antigravity's
  callback, so the in-app **Sign In** and Chat **Grant…** buttons will be
  refused until you add the loopback callbacks above to it.)
- **A release with a bundled client.** If a build ships one, Sign In works
  out of the box. Your own client, when saved, always takes precedence.

Sign out any time from *Settings → General*; it also revokes the token with
Google.

---

## Features

- **Speaker switching** — one click in the menu bar; *Whole Home* broadcasts everywhere.
- **Master switch, snooze & quiet hours** — automated announcements are held during quiet hours; snooze pauses automated announcements using a configurable default (`snooze_default_minutes`, 1–240 min; presets 15, 30, 60, 120 or custom) and can either drop them or queue them (`snooze_queue`) to speak in order once snooze ends (with `"While you were snoozed:"`, cap 50 items, 12-hour expiry). Things you type yourself or send with `--force` still play.
- **Coding agents (Claude Code, Antigravity, OpenCode, Codex)** — each agent has its own switch under *Broadcasting* and receives a single generated plugin maintained automatically on start-up by the active door (updated in place when files change, and removed when its integration is turned off or *Remove* is clicked). All three plugins share the same generated `vitruvian-speaker` skill (`SKILL.md`, whose command reference stays in sync with `speaker-broadcast --help`), the end-of-turn hook (`VitruvianSpeaker --<agent>-hook`), and their own copy of `speaker-broadcast` (a `bin/speaker-broadcast` shim that runs `--broadcast-cli`). Only Claude Code puts a plugin's `bin/` on its PATH, so only its skill says the bare `speaker-broadcast`; the Antigravity and OpenCode skills name their copy by its absolute path, which works whatever your PATH is (a test fails if a skill names a command its agent cannot reach):
  - **Claude Code**: generates a local directory marketplace in Speaker's data folder (`claude-marketplace/`, containing `.claude-plugin/marketplace.json` and `plugins/vitruvian-speaker/` with `.claude-plugin/plugin.json`, `hooks/hooks.json`, `skills/vitruvian-speaker/SKILL.md`, and an executable `bin/speaker-broadcast` shim that runs `--broadcast-cli`), registered as `vitruvian-speaker@vitruvian-speaker`. Installing the plugin removes Speaker's old `Stop` hook from `~/.claude/settings.json` so replies are never spoken twice; if the `claude` CLI is unavailable, Speaker falls back to `~/.claude/settings.json` and notes this in Settings.
  - **Antigravity**: writes `~/.gemini/config/plugins/vitruvian-speaker/` (`plugin.json`, `hooks.json`, `skills/vitruvian-speaker/SKILL.md`, and `bin/speaker-broadcast`).
  - **OpenCode**: writes `~/.config/opencode/plugins/vitruvian-speaker.ts` (`session.idle` hook) and `~/.config/opencode/skills/vitruvian-speaker/` (`SKILL.md` and `bin/speaker-broadcast`).
  - **Codex** (0.173 and later): adds one `Stop` hook to `~/.codex/hooks.json` (or `$CODEX_HOME/hooks.json`), beside any hooks other tools keep there, whose content and order stay as they were (the file's spacing is laid out again, in its own indent); a symlinked file is written through. Codex asks you to trust a new or changed hook once (open `/hooks` in Codex, or start it with `--dangerously-bypass-hook-trust` for a trusted run); until then it skips the hook. Codex gets no skill or `speaker-broadcast` copy. It speaks only turns started in the terminal UI or an editor: `codex exec`, subagents, scheduled automations and Codex run as a server stay silent. Settings warns when the older `notify` setting in `~/.codex/config.toml` also runs Speaker (every reply would be spoken twice) and can comment that one setting out. Remove takes out only Speaker's entry.
  Every hook skips a turn that already announced itself (`speaker-broadcast` or `VitruvianSpeaker --say`), and the same words are never spoken twice within 10 seconds.
  **Quiet sessions:** an automation that starts an agent session on its own (an orchestrator, a script, a scheduled job) can set `VITRUVIAN_SPEAKER_QUIET=1` in that session's environment, and no hook reads its replies aloud. It silences only the automatic read-aloud: `speaker-broadcast "..."` from that session still plays, so automations that announce on purpose keep working. Claude Code sessions driven by a program (`claude -p` and every Agent SDK entrypoint, `sdk-*`) are never read aloud either. Nor are headless Antigravity runs (`agy -p`, `--print`, or `--print-timeout`, the way the antigravity plugin's `agy-delegate` hands work to agy for another agent): the agent that started the run reports its result. Speaker tells them apart by the command line of the agy that ran the hook; a prompt piped into a bare `agy` leaves no such mark and is still read.
- **Slack / Google Chat** — off by default. Turn on under *Settings → Chats*; polling runs inside the app. Google Chat can be read through the app's own Google login (a separate "Grant" from Home — Google will not combine the two) or, if you already have it, the `gws` command-line tool; *Automatic* picks whichever is ready.
- **Beeper** — off by default, under the same tab. Vitruvian Speaker asks Beeper Desktop on this Mac (`http://localhost:23373`, read only) for new messages each poll and speaks direct messages and messages that mention you ("WhatsApp message from Alice: …"), or every message if you pick *Every message*. Muted and low-priority chats, reactions and your own messages are left out, and each Beeper network (WhatsApp, Signal, …) can be muted on its own with its switch under *Announce*, on the island, in *Settings → Chats* and in the Mac app's Settings. So nothing is said twice, Beeper's Slack chats for the workspace Vitruvian Speaker's own Slack token reads are skipped while the Slack switch is on (every Beeper Slack account, if that workspace is not known yet), and Beeper's Google Chat while the Google Chat switch is on; Google Messages (texts) is never skipped. If Beeper Desktop is not running the monitor says so and picks it up when it is. Each poll reads up to 200 new messages; if more arrive at once (after the Mac sleeps, say), Settings says some may have been missed, and muting busy chats in Beeper keeps them off the count.
- **Courier** — works like Beeper, reading Courier on this Mac (`courier_address`, with a token from Courier's *Settings → Integrations*). A chat's own choice in Courier wins over *Announce*: **Read Aloud on Vitruvian Speaker → Every Message** reads every message in that chat, even when only direct messages and mentions are read, and **Never** reads nothing from it. Muted and low-priority chats stay silent either way, and your own messages follow *Skip messages I sent*. Slack and Google Chat that Vitruvian Speaker reads with its own connection are read there instead, so a Courier chat's choice doesn't reach them.
- **Open at Login** — a standard macOS login item, toggled under *Settings → General*.
- **`speaker-broadcast` CLI** — in addition to the Claude Code plugin's `bin/speaker-broadcast`, Vitruvian Speaker ships and maintains `~/.local/bin/speaker-broadcast`, a symlink pointing directly at the executable of whichever Vitruvian Speaker is active (`Vitruvian Speaker.app` or Vitruvian's extension) for your own shell (it is on your PATH only if `~/.local/bin` is; no agent's skill relies on it). The one-line instruction Settings can add to an agent's own `CLAUDE.md` or `AGENTS.md` (for an agent with no Speaker plugin) names a separate copy by its full path: a two-line `bin/speaker-broadcast` shim in Speaker's data folder (`~/Library/Application Support/Vitruvian Speaker`, or the extension's ToolData folder), written with the line and re-pointed on launch if Speaker moves. On launch or when switching doors, the active side updates `~/.local/bin/speaker-broadcast` automatically (creating `~/.local/bin` if missing and replacing dangling or older Speaker/HomeSpeaker links, while never overwriting a regular file or an unrelated symlink). Run `speaker-broadcast "<message>"` to announce (auto-suppressed in Claude Code subagents/SDK CLI runs and Antigravity subagents), `-t/--target <alias>` for a one-off speaker override, `--force` / `-f` to speak during quiet hours or snooze, `--home-only` to speak only on the Google Home target, by Google Assistant broadcast, whatever the This Mac / phone / Home outputs and the Home speaker voice are set to (a cast voice would close what a Nest display is showing, such as a Vitruvian Hub dashboard; the Assistant broadcast plays over it), `--snooze [minutes]` / `--resume` to pause or resume automated announcements, `--on` / `--off` / `--toggle`, `-s/--set-target <alias>` (exact or loose match by lowercase/underscore substring of key, name, or room), `-l/--list`, `--status` (also printed when run with no arguments), or `-h/--help`. Direct `--broadcast-cli ...` invocation is also supported. All settings updates and announcements route through the active Vitruvian Speaker door's configuration.
- **Command line** — `VitruvianSpeaker --say "dinner is ready"` announces from a script (exit 1 on failure); `VitruvianSpeaker --say "dinner is ready" --no-history` speaks exactly the same but does not add it to the history (for a replay, and only valid with `--say`); `VitruvianSpeaker --discover` lists what the signed-in account can see, for troubleshooting an empty speaker list; `VitruvianSpeaker --chat-monitor start|stop` asks the running app to start or stop reading chat. The binary is at `/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker`.
- **For other programs: `--state` and `--apply`** — `VitruvianSpeaker --state --json` prints one JSON document with every setting (its current value, label, choices and whether it is shown), the speakers, sign-in and chat state, the coding-agent hooks and any warnings. It never contains a token or key, only whether one is saved. `VitruvianSpeaker --apply --json '{"contract_version":1,"operations":[…]}'` changes settings, secrets, snooze, chat networks, Antigravity token imports and coding-agent hooks through the same rules the Settings window uses (`set`, `setDefaultSpeaker`, `removeSpeaker`, `setSecret`, `snooze`, `setNetwork`, `setReadAnyway`, `importAntigravity`, `agentHook`, `removeLegacyAgent`, `saveOAuthClient`, `clearChatToken`, `reset`, `switchTo`) and answers with the new state. `agentHook` takes `"action"` of `install`, `remove`, `addInstruction` or `disableRival` (renames a second hook that makes every reply play twice, keeping the original beside it); `removeLegacyAgent` stops and deletes the old `com.james.chat-monitor` launch agent (and succeeds without doing anything when there is none), after which `--state`'s `legacy_launch_agent` is false. A bad value, an unknown key or any failing operation changes nothing; a `switchTo`, an `agentHook` or a `removeLegacyAgent` must be sent on its own, because they change files outside the settings. When a batch that saved, cleared or imported a secret succeeds, a running Vitruvian Speaker is told, so it re-reads its login and restarts its chat monitor. Only the Vitruvian Speaker you chose (the app or the Vitruvian extension's `bin/tool`, which takes the same flags) accepts `--apply`; the other one refuses and names the chosen one. Failures are JSON with exit 1. The document's shape is pinned by `testdata/state_v1.json`. Use these rather than editing Vitruvian Speaker's files directly.

---

## What's stored where

| File | Contents |
|---|---|
| `~/.gemini/speaker_broadcast.json` | The app's non-secret settings: speakers, default target, quiet hours, monitor toggles (the extension keeps its own, below). `speaker-broadcast` follows whichever door (`speaker_door.json`) is active rather than hardcoding one file. |
| `~/Library/Application Support/Vitruvian Speaker/secrets.json` | Google tokens, Slack token, Beeper token, OAuth client override. Mode `0600`. |
| `~/.gemini/speaker_history.json` | The last 30 announcements shown in the menu. |
| `~/.gemini/speaker_snooze_queue.json` | Queued announcements waiting while `snooze_queue` is enabled (app profile; cap 50). |
| `~/.gemini/speaker_door.json` | Which of the two, app or extension, you chose to use, and where the extension keeps its files. The one file both read. |
| `~/Library/Application Support/Vitruvian Speaker/ai-voices/` | Saved AI voices: one folder each, `reference.wav` and `voice.json` (name, transcript, how it was made, description, date). |
| `~/Library/Application Support/Vitruvian Speaker/spoken-clips/` | The newest 20 AI-voice announcements, one numbered folder each: `clip.json` (the words and what happened) and `received.wav` (the audio as it played; none when the Mac voice said it all). `flagged/` holds the newest 100 marked *That one sounded wrong*. Owner-only; off with `keep_spoken_clips`. Safe to delete. |
| `~/Library/Application Support/Vitruvian Speaker/ai-voice-runtime/` | The AI voice's private Python environment, its status, and its server's log. Safe to delete: it is made again when next needed. |
| `~/.gemini/speaker_monitor_status.json` | What the app's chat monitor is doing (running, last poll, last error, Slack identity, Google Chat reader, the Beeper networks read and skipped, the app's pid), written by the app. The extension writes its own, below, and its Vitruvian tool reads that one. Not settings: a crashed app leaves it saying "running", so a reader checks the app is up. |

The extension keeps the same four things in its own data folder instead,
`~/Library/Application Support/com.vitruviansoftware.vitruvian/ToolData/dev.vitruvian.speaker/`:
`settings.json`, `secrets.json` (mode `0600`), `history.json` and
`speaker_monitor_status.json`, and its own `ai-voices/`,
`ai-voice-runtime/` and `spoken-clips/`. The formats are the same as the app's. To
move settings or sign-ins between the two, use the copy offered in the
choice (or *Copy settings from…* in Settings), not a hand copy: it follows
rules a plain file copy does not.

To put the Slack token on this Mac from Bitwarden, run
`bazel run //apps/desktop/vitruvian-speaker:sync-secrets` for the app, or add
`-- --extension` for the extension. `--extension` finds the extension's folder
in `speaker_door.json`, and stops without writing anything if the extension
has not recorded itself there yet. Add `--beeper` (with or without
`--extension`) to put the Beeper token there instead, from the Bitwarden item
"Beeper Desktop API" (its custom field `token`, or its password).

Nothing leaves your Mac except requests to Google (Home API, OAuth, Chat API
if enabled) and Slack (if enabled). Beeper is read on this Mac only: the
token is sent to `localhost` and nowhere else. The app has no telemetry.

Why a file and not the Keychain: an app without a Developer ID has no stable
code identity, so Keychain items would trigger an "allow access?" prompt after
every update. An owner-only file is what `gcloud` and `gh` do.

---

## Building from source

```bash
cd apps/desktop/vitruvian-speaker

# Tests
bazel test --config=macos-app //apps/desktop/vitruvian-speaker:VitruvianSpeakerTests //apps/desktop/vitruvian-speaker:VitruvianSpeakerToolTests //apps/desktop/vitruvian-speaker:VitruvianSpeakerViewTests //apps/desktop/vitruvian-speaker:tool_conformance_test //apps/desktop/vitruvian-speaker:tool_version_test

# Debug build, run directly
swift build && .build/debug/VitruvianSpeaker

# Release package exactly as CI produces it (universal .app + zip + sha256)
./scripts/publish.sh --dry-run

# Bazel (monorepo)
bazel build //apps/desktop/vitruvian-speaker:VitruvianSpeaker
```

To embed an OAuth client in a package you build yourself, set
`VITRUVIAN_SPEAKER_GOOGLE_CLIENT_ID` and `VITRUVIAN_SPEAKER_GOOGLE_CLIENT_SECRET` before
running `publish.sh`; CI reads them from repository secrets of the same name.

Releases are cut by release-please from conventional commits under this
directory (tag `vitruvian-speaker-vX.Y.Z`). The version is stamped into
`Sources/VitruvianSpeakerCore/Version.swift` and `Resources/Info.plist` together;
a test fails if they drift.

---

## Known limitations

- **Not notarized.** First launch needs the one-time step above. Fixing this
  requires a paid Apple Developer ID.
- **No auto-update.** Re-run the install script to upgrade.
- **Google Home Premium Advanced is required** by Google for the Home API;
  this is not something the app can work around.
- **"Sounded wrong" after a full disk.** If the disk is so full that neither
  an announcement's clip nor its history entry can be saved, a flag sent from a
  different process (`--sounded-wrong`, the Atrium command) cannot know that
  announcement happened and flags the clip before it. The flag message always
  names the clip it flagged (its time and first words), so the mismatch is
  visible; a flag through the process that spoke still refuses.

---

## License

Copyright (c) 2026 VitruvianSoftware. MIT Licensed.

## Interface
- Internal implementation components
- Subdirectory: [Sources](./Sources/README.md)
- Subdirectory: [scripts](./scripts/README.md)

## Invariants
- None

## Side Effects
- None

## Verification
- Run: `bazel test //apps/desktop/vitruvian-speaker/...`
