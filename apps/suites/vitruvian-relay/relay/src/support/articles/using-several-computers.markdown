---
id: using-several-computers
title: Using several computers from one conversation
summary: Call list_devices to see your computers, and pass the device argument to run any tool on another one.
tags: devices, computers, several, multiple, list_devices, device argument, switch, another computer, name, id
---
You can connect up to 5 computers. The address you add to Claude or Gemini is for one of them, the default. A call can name another one.

## See your computers

Ask the AI app to call `list_devices`. For each computer it shows the id, the name, whether it is online now, when it was last seen, and which one this connection is for. If the computer is connected and said so, it also shows the platform, such as "macOS 27.3, arm64".

`list_devices` is answered by the relay, so it works while every computer is offline.

## Run something on another computer

1. Call `list_devices` and choose a computer.
2. Add the optional `device` argument to any tool call. Its value is the computer's id, or its exact name (capitals do not matter).
3. The relay sends that call to that computer instead of the default one.

## What to expect

- Only your own computers are ever looked at. Someone else's computer, a removed one, and one that never existed all get the same answer: "None of your computers matches that device."
- If two of your computers have the same name, use the id.
- An empty `device` is an error. Leave it out to use the default computer.
- A call to an offline computer gets the offline answer, with the names of your other computers that are online.
- The relay's own tools (`list_devices`, `relay_help`, `check_request`, `get_tool_result`, `who_am_i` and the help tools) ignore `device`. `list_remote_tool_calls` takes an optional `device` to list one computer's calls.
- Your rules and the Allow dialog on the computer you name decide the call, not the computer in the address.
