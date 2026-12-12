<!--
Copyright 2026 VitruvianSoftware
SPDX-License-Identifier: AGPL-3.0-or-later
-->

# Vitruvian Courier.app

The SwiftUI app. It runs and supervises the Go engine (`../engine`, bundled as `Contents/Helpers/vitruvian-courier-engine`) and talks to it over the protocol in `../protocol`. `BUILD` and `Package.swift` list the same targets; `scripts/test.sh` runs the tests under SwiftPM.

## Trying a change in a running app: the test copy

Unit tests can't show that a window really opens or a column really hides. To check that by hand, or with a script, run the test copy:

```sh
bazel run --config=macos-app //apps/desktop/vitruvian-courier/app:run_test_copy            # its data in $TMPDIR/courier-test/data
bazel run --config=macos-app //apps/desktop/vitruvian-courier/app:run_test_copy -- --data DIR
bazel run --config=macos-app //apps/desktop/vitruvian-courier/app:run_test_copy -- --seed group-threads   # full of made-up chats
```

It is the same app, built as `:VitruvianCourierTestCopy` with its own bundle identifier (`com.vitruviansoftware.courier.dev`) and name ("Vitruvian Courier Test Copy"), so it stays apart from the Vitruvian Courier you use:

- **Settings** (UserDefaults), the notification permission and the Login Items entry are its own, because macOS keys them by bundle identifier.
- **Data.** `run_test_copy` opens it with `VITRUVIAN_COURIER_DATA_DIR` set, which the app hands to its engine. It refuses `~/Library/Application Support/Vitruvian Courier` as the folder. Even started some other way, the test copy never falls back to that folder: without `VITRUVIAN_COURIER_DATA_DIR` it uses `~/Library/Application Support/Vitruvian Courier Test Copy` (`TestCopy` in `EngineLocation.swift`).
- **Keychain.** It keeps its Telegram keys under its own service, `com.vitruviansoftware.courier.dev.telegram`, so it never reads the installed app's.
- **The installed app** in `/Applications` is never touched: the copy is unpacked under `$TMPDIR/courier-test/app`, and `run_test_copy` refuses an app whose bundle identifier isn't the test copy's. Both can run at once.

Without `--seed` it has no networks until you add one, so the Chat and Message items that need a chat are greyed out.

**Opening it full of chats.** `--seed NAME` opens it with the made-up chats of `../seed/scenarios/NAME.json`
(`group-threads`, `direct`, `long-content`, `multi-network`, `empty`; an unknown name lists them), so a change to how
chats look can be checked by hand or by screenshot without signing in to anything. Its data folder is
`$TMPDIR/courier-test/seed-NAME`, emptied on every run, so each run starts from the scenario as written (with
`--data DIR` the folder is yours, and a scenario already played into it is not played again). The test copy bundles
`vitruvian-courier-engine-seeded`, the engine built with the `courierseed` tag: given `VITRUVIAN_COURIER_SEED` (which `run_test_copy`
passes), it runs fake networks under the scenario's real network names instead of the real bridges, and plays the
scenario once. Without `VITRUVIAN_COURIER_SEED` it is the ordinary engine. The released `:VitruvianCourier` bundles the plain engine,
which holds none of this code: `:release_engine_has_no_seed_test` checks both apps. The scenario format is in
`../seed/README.md`, and the view tests draw the same files (`SeedScenarioSnapshotTests`).

Quit it from its menu, or `osascript -e 'tell application id "com.vitruviansoftware.courier.dev" to quit'`. Its menus can be driven by System Events (`click menu item "Settings…" of menu 1 of menu bar item "Vitruvian Courier Test Copy" of menu bar 1 of process "Vitruvian Courier Test Copy"`), which is how the menu bar was checked item by item.

## AI providers

Vitruvian Courier can draft replies, rewrite text in different tones, translate messages inline, and summarize chats (including the `/draft`, `/translate`, `/summarize`, and `/ai` slash commands). AI is turned off by default. Nothing leaves your Mac until you turn it on, and Vitruvian Courier never sends AI output on your behalf—everything lands in the composer or AI pane for you to review, edit, or discard.

