# Phone mirroring

Use the phone from the Mac in a window, with sound, keyboard, trackpad and
clipboard. By default, **Phone Screen** mode mirrors the phone's real display
(`display_id = 0`) so you see your actual home screen, widgets, and active app.
Switch to **Hidden Screen** mode from the window's title bar or **Phone** menu
(`⌥⌘M`) to run apps on a hidden virtual display while the phone stays locked in
your pocket, the way iPhone Mirroring works. Files go both ways by dragging:
onto the window to send them to the phone, and out of the window to bring them
to the Mac. You can also pin the window **Keep on Top** from the title bar or
**Window** menu (`⌥⌘P`).

The window is Remote's own (Swift, AppKit). On the phone it runs the server
half of [scrcpy](https://github.com/Genymobile/scrcpy) 5.1 (Apache 2.0), which
Remote ships pinned; the Mac does not need scrcpy installed, only `adb`.

## How it works

```
Mac                                              Phone (stays locked, screen off)
───────────────────────────────────────          ──────────────────────────────────────
Phone Mirror window                               scrcpy-server 5.1 (runs as ADB's shell user)
  video  ◀── H.264 ─────────────┐                   └─ hidden second screen (virtual display)
  sound  ◀── Opus ──────────────┤ adb forward          ├─ Remote's app grid (MirrorHomeActivity)
  input, clipboard ─────────────┤ (one TCP port        └─ the app you tap
                                │  per socket)
  drag out ◀── files ───────────┘ adb forward ──▶ Remote's mirror bridge (MirrorBridgeService)
                                                    └─ drop strips at the hidden screen's edges
```

1. **Mirror Phone** (menu app or the Atrium extension) finds `adb` and picks
   the paired phone, as before, and starts the window program
   (`vitruvian-phone-mirror`). It ships next to the menu app's binary and in
   the extension's `bin/`, with the pinned `scrcpy-server` jar beside it.
2. The window pushes the jar to `/data/local/tmp/vitruvian-scrcpy-server.jar`,
   opens an `adb forward` to the server's socket, and starts the server:
   - **Phone Screen (default):** omits `new_display=` so scrcpy mirrors the
     phone's live display (`display_id = 0`) directly. The window logs
     `[mirror] display: 0`, and Home sends Android's real Home key.
   - **Hidden Screen (optional, `⌥⌘M`):** passes these flags so the phone's
     real screen stays off and locked:
     - `new_display`: the phone's apps run on a hidden second screen, so the
       real screen stays off and locked. Verified on a Pixel 11 Pro Fold
       (Android 17): the keyguard stayed up the whole session while Settings ran
       and took taps on the hidden screen.
     - `vd_system_decorations=false`: apps open full screen. With decorations,
       Android 17 put them in floating desktop windows on the hidden screen.
     - `power_on=false`: starting a session doesn't light the phone's screen.
     - `vd_destroy_content=false`: closing the window moves its apps to the
       phone's own screen instead of killing them, as on iPhone.
     - `keep_active`: keeps the hidden screen awake. It has its own power
       group, separate from the phone's screen, and without this it fell asleep
       after the phone's screen timeout and the window went black (seen on the
       Fold on 2026-12-16; scrcpy's own window had the same gap). It signals
       activity to the hidden screen only, so the phone's own screen stays off.
   Both the display mode and the **Keep on Top** pin state persist in
   `UserDefaults` (override mode at launch with `--mode phone_screen|hidden_screen`
   or `VITRUVIAN_MIRROR_MODE`).
3. In Hidden Screen mode, the server reports the hidden screen's id in its log
   (`New display: … (id=12)`). The window passes that line through, the launcher
   reads it and opens Remote's **app grid** there (`am start --display <id>`):
   the Pixel launcher shows only wallpaper on a second screen.
4. The window then starts Remote's **mirror bridge** on the phone for
   dragging files out (below).

The wire format is scrcpy's own (its `doc/develop.md` and the server's
`ControlMessageReader`, `DeviceMessageWriter` and `Streamer`): three sockets in
order (video, audio, control), a dummy byte and a 64-byte device name on the
first, then a codec id, session packets and 12-byte frame headers. A client
must run against the exact server version it was written for, so the version
is pinned in two places that a test keeps equal: the jar's checksum in
`MODULE.bazel` and `MirrorServer.version` in the Swift client.

