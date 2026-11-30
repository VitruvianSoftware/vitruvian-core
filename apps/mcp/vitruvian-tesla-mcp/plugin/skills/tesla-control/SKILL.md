---
name: tesla-control
description: Check on or control the user's Tesla - battery and range, charging, cabin temperature, locks, trunks, windows, sentry mode, location, and sending a destination to the car. Use when the user asks about their car or wants it to do something.
---

# Tesla control

## Reading

- `get_vehicle_status` is the starting point. If the car is asleep it does
  **not** wake it: it returns the last values the car reported (no location,
  possibly hours old) and says so. Pass `wake: true` only when the user needs
  live data or the location.
- Tesla reports temperatures in °C and distances in miles; the status includes
  °F too. Answer in the units the user uses.

## Doing

- Commands wake the car themselves. The first one after it slept can take up
  to a minute; tell the user rather than retrying.
- One command per request. Do not chain extra commands the user did not ask
  for (for example, do not unlock "to open the trunk").
- `set_cabin_temperature` only sets the target; follow it with
  `start_climate` when the user wants the cabin heated or cooled now.
- `open_frunk` cannot be undone remotely.

## Security-sensitive commands

`unlock_doors`, `open_trunk`, `open_frunk`, `vent_windows`, `open_charge_port`
and turning sentry mode off make the car easier to get into. Call them only
when the user asked for that exact action in this conversation. If a request is
ambiguous ("get the car ready"), ask. Every command is recorded in
`~/.config/vitruvian/tesla-mcp/audit.log`.

## Costs

Each read, command and wake is billed by Tesla (fractions of a cent; a wake is
about two cents). Do not poll in a loop.
