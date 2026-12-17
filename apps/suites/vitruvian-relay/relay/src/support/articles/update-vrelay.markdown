---
id: update-vrelay
title: Update vrelay
summary: vrelay updates itself when you log in and every 6 hours. You can check for an update, or switch automatic updates off.
tags: update, upgrade, version, auto-update, release, vrelay update, check for update, old version, disable
---
vrelay updates itself. The installer loads a second LaunchAgent that runs `vrelay update` when you log in and every 6 hours.

It reads the newest release version from GitHub and does nothing unless that version is newer than yours. If it is, it installs it, keeping your sign-in, device key and rules.

## Check for an update

1. In a terminal on the Mac, run `vrelay update --check`. It says whether there is a newer release, without installing it.
2. To install it now, run `vrelay update`.
3. Run `vrelay version` to see which version you have.

Each attempt is one line in `~/Library/Logs/vrelay/update.log`.

## What an update does

- An update restarts vrelay. If calls are running, it waits for the next run, and goes ahead anyway after 24 hours.
- It refuses to install if the download does not match its checksum, if the signature does not check out, or if the Mac is not Apple silicon. The reason is written to `update.log`.
- If GitHub cannot be reached or is rate limiting you, it logs "will try again later" and tries at the next run.

## Turn automatic updates off

Run `vrelay update --disable`. To turn them back on, run `vrelay update --enable`. You can also set `VRELAY_AUTO_UPDATE=0` in the environment.

## If a tool is missing or an error mentions an old vrelay

A computer with an older vrelay may not support newer features. For example, the relay tells you to update vrelay when it cannot show a tool's panel. Run `vrelay update`.
