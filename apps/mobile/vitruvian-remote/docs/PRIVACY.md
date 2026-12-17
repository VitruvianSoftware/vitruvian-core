<!--
  Copyright (c) 2026 VitruvianSoftware
  SPDX-License-Identifier: MIT
-->

# Privacy

This phone talks to the Macs you add, to Vitruvian Software's crash server if crash reports are on, and to vitruviansoftware.dev to check for updates when you open About. Tapping **Update** downloads the new version from Vitruvian's releases on GitHub; nothing is downloaded or installed until you tap it. It has no user account, no cloud dashboard, and no ad libraries. Crash reports are on by default and can be turned off in the app.

## The short version

- **No account and no ads.** You do not sign in, and no ad SDK is included in the app.
- **Crash reports are on by default.** If the app crashes, it sends a report to Vitruvian Software's crash server. You can switch this off in **Settings → About → Privacy**.
- **Your Macs stay yours.** Mac telemetry and control requests go only to the Macs you add, using the addresses and pairing tokens saved on your phone.
- **Bluetooth is for input.** Trackpad movement and key presses go directly to your paired Mac over Bluetooth.
- **Phone Bridge is off by default.** AI agents on your Mac cannot read texts, contacts, call history, location, notifications, or the screen until you turn Phone Bridge on and grant those permissions.
- **Alerts use your own ntfy server.** The phone does not contact ntfy; your Mac helper posts alerts only if you configure ntfy on the Mac.
- **Dictation uses your phone's speech service.** Tapping **Mic** hands audio to the system speech recognizer.
- **Donate and links open in your browser.** The app does not process payments or embed a payment SDK.

## What leaves the phone

1. **Crash reports (on by default).**
   If the app crashes, it sends a report to Vitruvian Software's own crash server (`sentry-ingest.ipv1337.dev`) so we can fix the problem. A report contains the error and where in the app it happened, the time, the app and Android versions, your phone model, screen size and total memory, and a random report ID. It never contains your texts, contacts, files, what you type, your Macs' addresses, or a record of what you did in the app. The app doesn't add your IP address, and the crash server is set not to store it.

   You can turn crash reports off at any time under **Settings → About → Privacy** using the **Send crash reports** switch. Turning it off stops reports right away, deletes any that haven't been sent yet, and keeps crash reporting off when the app opens.

2. **The Macs you add.**
   Mac telemetry, command, and Phone Bridge requests go only to the Macs you add. For each Mac you add, the phone stores its address and pairing token and connects over your local network or Tailscale.

3. **Wake on LAN.**
   When you tap **Wake on LAN** on an unreachable Mac (or when **Send Wake-on-LAN when your Mac stops answering** is enabled in **Settings**), the phone sends a Wake-on-LAN magic packet over UDP (port 9) on your local network.

4. **Bluetooth & Input Fallback.**
   Trackpad gestures and key presses are sent to your paired Mac over Bluetooth HID when connected. When Bluetooth HID is unavailable (or **Mac Agent fallback** is selected), Remote sends pointer deltas, keys, and Unicode text directly over your authenticated Mac helper connection (`/v1/input/{pointer,text,key}`); no keystrokes are logged to disk by the Mac helper. Nothing else in the app uses Bluetooth for data.

