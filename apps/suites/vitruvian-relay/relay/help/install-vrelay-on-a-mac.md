---
id: install-vrelay-on-a-mac
title: Install vrelay on a Mac
summary: How to install the vrelay connector from a release, what it needs, and where it puts things.
tags: install, installation, setup, vrelay, connector, release, node, apple silicon, uninstall, macos, permissions, blocked, troubleshooting
---
vrelay is the small agent that connects your Mac to the relay. It runs as a LaunchAgent, so it starts when you log in and restarts if it stops.

## What you need

- An Apple silicon Mac.
- Node.js 22.12 or newer. If you use Homebrew: `brew install node`.

## Install from a release

1. Open the releases page: https://github.com/VitruvianSoftware/vitruvian-core/releases?q=vitruvian-relay-connector
2. Pick the newest version. Release tags look like `vitruvian-relay-connector-v<version>`.
3. In Terminal, run these commands, with `<version>` replaced by the version you picked:

```
v=<version>; base=https://github.com/VitruvianSoftware/vitruvian-core/releases/download/vitruvian-relay-connector-v$v
cd "$(mktemp -d)" && curl -fL --remote-name-all "$base/vrelay-$v-darwin-arm64.tar.gz" "$base/vrelay-$v-darwin-arm64.tar.gz.sha256"
shasum -a 256 -c "vrelay-$v-darwin-arm64.tar.gz.sha256" && tar -xzf "vrelay-$v-darwin-arm64.tar.gz"
"vrelay-$v/install" --from "vrelay-$v"
```

The installer refuses anything that does not match the signed release, so a changed download is not installed. It ends by suggesting `vrelay permissions`.

## After installing

The install does not put `vrelay` on your `PATH`. The program is `~/.local/share/vrelay/vrelay`. Run it by that path, or add this line to your shell profile:

```
alias vrelay=~/.local/share/vrelay/vrelay
```

Next steps:

1. Run `vrelay permissions` so macOS asks about folders and other access once, now, and not in the middle of a remote call.
2. Run `vrelay login` to sign in and add the Mac. See "Sign in and connect a computer".

## Remove it

Run `"vrelay-$v/install" --uninstall` from the release folder. Uninstall keeps your sign-in, device key, rules and logs.

## If macOS blocks a call

macOS asks before a program opens some folders or controls another app. The dialogs say "Vitruvian Desktop Relay", because vrelay runs inside an app with that name. Answer them on the Mac.

- Run `vrelay permissions` to answer them in advance. It asks about your folders, then AppleScript, Accessibility, Screen Recording and Full Disk Access. The last four are off unless you say yes.
- "Don't Allow" sticks: macOS does not ask again, and the call fails. Turn the item on in System Settings, under Privacy & Security, in the pane for that item, for Vitruvian Desktop Relay.
- Run `vrelay status` to see what macOS allows vrelay to reach.