### The window

| Action | How |
|---|---|
| Tap, drag, long-press | Click and drag with the trackpad or mouse |
| Scroll | Two-finger scroll or the wheel |
| Back | Right-click, ⌘B, ⌘[ or the ‹ button in the title bar |
| Home / Phone apps | Middle-click, ⌘H, ⌘1 or the title bar button (Home in Phone Screen mode, app grid in Hidden Screen mode) |
| Recent apps | ⌘S, ⌘2 or the ▢ button |
| Switch display mode | ⌥⌘M, **Phone** menu, or the phone/eye button in the title bar |
| Keep on top (pin) | ⌥⌘P, **Window → Keep on Top**, or the pin button in the title bar |
| Type | Just type; ⌘A, ⌘Z and the arrow keys work as on a keyboard |
| Copy, paste | ⌘C and ⌘X copy on the phone and land on the Mac's clipboard; ⌘V pastes the Mac's clipboard on the phone |
| Send files to the phone | Drag them onto the window: APKs install, anything else goes to Download |
| Bring files to the Mac | Share → **Send to Mac** in any phone app, then drag the item off the window's shelf; or, in apps that do Android drag and drop, drag it straight out of the window (below) |

Home opens Remote's app grid rather than Android's home, which on the hidden
screen is bare wallpaper.

### Opening apps on the hidden screen

Every launch on the hidden screen (the grid, Home, a notification's app) goes
through `PhoneMirrorPlan.launchOnHiddenScreen`: it runs `am start --display`,
then checks that the app really is on top of the hidden screen, and tries up
to three times. A refusal or a misplaced app becomes a message in the window
and a line in the mirror's log, instead of a black screen.

- **The grid never stays on the phone's own screen.** When a session ends,
  Android hands the hidden screen's apps to the phone's screen, the grid
  included, and a later session's grid could then come up there behind the
  lock. The window removes the grid's task before it closes, and every grid
  launch first removes any grid left on the phone's screen. The grid cannot
  do this itself: Android freezes its app once it is in the background, so
  its own "screen removed" listener never runs.
- **A grid tile that fails says so** (a message on the hidden screen) instead
  of doing nothing.
- **`Permission Denial … with launchDisplayId`.** This was reported from a
  scrcpy session on 2026-12-16 (Calculator refused where Settings opened).
  It did not reproduce later that evening: eight fresh sessions, from this
  window and from scrcpy's own client, opened the grid, Calculator and Chrome
  on the hidden screen every time, with no refusals. The hidden screen is
  created trusted (`FLAG_TRUSTED`, checked with `dumpsys display`). If it
  happens again, the window's log has Android's exact reason. The grid also
  declares `allowEmbedded`, which is what Android requires of an activity
  launched on a screen it does not count as trusted.

## Dragging files out of the phone

This is the iPhone Mirroring feature scrcpy's own window could not do: there,
a drag that reaches the window's edge just stops.

### What you do

Two ways, because Android apps differ:

- **Share, then drag (every app).** In the app, tap Share and pick **Send to
  Mac** (Vitruvian Remote). Inside the mirror, that does not open Remote's
  usual sheet: the item appears on a shelf at the bottom of the Mac window,
  and you drag it from there onto the Desktop, a Finder window or any app.
  Shared text goes straight onto the Mac's clipboard.
- **Drag straight out (apps with Android drag and drop).** Press and hold an
  item until it lifts, drag it out of the window, and drop it on the Mac.
  Text and links dragged out arrive as text.

**Checked live on the Fold (2026-12-16):** Share → Send to Mac → shelf →
Finder delivered a byte-identical copy (same SHA-256), from Photos. Dragging
straight out is built end to end and its parts were checked live (the drop
strips sit on the hidden screen and the bridge reports to the Mac), but none
of the apps tried started an Android drag from the mirror: Files and Photos
treat a long-press drag as "select more", Chrome opens its link menu, and
Compose text fields have no text drag. That held at tablet width (600dp and
up) too. So today the shelf is the way that works everywhere; straight
dragging out engages only with an app that starts a cross-app drag.

### Why it is built this way

Android has no way to hand a drag to a computer. The pieces that do exist:

- A long-pressed item in a phone app becomes an Android drag; the app decides
  what it carries (`ClipData`: content URIs, text).
- Android tells every window on the screen that a drag started, with its MIME
  types, if the app marked it as a global drag (cross-app drag and drop, which
  the apps above support on large screens).
- Only the window the item is **dropped on** gets the content, and only with
  a permission grant tied to an activity of the receiving app.
- The Mac drives the phone's touch input: the window, not the user's finger,
  decides when the phone sees a finger lift and where.

So the design catches the drop on the phone with an invisible target at the
edge of the hidden screen, and makes the Mac decide when to drop there:

```
 you                    Mac window                              phone
 ───                    ──────────                              ─────
 hold on a photo ─────▶ touch down, hold ────────────────────▶ Photos lifts it (global drag)
                                                               bridge strips: "drag started, image/jpeg"
                        ◀──────────────────── drag-started ───
 drag past the edge ──▶ cursor leaves the window while a
                        phone drag is live:
                          1. start a Mac drag (file promise)
                          2. move the touch to the nearest edge
                             strip and lift ─────────────────▶ drop lands on the strip
                                                               MirrorDropActivity takes the
                                                               permission, reads the items
                        ◀──────────────── drop: names, sizes,
                                          then the bytes ─────
 let go on Finder ────▶ promise writes the file as the bytes
                        arrive; Finder shows it
```

1. **The drop target.** While a mirror session runs, `MirrorBridgeService`
   puts four thin transparent strips along the hidden screen's edges, as
   overlay windows (`TYPE_APPLICATION_OVERLAY`) on that display only. They do
   not take touches until a drag starts, so taps near the edge still reach the
   app underneath, and they never appear on the phone's own screen. The
   overlay permission ("display over other apps") is granted by the Mac with
   `appops` when the session starts; it applies to Remote only, and anything
   with ADB access to the phone could already do more.
2. **Knowing a drag is live.** The strips hear Android's drag-started and
   drag-ended events and pass them to the Mac. That is how the Mac knows that
   the cursor leaving the window is a file leaving the phone, and not a swipe
   that ran off the edge (which stays a swipe, clamped to the edge, as
   before).
3. **The handoff.** When the cursor leaves the window with a phone drag live,
   the Mac starts a macOS drag from that same mouse-down (so the item stays
   under the cursor with no second click), then moves the phone's touch onto
   the nearest strip and lifts it. Android delivers the drop to the strip.
4. **Reading the items.** Android grants a drop's content only to an
   activity, so the strip hands the drop to `MirrorDropActivity`, an
   invisible activity that takes the grant, reads each item's name, size and
   bytes, and streams them to the Mac. Text and links go as text.
5. **Landing on the Mac.** The Mac drag carries file promises
   (`NSFilePromiseProvider`): Finder asks for the file when you let go, and
   the promise writes it as the bytes arrive, so a large video does not have
   to finish copying before you can drop it. Several items land side by side.

If the app does not support drag and drop, nothing lifts on the phone and
dragging out of the window stays a swipe; use Share → Send to Mac and the
shelf instead.

### The shelf

`ShareReceiverActivity` checks whether it was opened on the mirror's hidden
screen while the Mac's window is connected (`MirrorBridgeWire.shareGoesToMirror`).
If so it skips its own sheet and streams the items over the bridge as an
`offer` (its pieces marked `"offer":true`), and the Mac window shows each file
as a chip that is an ordinary file drag. A share made on the phone's own
screen keeps the old behaviour: Remote's sheet, sending to the paired Mac
helper's Downloads folder.

### How the bytes travel: over ADB, not the Mac helper

The bridge is a local socket on the phone (`vitruvian_remote_mirror`, in the
abstract namespace) that the window reaches with its own `adb forward`, the
same way it reaches scrcpy's server. The other route,
`ShareReceiverActivity` → the Mac helper's `POST /v1/share/file`, was ruled
out for this:

- **It works whenever the mirror works.** The mirror needs only ADB. The
  helper route also needs Phone Bridge paired and the helper reachable over
  the network, and it lands files in `~/Downloads` rather than where you
  dropped them.
- **No new trust.** The bridge accepts a connection only from ADB's shell
  user (or root), checked with the socket's peer credentials, so only a
  computer already allowed to debug the phone can reach it. Chrome's remote
  debugging socket works the same way.
- **Speed.** It streams over the tunnel that already carries the video, with
  the drag-started signal arriving in milliseconds.

The bridge's wire format is one JSON object per line, each optionally
followed by a fixed number of raw bytes (`MirrorBridgeWire` on both sides).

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

## Trying it without installing

`bazel run --config=macos-app //apps/mobile/vitruvian-remote/macmenu:mirror-probe -- 10`
opens one session for ten seconds and reports each step; its log is
`~/Library/Logs/vitruvian-remote-mirror.log`.

To try phone-side changes without replacing the installed app (a release
build cannot be updated by a debug-signed one), build the side-by-side copy
`//apps/mobile/vitruvian-remote:app_dev` (package `dev.vitruvian.remote.dev`),
install it, and point the Mac at it with
`VITRUVIAN_REMOTE_PHONE_PACKAGE=dev.vitruvian.remote.dev`. `VITRUVIAN_MIRROR_DISPLAY=<width>x<height>/<dpi>`
sets the hidden screen's size and density for an experiment (for example a
tablet-width `1080x2342/260`); the default is the phone's own.

## Setup, once

The phone needs **Wireless debugging** on (Settings → System → Developer
options) and must be paired with this Mac once: **Pair Phone for Mirroring…**
takes the address and six-digit code from the phone's *Pair device with
pairing code* screen. The Mac needs adb:

```
brew install --cask android-platform-tools
```

## Finding the phone

Mirror Phone uses a phone adb already has. When adb has none, it connects to
each phone advertising Wireless debugging, found first through adb's own
discovery and, when that lists nothing, through macOS's (`dns-sd`): on
2026-12-21 adb's list was empty while macOS saw the phone
(`PhoneFinder.swift`).

If adb is then refused with "No route to host", macOS is keeping it off the
local network. Its server is restarted once, which was enough that day for an
adb server Vitruvian Atrium had started six days before. If it is still
refused, Mirror Phone says to turn on Vitruvian Atrium (Vitruvian Remote for
the menu bar app) in System Settings → Privacy & Security → Local Network.

## What it does not do (yet)

| iPhone Mirroring | Here |
|---|---|
| Drag anything out of any app | Share → Send to Mac puts it on the window's shelf to drag out; dragging straight out needs an app that starts a cross-app Android drag, and none tried so far does. |
| Hover effects | The pointer does not hover on the phone (scrcpy's window sent hover moves). |
| Works after a phone restart with no setup | Android turns Wireless debugging off after a restart or a Wi-Fi change; turn it back on. |
| Unlocking the iPhone ends the session | Not checked yet on Android: the hidden screen is separate from the phone's own, so the session may carry on. |

## Security

Anyone with an ADB connection to the phone can already control it fully;
mirroring adds nothing to that. Pairing is per-Mac and lives in `~/.android`.
The app grid activity is exported (ADB's shell user must be able to start it)
and does nothing but list and open launchable apps. The mirror bridge's
service can be started only by ADB's shell user or the system (the manifest
guards it with the DUMP permission, which apps cannot hold), and its socket
answers only ADB's shell user or root; its drop activity is not exported.
