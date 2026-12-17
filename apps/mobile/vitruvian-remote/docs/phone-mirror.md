# Phone mirroring

Use the phone from the Mac in a window, the way iPhone Mirroring works for an
iPhone: the phone stays locked in your pocket while its apps run on the Mac's
screen, with sound, keyboard, trackpad and clipboard.

It is built on [scrcpy](https://github.com/Genymobile/scrcpy) (Apache 2.0),
which talks to the phone over Android's debugging connection (ADB).

## How it works

```
Mac                                        Phone (stays locked, screen off)
─────────────────────────────────          ─────────────────────────────────
Mirror Phone  ──▶ scrcpy ── ADB over ──▶   hidden second screen (virtual display)
                          Wi-Fi/Tailscale     └─ Remote's app grid (MirrorHomeActivity)
window ◀── video + audio ─────────────────       └─ the app you tap
keyboard / trackpad / clipboard ──────────▶
```

1. **Mirror Phone** finds `scrcpy` and `adb`, picks the paired phone among
   the devices ADB can see (connecting to one it finds on the network first,
   if none is connected), and starts scrcpy with:
   - `--new-display`: the phone's apps run on a hidden second screen, so the
     real screen stays off and locked. Verified on a Pixel 11 Pro Fold
     (Android 17, scrcpy 5.1): the keyguard stayed up the whole session
     while Settings ran and took taps on the hidden screen.
   - `--no-vd-system-decorations`: apps open full screen. With decorations,
     Android 17 put them in floating desktop windows on the hidden screen.
   - `--no-power-on`: starting a session doesn't light the phone's screen.
   - `--no-vd-destroy-content`: closing the window moves its apps to the
     phone's own screen instead of killing them, so nothing you were doing is
     lost (as on iPhone).
2. When scrcpy reports the hidden screen's id, the Mac opens Remote's
   **app grid** on it (`am start --display <id>`). The Pixel launcher shows
   only wallpaper on a second screen, and the full launcher renders black
   there, so Remote supplies the grid.
3. Tapping an app in the grid opens it on the same hidden screen.

The window is scrcpy's own. Its shortcuts: right-click is Back, middle-click
is Home, and ⌘ (left) is scrcpy's modifier key (⌘H Home, ⌘B Back, ⌘S App
Switch). Dragging a file onto the window copies it to the phone's Download
folder; dragging an APK installs it. Copy and paste go both ways.

Home on the hidden screen shows the bare wallpaper (Android, not us). **Show
Phone Apps** brings the grid back.

## Trying it without installing

`bazel run --config=macos-app //apps/mobile/vitruvian-remote/macmenu:mirror-probe -- 10`
opens one session for ten seconds and reports each step; its log is
`~/Library/Logs/vitruvian-remote-mirror.log`.

## Phone notifications on the Mac

Each notification the phone mirrors to the Mac (the phone's Phone Bridge
settings choose which apps) also shows as a macOS notification, posted
through Atrium. Clicking it opens it in the mirror, starting the mirror if
it isn't open:

1. The extension asks the Mac helper to open the notification on the hidden
   screen (`POST /v1/phone/notifications/action` with `action: open` and
   `display_id`). The phone fires the notification's own tap action there,
   so the conversation or item it is about opens, as a tap on the phone does.
2. Android may refuse to open an app from the background. So the Mac then
   checks which app is on top of the hidden screen. If it isn't the
   notification's app, the Mac opens that app's main screen there instead.

Each notification in the phone panel also has **Open on Mac**, which does the
same. **Settings → Show phone notifications on this Mac** turns the banners
off. They need Atrium with `notify.notice.tap`; an older Atrium shows the
banner without the click.

## Setup, once

The phone needs **Wireless debugging** on (Settings → System → Developer
options) and must be paired with this Mac once: **Pair Phone for Mirroring…**
takes the address and six-digit code from the phone's *Pair device with
pairing code* screen. The Mac needs scrcpy and adb:

```
brew install scrcpy && brew install --cask android-platform-tools
```

## What it does not do (yet)

| iPhone Mirroring | Here |
|---|---|
| Drag files from the phone to the Mac | Not yet: only Mac → phone. |
| Works after a phone restart with no setup | Android turns Wireless debugging off after a restart or a Wi-Fi change; turn it back on. |
| Unlocking the iPhone ends the session | Not checked yet on Android: the hidden screen is separate from the phone's own, so the session may carry on. |

## Security

Anyone with an ADB connection to the phone can already control it fully;
mirroring adds nothing to that. Pairing is per-Mac and lives in `~/.android`.
The app grid activity is exported (ADB's shell user must be able to start it)
and does nothing but list and open launchable apps.
