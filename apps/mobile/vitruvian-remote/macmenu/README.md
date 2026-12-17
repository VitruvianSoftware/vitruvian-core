# Vitruvian Remote menu bar app

A small macOS menu bar app for the [Mac agent](../macagent/README.md). The
agent runs hidden in the background; this app lets you see it and steer it
without a terminal. It is a separate app from Vitruvian Speaker on purpose.

## What it shows

- **Whether the agent is up**: running with its version, running with stale
  readings, not responding, or not installed. The icon fades when the agent
  isn't healthy, so a glance at the menu bar is enough.
- **The phone**: connected (model and since when), paired but not connected,
  or not paired.
- **Push notifications**: on, off, or not set up.

It refreshes every five seconds from the agent's read-only endpoints
(`/healthz` and `/v1/phone` on `127.0.0.1:7411`).

## What it does

| Menu item            | What happens                                                                 |
| -------------------- | ---------------------------------------------------------------------------- |
| Mirror Phone         | Opens the phone in a window while it stays locked ([phone mirroring](../docs/phone-mirror.md)). |
| Show Phone Apps      | While mirroring: brings back the app grid on the mirrored screen.            |
| Stop Mirroring       | While mirroring: closes the window; open apps move to the phone's screen.    |
| Pair Phone for Mirroring… | Pairs this Mac with the phone's Wireless debugging, once.               |
| Pair with QR Code…   | Opens a pairing window and shows a QR code for the phone's camera.           |
| Pair with a Code…    | Asks for the six-digit code the phone shows, then runs the agent's `pair`.   |
| Restart Mac Helper   | `launchctl kickstart -k`, which keeps the Mac helper's installed flags.           |
| Open Mac Helper Log  | Opens `~/Library/Logs/vitruvian-remote-agent.log` in Console.                |
| Permissions…         | Shows which macOS permissions the Mac helper has (see below).                |
| Unpair All Phones…   | After a confirmation, runs `token --rotate`. Every phone must pair again.    |
| Open at Login        | Registers the app as a login item.                                           |
| Copy Install Command | Shown only when the agent isn't installed.                                   |

## Permissions

The Mac helper, not this app, is what macOS asks about. **Permissions…** opens
a window that lists its permissions and keeps them live while it is open:

- **Screen Recording** lets your phone see the screen and take screenshots.
- **Accessibility** lets your phone move the pointer, type and press keys.
- **Full Disk Access** (optional) lets commands run from your phone open files anywhere without asking each time.
- **Automation of System Events** lets the helper press keys for presenter mode. Each media player (Music, Spotify, QuickTime, VLC, IINA, Safari, Chrome, Arc, Brave) asks once more on first use.
- **Local Network** (optional) is only needed with "Allow local Wi-Fi / LAN connections" or KDE Connect devices on your network.

The window also opens by itself
once, the first time the helper answers with its permissions (and again only
if a later version adds a row). A helper from before it could report them
doesn't count: its rows say "This Mac helper is too old to report its
permissions — update it", and the window waits until it can.

- **Where the rows come from.** An app can't read another app's permissions,
  so this app asks the helper: `GET /v1/permissions` on `127.0.0.1:7411`,
  which only this Mac may call. Reading it never makes macOS ask. While the
  helper is down every row reads "can't check: the helper isn't running", and
  for a helper too old to report, the note above; never allowed.
- **Who to grant.** The app macOS holds responsible for the helper, which the
  helper reports with its permissions. With the developer install launchd runs
  it inside `Vitruvian Remote Agent.app`, so that is the app; when this app runs
  the helper as its child, macOS asks about this app instead. Rows that only
  System Settings can change (Screen Recording, Accessibility, Full Disk
  Access) open the right pane and show that app's icon to drag into the list,
  and follow it if it changes. Automation and Local Network say macOS asks
  the first time the helper uses them. For child mode this app's `Info.plist`
  carries the same reasons as the helper's (a test keeps them word for word
  the same). Both list every privacy prompt a command run from the phone may
  trigger (the same 20 as the Desktop Relay connector); a test fails if one
  goes missing.
- **After upgrading from an install before the helper became an app**, grant
  them once more: macOS sees a new app.

The Atrium extension runs the helper as Atrium's child, so Atrium's own
permissions cover it there; this window is the standalone app's.

## Finder right-click: Send File via Vitruvian Remote

Right-click a file in Finder, choose **Services → Send File via Vitruvian Remote**,
and it goes to the paired phone (`vitruvian-remote-agent send-file --notify`).
Finder is never blocked: the send runs in the background.

- **Standalone app:** declared as an `NSServices` entry in `Resources/Info.plist`
  and answered by a services provider registered at launch.
- **Atrium extension:** has no app bundle, so on start it runs
  `vitruvian-remote-agent install-finder-service`, which writes
  `~/Library/Services/Send File via Vitruvian Remote.workflow`. This only happens
  when the standalone app isn't installed, and never in a scratch `HOME`
  (so tests don't touch your real Services folder).
- **No duplicates:** when the standalone app launches it removes that workflow.
- **Opt out:** create `finder-service-disabled` in the extension's config
  directory, or set `VITRUVIAN_REMOTE_SKIP_FINDER_SERVICE=1`.

## Security

The app holds no token. It reads only the agent's unauthenticated endpoints
(and `/v1/permissions`, which the agent answers only on this Mac),
and pairing and unpairing run the agent's own command-line tool. Unpairing
prints the new token to the tool's output; the app throws that away and
never shows it.

## Install

```sh
bazel run --config=macos-app //apps/mobile/vitruvian-remote/macmenu:install
```

That builds the app, puts it in `/Applications`, and opens it. Install the
agent first with `//apps/mobile/vitruvian-remote/macagent:install`.

## Tests

```sh
bazel test --config=macos-app //apps/mobile/vitruvian-remote/macmenu:RemoteMenuTests //apps/mobile/vitruvian-remote/macmenu:paths_match_installer_test
```

The second test fails when the agent's installer and this app disagree about
where the agent lives, so the menu can't quietly report "not installed" about
an agent that is running fine.

## Subdirectories & Boundaries
- [Sources](./Sources/README.md): Subsystem blueprint grouping child modules under apps/mobile/vitruvian-remote/macmenu/Sou...