5. **Phone Bridge (off until you turn it on).**
   Phone Bridge starts turned off. When you switch **Run Phone Bridge** on in **Settings → Phone Bridge**, the phone holds an outbound connection to your paired Mac helper so AI agents and your Atrium companion UI on your Mac can read texts, contacts, call history, and location, and use notifications and screen control, within the permissions you grant:
   - Reading tools (`phone.status`, `phone.media.state`, `phone.volume.get`, `phone.commands.list`, `files.roots`, `files.list`, `files.stat`, `files.read`, `notifications.list`, `sms.list`, `sms.threads`, `sms.thread`, `sms.attachment`, `contacts.list`, `contacts.search`, `calls.log`, `location.current`, `screen.screenshot`, `screen.tree`) run without an interactive prompt and are recorded in the call log. Phone folders are shared only when explicitly granted via Android's Storage Access Framework (`ACTION_OPEN_DOCUMENT_TREE`) in **Settings → Phone Bridge → Shared Phone Folders (SAF)** and can be revoked at any time.
   - Action tools (`apps.open`, `notifications.dismiss`, `notifications.open`, `phone.media.control`, `phone.volume.set`, `phone.lock`, `phone.command.run`, `phone.keyboard.input`, `phone.clipboard.push`, `phone.clipboard.set_image`, `files.write`, `screen.tap`, `screen.long_press`, `screen.swipe`, `screen.type`, `screen.key`, and muting the ringer via `phone.telephony.action`) are refused unless you open the trust window (**1 hour**, **8 hours**, or **Always** after confirmation). Clipboard image sync (`<= 10 MiB` PNG/JPEG) respects macOS password-manager marker types (`ConcealedType`, `TransientType`, `AutoGeneratedType`) and transfers only directly between your phone and paired Mac. The opt-in **Vitruvian Remote Keyboard (IME)** stays disabled in Android Settings until you explicitly enable and select it, only receives Mac-originated text/keys sent through `phone.keyboard.input`, and never records or uploads keystrokes.
   - Outbound tools (`sms.send`, including multi-recipient and MMS image replies, `calls.dial`, `notifications.reply`, `files.delete`, and declining/replying via `phone.telephony.action`) ask you to approve each request on the phone (waiting up to 60 seconds), unless the trust window (**1 hour**, **8 hours**, or **Always**) is open.
   - Opt-in KDE Connect LAN interop stays disabled by default on the Mac helper (`VITRUVIAN_REMOTE_KDECONNECT_LAN=1` / Atrium **Settings → Integrations**), pairs peers only after explicit confirmation with SHA-256 verification keys and pinned P-256 certificates stored locally with `0600` permissions, and restricts outbound shares (`POST /v1/kdeconnect/share`) and actions (`POST /v1/kdeconnect/action`) to explicitly paired LAN peers over pinned mutual TLS.
   - Live comms mirroring (**Mirror notifications to Mac**, **Share live call state & caller ID**, **Mirror incoming SMS alerts**) starts off by default. Only when you enable a switch (and grant its Android permission) does the phone forward those real-time events directly to your paired Mac helper over your private connection. Notification mirroring supports a local per-app allowlist/blocklist and per-app Mac auto-rules (`~/.config/vitruvian-remote-agent/rules.json`, mode `0600`) to suppress mirroring or pause/mute the Mac, and suppresses ongoing or sensitive alerts; notification text, reply bodies, and SMS contents are redacted from Mac helper and phone audit logs.
   - Low-phone-battery Mac alerts (`~/.config/vitruvian-remote-agent/battery-alert.json`, mode `0600`) evaluate incoming battery telemetry locally on your Mac helper and never leave your private tailnet/LAN.

   The Phone Bridge page displays the last 20 requests from the local audit log.

6. **Alerts through ntfy.**
   The phone does not contact any ntfy server. If you configure ntfy on your Mac (`--ntfy-url` and `--ntfy-topic`), the Mac helper sends alerts directly to that ntfy server.

7. **Dictation.**
   Tapping **Mic** opens your phone's built-in speech recognizer, the same service your keyboard uses. Vitruvian Remote does not request the microphone permission itself. Which speech app processes your voice, and whether it sends audio to a remote provider, depends on that app and your phone settings.

8. **Donate and external links.**
   Tapping **Donate** or any external link in **Settings** or **About** opens that web address in your phone's browser. Vitruvian Remote includes no payment SDK and does not handle payment details.

## What stays on the phone

Your saved Macs (addresses and pairing tokens), app preferences (theme, refresh interval, safety switches, opt-in clipboard auto-sync switch, crash-report setting, trackpad tuning, shown modules, hidden widgets, custom macros), up to 20 recent console commands, and up to 100 Phone Bridge audit entries (with text, message, body, and prompt arguments clipped to 40 characters and full summaries capped at 80 characters) are kept in the app's private storage on your phone. When Phone Bridge is connected to your paired Mac, live battery level, charging state, active network type/signal bars, and (when Notification access is granted) active phone media metadata (`media.changed`, including optional bounded album artwork thumbnails) are sent directly to that Mac over your private connection and are never sent to Vitruvian Software or third parties. Clipboard sync stays off by default until you turn it on explicitly.

## Changes to this document

This page describes how the current version of Vitruvian Remote behaves. When behavior affecting privacy changes, this document is updated alongside the code.

## Questions

If anything here is unclear, open an issue in [GitHub issues](https://github.com/VitruvianSoftware/vitruvian-remote/issues).
