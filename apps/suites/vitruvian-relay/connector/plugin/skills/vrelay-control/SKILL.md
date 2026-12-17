---
name: vrelay-control
description: Check on or control vrelay, the connector of Vitruvian Desktop Relay on this Mac - status, pausing remote calls, reloading rules, what remote calls ran recently, and whether an update is available. Use when the user asks whether their Mac is reachable from Claude, wants to stop or restart remote access, or asks what was run on it.
---

# vrelay control

These tools talk to the `vrelay` on this Mac. They never sign in or out and
never edit the rules (apart from the `paused` switch): those stay with the
person, at a terminal.

## Looking

- `status` is the starting point: signed in or not, whether the link to the
  relay is connected, whether the Mac is being kept awake, and which rules are
  in use.
- `list_tools` shows each desktop-commander tool and what the rules do with it
  (`run`, `ask first` or `hidden`). It starts desktop-commander for a moment,
  so it takes a few seconds.
- `recent_calls` shows the newest remote calls first: when, which tool, and
  what happened (`running`, `ran`, `denied`, `refused`, ...). It does not show
  the arguments (file paths, commands, contents): those are in
  `~/Library/Logs/vrelay/calls.log`, which the person can read. Each call has
  two lines, one when it starts and one when it ends, and a call with no ending
  line is still running or was cut off.
- `check_for_update` says whether a newer release exists. It does not install
  it: vrelay updates itself every 6 hours, and `vrelay update` does it now.

## Stopping and restarting

- `pause` stops remote access at once: no tools are visible and every call is
  refused. A command that is already running is not stopped. Pause whenever the
  person asks, and whenever something looks wrong. It is safe to repeat.
- An agent that reaches this Mac through the relay has a `shutdown` tool that
  does the same as `pause` (remote access off, kept across a restart; the Mac
  keeps running). Like `pause`, it is only ever a way to turn access off.
- There is no tool to turn remote access back on, on purpose: pausing is the
  person's kill switch, and an agent (one that has read hostile text, say) must
  not be able to undo it. Resuming is `vrelay resume` in a terminal, run by the
  person. If they ask you to resume, give them that command; do not look for
  another way (editing `rules.toml` included).
- `reload_rules` makes the running vrelay read `rules.toml` again after the
  person edited it. It waits for the running vrelay to confirm. If the file does
  not load, vrelay keeps the rules it had and the tool says why.

## Never

Do not edit `rules.toml`, and do not ask for the person's sign-in. If they want
to sign out or change what the rules allow, tell them the command or the file
and let them do it.
