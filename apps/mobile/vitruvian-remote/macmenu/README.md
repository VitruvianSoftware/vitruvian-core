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
| Pair with QR Code…   | Opens a pairing window and shows a QR code for the phone's camera.           |
| Pair with a Code…    | Asks for the six-digit code the phone shows, then runs the agent's `pair`.   |
| Restart Mac Helper   | `launchctl kickstart -k`, which keeps the Mac helper's installed flags.           |
| Open Mac Helper Log  | Opens `~/Library/Logs/vitruvian-remote-agent.log` in Console.                |
| Unpair All Phones…   | After a confirmation, runs `token --rotate`. Every phone must pair again.    |
| Open at Login        | Registers the app as a login item.                                           |
| Copy Install Command | Shown only when the agent isn't installed.                                   |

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

The app holds no token. It reads only the agent's unauthenticated endpoints,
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