Where each action lives:

- **Draft a reply** and **Rewrite…** (tones): the **+** menu in the message box, or type `/draft`. The result shows above your text with **Replace**, **Insert** and **Discard**.
- **Translate**: right-click a message. It uses *Preferred response language*; a submenu offers your other enabled languages.
- **Summarize**: the chat's ⓘ menu or the command bar (⌘J). The summary opens in the AI pane.
- **Talk to Type**: `⌘⇧D`, the **+** menu in the message box, or the command bar (⌘J). Words go in at the cursor.
- **Transcribe a voice note**: right-click the voice note or click **Transcribe** next to its waveform.

### Providers and setup

Pick a provider in **Settings ▸ AI**. Choosing one turns AI on; choosing **Off** turns it off.

- **On this Mac (stays local):**
  - **Apple Intelligence:** Built-in on macOS 26 or later on supported Macs.
  - **Ollama:** Install and run Ollama; Vitruvian Courier detects it automatically.
  - **LM Studio:** Install LM Studio, start its local server, and Vitruvian Courier detects it.
  - **Unsloth Studio:** Start Unsloth Studio and paste its API key in Settings ▸ AI.
- **Cloud (bring your own key):**
  - **Anthropic:** Create an API key at [console.anthropic.com](https://console.anthropic.com).
  - **Google AI Studio:** Create an API key at [aistudio.google.com](https://aistudio.google.com).
  - **OpenAI:** Create an API key at [platform.openai.com](https://platform.openai.com).
  - **OpenAI-compatible:** Enter your endpoint base URL and optional API key.

### Talk to Type and voice notes

Speak into the message box instead of typing (Talk to Type). Start it with `⌘⇧D`, the **+** menu in the message box, or the command bar (⌘J). Press **Stop** or `⌘⇧D` again to finish, or press `Esc` to cancel. Spoken text is inserted at the cursor without replacing your draft. Nothing is ever sent automatically.

Turn voice notes into readable text. Right-click any voice note or click **Transcribe** next to its waveform. You can also turn on automatic transcription in **Settings ▸ AI** (off by default). When enabled, Vitruvian Courier automatically transcribes voice notes sent by other people as they appear on screen.

Where audio goes:
- **On this Mac by default:** Speech is recognized locally using Apple speech recognition. Audio never leaves your Mac and is never sent to Apple's servers. This works even when AI providers are turned off.
- **OpenAI Whisper (optional):** Turn on the Whisper toggle in **Settings ▸ AI** to transcribe audio using OpenAI. This requires an OpenAI API key. Audio is sent to OpenAI only when this toggle is on.

### Privacy and key storage

- **Keys in Keychain only:** API keys are stored exclusively in the macOS Keychain, never in config files or logs. The test copy keeps its own separate Keychain store.
- **Minimal text only:** Vitruvian Courier sends only the text messages needed for the immediate action (for example, the last 30 text messages for drafting a reply or the last 100 for a summary). Attachments, photos, and files are never sent.
- **No background queries:** Vitruvian Courier never queries an AI model automatically. Every request happens only when you explicitly invoke an AI action. The one exception is *Automatically transcribe incoming voice notes*, which you turn on yourself: with Whisper off it stays on this Mac; with Whisper on, those voice notes are sent to OpenAI.

### Troubleshooting

| Issue | What to check |
|---|---|
| **Not running** | Start the local app. Ollama listens on `127.0.0.1:11434`, LM Studio on port `1234` with its local server turned on, and Unsloth Studio on ports `8888`–`8908`. Vitruvian Courier only treats a port as Unsloth Studio when Studio's own file for it exists in `~/.unsloth/studio` (or `$UNSLOTH_STUDIO_HOME`), so start Studio normally rather than serving a model some other way. Click **Refresh** in Settings ▸ AI. |
| **Needs key** | Enter and save your API key in Settings ▸ AI. Cloud providers and Unsloth Studio require a key before use. |
| **Bad key** | Verify the API key pasted into Settings ▸ AI is correct, active, and has not expired or been revoked. |
| **Rate limited** | You reached your provider's rate or quota limits. Wait a few moments or verify billing on your provider console. |
| **No network** | Check your Mac's internet connection for cloud models, or confirm localhost server connectivity for local models. |

## Read aloud (Vitruvian Speaker)

Vitruvian Courier can read messages, summaries, and voice-note transcripts aloud.

Where to find it:
- **Messages:** Right-click a message and choose **Read Aloud**.
- **Summaries:** Click the **Read aloud** button beside Copy on an AI summary in the AI pane.
- **Voice notes:** Click the **Read aloud** button beside Copy on a voice-note transcript.

Where speech plays:
- **With Vitruvian Speaker installed** (the app in Applications, or the Vitruvian extension): Vitruvian Courier speaks on the outputs chosen in Vitruvian Speaker (Home speakers, this Mac, phone) and follows its quiet hours.
- **Without Vitruvian Speaker:** Vitruvian Courier uses this Mac’s voice.

### Per-chat announcements

When Vitruvian Speaker is installed, choose **Read Aloud on Vitruvian Speaker** in the chat's ⓘ menu or info pane:
- **Default:** Follows Vitruvian Speaker's general announcement settings.
- **Every Message:** Reads every message in the chat, including when Vitruvian Speaker's Vitruvian Courier setting is "Direct messages and mentions". "Skip messages I sent", quiet hours and snooze still apply.
- **Never:** Skips announcements for this chat on Vitruvian Speaker.

Muted chats are never read. Choosing **Never** silences only Vitruvian Speaker, not notifications. Slack and Google Chat chats that Vitruvian Speaker already reads through its own Slack or Google Chat connection are read there, not through Vitruvian Courier, so this choice doesn't apply to them.

### Integration settings

Check connection status in **Settings ▸ Integrations ▸ Vitruvian Speaker**. The status row shows "Installed · reads Vitruvian Courier messages aloud", "Installed · not reading Vitruvian Courier (turn it on in Vitruvian Speaker)", or "Not installed · Read Aloud uses this Mac’s voice". An **Open Vitruvian Speaker** button appears when Vitruvian Speaker is installed (it opens the Vitruvian app when Vitruvian Speaker is its extension).


## Vitruvian Courier's Telegram app ID

Telegram wants every app to register its own `api_id` and `api_hash`. Vitruvian Courier is built for people who will never type them, so a finished app carries Vitruvian Courier's own, and Telegram goes straight to its QR code.

**Where it lives.** Two files in the gitignored secret store (`tools/sync-env-secrets/README.md`), which is backed up in Bitwarden:

```
tools/sync-env-secrets/secrets/vitruvian-courier-release/COURIER_TELEGRAM_API_ID
tools/sync-env-secrets/secrets/vitruvian-courier-release/COURIER_TELEGRAM_API_HASH
```

The release uses the same two names as secrets of the `vitruvian-courier-release` GitHub Environment, which `infrastructure/pulumi/platform/repo-config` declares (only `main` and `vitruvian-courier-v*` tags may deploy to it) and `bazel run //tools/sync-env-secrets:apply -- vitruvian-courier-release` fills from this store.

**How to set them.** Register Vitruvian Courier's app at my.telegram.org (API development tools), then put each value in the store. The safe way, which fetches the store first so nothing already in Bitwarden is lost, is:

```sh
bazel run //tools/sync-env-secrets:set -- vitruvian-courier-release COURIER_TELEGRAM_API_ID
bazel run //tools/sync-env-secrets:set -- vitruvian-courier-release COURIER_TELEGRAM_API_HASH
```

Or create the two files by hand and run `bazel run //tools/sync-env-secrets:bw-push`. On another Mac, `bazel run //tools/sync-env-secrets:bw-pull` brings them down.

**How they get into the app.** Not through Bazel: a Bazel output can land in the remote cache, and the ID must not. Bazel builds an app with no ID in it. `scripts/inject-app-credentials.sh <path/to/Vitruvian Courier.app>` then writes `Contents/Resources/TelegramApp.plist` (`api_id` an integer, `api_hash` a string) into the built app and signs the app again. It takes the values from `COURIER_TELEGRAM_API_ID` and `COURIER_TELEGRAM_API_HASH` in the environment if both are set, else from the store files above (`VITRUVIAN_COURIER_SECRETS_DIR` names another folder). It checks them as the engine does and never prints them. With none, it says so and exits 1, unless `--allow-missing` is given: then it leaves the plist out and still signs the app.

Keeping the ID out of Bazel is about the build pipeline (no remote-cache entry holding it), not about hiding it from users: the `api_hash` of an app that ships is not a secret, and anyone can read it out of the app.

## KLIPY key (GIF search)

The GIF picker's online search and trending list use KLIPY (the service Beeper uses). KLIPY wants each app to carry its own key. It is handled exactly like the Telegram app ID above, and is never in git or in a Bazel output.

- **Where it lives.** `tools/sync-env-secrets/secrets/vitruvian-courier-release/COURIER_KLIPY_API_KEY` (gitignored, backed up in Bitwarden), and the secret of the same name in the `vitruvian-courier-release` GitHub Environment. Set it with `bazel run //tools/sync-env-secrets:set -- vitruvian-courier-release COURIER_KLIPY_API_KEY`.
- **How it gets into the app.** The injector (`inject-app-credentials`, which `:install` and `:publish` both run) writes `Contents/Resources/KlipyApp.plist` (`api_key`, a string) from `COURIER_KLIPY_API_KEY` in the environment, else from that store file, before it signs the app. It checks the key (letters, digits and `. _ ~ -`, at most 200) and never prints it. A key that is there but malformed fails the injection; a key that is missing does not: the plist is left out (a stale one from an earlier injection is removed), and the app hides online GIF search and offers recent GIFs and "Choose GIF from Mac…", as before.
- **What the app does with it.** `KlipyConfiguration` reads the plist at launch. Online search also needs Settings ▸ Messages ▸ "Search GIFs online" (on by default); off, the app asks KLIPY for nothing.

### Signing

The injector signs the app after it writes the plist, and it signs it the way the Vitruvian desktop app is signed. The point in practice: a Vitruvian Courier installed on this Mac has the same signature every time it is rebuilt, so macOS treats each new build as the same app. Keychain items (the saved sign-ins) and the privacy approvals you gave it carry over, and Gatekeeper sees a real developer's name instead of an unsigned app.

- **Which identity.** `VITRUVIAN_COURIER_SIGN_IDENTITY` if it is set (`-` forces an ad hoc signature). Otherwise the first "Developer ID Application" identity in the login keychain. Otherwise ad hoc, which is what CI has. The script prints which one it used ("Signed ... with Developer ID (team ...)" or "Signed ... ad hoc"), and nothing secret.
- **Inside out.** The engine (`Contents/Helpers/vitruvian-courier-engine`, identifier `com.vitruviansoftware.courier.engine`) is signed first, then the app with `Resources/VitruvianCourier.entitlements`. No `--deep` is used to sign (`codesign --verify --deep --strict` still checks the result). Extended attributes are stripped first.
- **Hardened runtime and timestamp.** With an identity, both signatures carry `--options runtime --timestamp`, which notarization needs. The timestamp comes from Apple's server, so a failed signing is tried up to three times. Ad hoc gets neither.
- **Attributes.** Both signatures also pass `--strip-disallowed-xattrs`, so an attribute that cannot be sealed (a download's quarantine flag, say) is dropped instead of failing the signing or, later, notarization.
- **Extra flags.** `VITRUVIAN_COURIER_SIGN_FLAGS` adds flags to both signatures, split on spaces.
- **Entitlements.** `Resources/VitruvianCourier.entitlements` holds only what the hardened runtime needs before macOS will even ask the person. Vitruvian Courier is not sandboxed (it ships directly, not through the Mac App Store), and its engine, a Go program with Signal's Rust library linked in, runs under the hardened runtime without any exception. Without these, the hardened runtime refuses the resource silently, with no prompt:
  - `com.apple.security.device.audio-input`: recording voice notes (milestone 4.5b) and Talk to Type. macOS still asks the person first.
  - `com.apple.security.personal-information.addressbook`: matching people with your Contacts, "Save to Contacts" (4.5a) and Send Contact… (the picker needs no permission; Contacts is asked only if the chosen contact has to be read again to be written as a vCard). macOS still asks first.
  - `com.apple.security.personal-information.calendars`: the Calendar pane and "Add to Calendar" (4.5a). macOS still asks first.
  - `com.apple.security.automation.apple-events`: sending an iMessage. The engine runs `osascript` to tell Messages to send, and Courier is the app macOS holds responsible for it. Paired with `NSAppleEventsUsageDescription` in `Info.plist`. macOS still asks first. Reading iMessage history needs Full Disk Access instead, which has no entitlement: it is switched on in System Settings.
  `CourierPermissionsTests` fails if a usage string loses its entitlement. A new entitlement goes in that file and one line here: what it is and why.

**First install after ad hoc builds.** Keychain items saved by earlier ad hoc builds had an access rule tied to that build's binary. The first Developer ID-signed Vitruvian Courier may ask once for permission to read them; click Always Allow. From then on, rebuilds carry the same team signature and do not ask.

Notarization and the DMG are the release's, below.

### Releases

A release goes through the desktop pipeline, the same way as Vitruvian Speaker. release-please opens a release PR from conventional commits under `apps/desktop/vitruvian-courier/` (config: `../release-please-config.json`; the version lives in `version.bzl`). When that PR merges, `.github/workflows/vitruvian-courier-release.yaml` runs, on a Mac:

```sh
bazel run //apps/desktop/vitruvian-courier/app:publish              # with RELEASE_TAG=vitruvian-courier-vX.Y.Z, in CI
bazel run //apps/desktop/vitruvian-courier/app:publish -- --dry-run # locally: package and check, publish nothing
```

It builds the app and the engine for arm64 and x86_64 (`--macos_cpus=arm64,x86_64`; a plain build stays one-CPU), refuses an app or engine that lacks either, adds the Telegram app ID, and hands the app to `//tools/desktop-package`: Developer ID signing (engine, then app, hardened runtime, `Resources/VitruvianCourier.entitlements`), notarization, the universal, arm64 and x86_64 DMGs, the ZIP, checksums, the GitHub Release upload and the Homebrew cask (`vitruviansoftware/tap/vitruvian-courier`). The publishing job runs in the `vitruvian-courier-release` environment, for the Telegram app ID; the Developer ID and notary key are repository secrets. A real release refuses to start without the Telegram app ID or the notary key; a dry run needs neither and leaves everything in `../dist/`. `scripts/src/publish.rs` lists what it reads.

```sh
bazel run --config=macos-app //apps/desktop/vitruvian-courier/app:install               # into /Applications
bazel run --config=macos-app //apps/desktop/vitruvian-courier/app:install -- --dest DIR # or somewhere else
```

`:install` unpacks `VitruvianCourier.zip`, runs the injector with `--allow-missing`, quits the Vitruvian Courier installed at the destination (matched by its exact path; if it has not quit in ten seconds its processes get SIGTERM, and after thirty the install gives up), moves the old app aside, puts the new one in, and checks it with `codesign --verify --deep --strict`. If anything fails, or the install is interrupted (Ctrl-C, SIGTERM), the old app is put back; and if an install was killed outright and left it aside, the next run puts it back first. The injector finds the store from the checkout you ran the command in (`BUILD_WORKSPACE_DIRECTORY`), and from a git worktree it uses the main checkout's store.

**What the app does with it.** At launch the engine gets, in order: the built-in `TelegramApp.plist` if it is there and fits, else a pair the person saved in the Keychain, else nothing. A development build without the plist shows a keys screen as the first step of linking Telegram, saves what is typed to the Keychain, restarts the engine, waits for Telegram to start, and goes on to the QR code. A build with the plist never shows that screen.

Out of scope for now: a saved pair that Telegram itself later rejects shows as an ordinary Telegram failure, not as a prompt for new keys.

### Updates

A released Vitruvian Courier updates itself (Settings ▸ About ▸ Updates; Vitruvian Courier ▸ Check for Updates…). It checks when it opens and once a day, unless that is turned off there. The check lists the `vitruvian-courier-v*` tags the way `git ls-remote` does, not through GitHub's rate-limited API, and offers the newest plain release newer than the one running. Installing downloads the universal DMG and refuses it unless it matches the `.sha256` the release publishes beside it, the DMG and the app inside carry Vitruvian Courier's Developer ID (bundle ID `com.vitruviansoftware.courier`, team `Q5MH753M3F`), Gatekeeper accepts the app as notarized, and its version is the tag's. The new app is copied beside the old one; a small script waits for Vitruvian Courier to quit, swaps them (putting the old one back if that fails) and opens Vitruvian Courier again. `Sources/VitruvianCourierCore/Updates.swift` has the details; its tests answer from a fake, so none reaches the network. A Vitruvian Courier in a folder the user can't write to says so and points at the release page instead.

## Permissions

After you link your first chat network, Vitruvian Courier shows one window that lists the macOS permissions it can use, each with a reason and a button to switch it on. The same list is in Settings ▸ Permissions, with live status, so you can come back to it. The window and Settings only look at the status; macOS asks when you click a row, or the first time a feature needs it. The one exception is Notifications: if you have seen the window before, Vitruvian Courier asks for it when it starts (macOS shows a dialog only if you never answered). If you have not, it waits until the window closes, so you are not asked twice. On a new install the window opens once you link a network, so the ask comes then. Skipping the window loses nothing else: each other feature still asks at the moment you use it. The two iMessage rows matter only if you link iMessage.

| Permission | Why | Optional |
|---|---|---|
| Notifications | Tells you about new messages, even when Vitruvian Courier is in the background. | No |
| Contacts | Shows names and photos from your contacts in chats, and lets you send a contact card. | Yes |
| Calendars | Shows your schedule in the calendar pane and adds events from dates in your messages. | Yes |
| Microphone | Records voice notes and lets you talk to type. | Yes |
| Speech Recognition | Turns your speech into text on this Mac for Talk to Type and voice-note transcripts. | Yes |
| Downloads folder | Saves the attachments you download to your Downloads folder. | Yes |
| Automation (Messages) | Sends your iMessages through the Messages app. Only needed if you link iMessage. | Yes |
| Full Disk Access | Lets Courier read your iMessage history on this Mac. Only needed if you link iMessage. | Yes |

The rows live in `Sources/VitruvianCourierCore/CourierPermissions.swift`; the step itself is the shared `//packages/macos-permissions` package. The window opens again only if a later version adds a permission to the list.

## Using Vitruvian Courier

Short notes on what you can do. Longer ones are in [`docs/`](../docs): [times, snoozing and label hours](../docs/time-and-reminders.md), [calls, people and contact cards](../docs/calls-and-people.md) and [keyboard shortcuts](../docs/keyboard-shortcuts.md).

### Open on the chat you left

When you quit and reopen Courier, the main window opens the chat it was showing. The chat opens at its newest message. If that chat is gone, you get the inbox as before. If you click a notification on launch, that chat wins. Windows you pulled a chat out into don't remember theirs.

### Rename a chat or change its photo, just for you

Right-click a chat, or use the pencil beside its name in the info pane, and choose **Rename for Me…** or **Change Photo for Me…**. Choose **Reset Name and Photo** to undo both. You can also find the first two in the command bar.

The new name and photo show in the inbox, the chat header, search and notifications. They stay on this Mac. Nothing is sent to the network, and nobody else sees them. The info pane says "Renamed to X for you".

### Message yourself

Open the command bar and type "Message yourself". You get one entry per connected account that has a chat with yourself, such as "Message yourself on Telegram". Choose it to open that chat, or create it.

Networks that have it:
- **Signal:** Note to Self.
- **Telegram:** Saved Messages.
- **WhatsApp:** your own number.
- **Google Messages:** your own number (one per SIM, and Courier tries each).
- **Slack:** a message to yourself.

Networks that don't: Google Chat, Discord, Facebook Messenger, Instagram, X, LinkedIn, Google Voice, Bluesky and iMessage. Their bridges have no such chat, or don't say who you are, so no entry shows. An account also needs to be connected, and WhatsApp needs its phone number known.

If two accounts are on one network, the entry names the account, by nickname if you gave one.

### Account nicknames

In **Settings ▸ Accounts**, choose **Edit Account Nickname…** on an account. Type a name such as "Work" or "Mum's phone". **Remove Nickname** takes it away.

The nickname replaces the account's usual name wherever Courier names the account: the account list, the small account tag after a chat's name, New Chat's network chips, notification settings, and the command bar. It stays on this Mac.

### Follow a thread

Following a thread means you are notified about its new replies.

- In an open thread, click the bell in the thread header (**Follow Thread** or **Unfollow Thread**). The same items are in the menu of a message that starts a thread, and in the command bar.
- **Follow All Threads** is in the pencil menu of a chat's info pane, the chat's context menu and the command bar. It follows every thread in that chat. **Unfollow All Threads** undoes it.
- Threads you start or write in are followed for you.
- A followed thread notifies on each reply. A chat lists it as "New replies in N threads" and in the unread-threads view (**Chat ▸ Show Unread Threads**, ⌘⌥U).
- A thread you don't follow stays quiet. A reply that @-mentions you still gets through.

Follow choices stay on this Mac.

### Motion

In **Settings ▸ Appearance ▸ Display & Typography**:
- **Autoplay GIFs.** When off, a GIF shows its first frame with a play badge. Hover over it or click it to play.
- **Animate avatars and emoji.** When off, animated stickers, avatars and emoji hold still.

Until you choose, each one follows the macOS **Reduce motion** setting. If that is on, they start off.

### Track Flight

A flight number in a message, such as "UA 123" or "DL1234", becomes a link to FlightAware. You can also right-click the message, open **More**, and choose **Track Flight UA 123**.

Courier looks for a two-character airline code and one to four digits. It reads the codes of well-known airlines on their own. Codes that are also everyday abbreviations (such as PR, VS, AC or UL) count only with a word like "flight", "gate" or "boarding" nearby. It never reads "AM 9", and it skips numbers that look like years. It can still miss an unusual format, or very occasionally link something that isn't a flight.

### Language

**Settings ▸ General ▸ Language** lists System and the languages Courier is written in. Today Courier ships in English only, so there is nothing else to pick yet. When you pick one, Courier shows "Restart Vitruvian Courier to change the language" and a **Restart** button. The change applies after the restart. It affects Courier only, not other apps.

### Coloured code blocks

Code in a fenced block, with a language after the opening backticks, is shown in colour. For example, a block that starts with three backticks and the word `swift`.

Colours are drawn for Swift, JavaScript and TypeScript, Go, Kotlin, Rust, C, C++, Objective-C, C# and Java, Python, shell, JSON, YAML and TOML, and diffs. Any other language stays plain. Code over 2,000 characters stays plain too. The colouring is only a guide. It reads patterns, not the language's real grammar, so it can be wrong at the edges. The text itself never changes. Vitruvian Code uses the same colouring ([`packages/syntax-highlight`](../../../../packages/syntax-highlight/README.md)).

### Settings that batch 8 added

| Setting | Where |
|---|---|
| Label Active hours, Away, Mentions notify while away | Edit Label… ▸ Schedule |
| Account nickname | Settings ▸ Accounts |
| Autoplay GIFs, Animate avatars and emoji | Settings ▸ Appearance |
| Language | Settings ▸ General |
| Multi Select, Select First 9, Show Unread Threads, Reload App, Send Feedback | Settings ▸ Hotkeys |

## Interface
- Internal implementation components
- Subdirectory: [Sources](./Sources/README.md)
- Subdirectory: [scripts](./scripts/README.md)

## Invariants
- None

## Side Effects
- None

## Verification
- Run: `bazel test //apps/desktop/vitruvian-courier/app/...`
