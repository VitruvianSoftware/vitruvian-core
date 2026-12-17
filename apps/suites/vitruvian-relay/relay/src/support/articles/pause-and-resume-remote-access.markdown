---
id: pause-and-resume-remote-access
title: Pause and resume remote access
summary: vrelay pause stops all remote access to your Mac at once. Only you can turn it back on, with vrelay resume in a terminal.
tags: pause, resume, stop, kill switch, paused, disable, emergency, block, security
---
`vrelay pause` is the kill switch. It hides every tool and refuses every call, at once. It is safe to use whenever you want remote access to stop, or something looks wrong.

## Pause

Do either of these:

- In a terminal on the Mac, run `vrelay pause`.
- Ask an agent on the Mac that has the vrelay plugin (for example Claude Code) to use the vrelay `pause` tool.

## Resume

1. In a terminal on the Mac, run `vrelay resume`.

That is the only way. The plugin has no tool to resume, on purpose: an agent that has read hostile text must not be able to undo your pause.

## Good to know

- Pausing sets `paused = true` in `rules.toml` and reloads the rules in one step.
- While paused, no tools are visible and every call is refused.
- Pausing does not stop background jobs that are already running. It refuses new job calls, but leaves running jobs running.
- To check whether vrelay is paused, run `vrelay status`.
- A pause stops the Mac, not your account. To stop one computer for good, remove it in the dashboard.
