---
id: computer-shows-offline
title: A computer shows as offline
summary: What to check when the relay says your computer is offline, and how to work on another computer meanwhile.
tags: offline, not connected, troubleshooting, error, asleep, sleep, last seen, status, disconnected, not working
---
The relay says a computer is offline when vrelay on that Mac is not connected to it. The reply looks like: "Your computer "<name>" is offline (last seen ...). It may be asleep, shut down or off the network."

While a computer is offline, the relay's own tools still work: `list_devices`, `relay_help`, `check_request`, `get_tool_result`, `list_remote_tool_calls`, `who_am_i`, and the help tools. Any call that needs the Mac itself gets the offline answer until it is back.

## Check it

1. Call `list_devices`, or open the dashboard. Each computer is shown online or offline, with when it was last seen.
2. Make sure the Mac is on, awake and on the network. By default vrelay keeps the Mac from sleeping while it runs (the `keep_awake` rule), but the screen may still sleep. If you set `keep_awake = false` in `rules.toml`, the Mac can sleep and go offline.
3. On the Mac, run `vrelay status`. It shows the sign-in, the device, the state of the connection to the relay, and which rules are in use.
4. If `vrelay status` says you are signed out, run `vrelay login`.
5. If the Mac was removed from your account in the dashboard, the relay says "This computer was removed from your account." Run `vrelay login` on that Mac to connect it again.
6. If vrelay is not running, log out and back in to the Mac. The LaunchAgent starts vrelay at login and restarts it if it stops.

## Paused is different

If you ran `vrelay pause`, vrelay refuses every call until you run `vrelay resume` in a terminal. See "Pause and resume remote access".

## Work on another computer

A call to an offline computer is answered with the names of your other computers that are online. Pass one of them as the `device` argument to run the call there. See "Using several computers from one conversation".
