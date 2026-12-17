---
id: what-is-vitruvian-desktop-relay
title: What Vitruvian Desktop Relay is, and how a call travels
summary: The relay lets an AI app such as Claude or Gemini work on your own Mac from anywhere. Your Mac decides what actually runs.
tags: relay, overview, how it works, architecture, claude, gemini, mac
---
Vitruvian Desktop Relay lets Claude or Gemini, on the web or your phone, work on your own Mac: read and edit files, search, and run terminal commands.

The AI app never connects to your Mac. It talks to the relay server at https://relay.vitruviansoftware.dev. Your Mac keeps its own connection open to that server, so nothing has to be opened on your router.

## The pieces

- **The relay server** passes each tool call to the right Mac. It checks who you are and that the Mac is yours. It keeps only tool names, sizes, times and outcomes, never what was in a call.
- **vrelay** is a small agent that runs on your Mac in the background. It signs in once, keeps the connection to the relay, checks your rules, and shows the Allow / Deny dialog.
- **desktop-commander** is an open-source tool that does the actual file, search and terminal work. vrelay runs it for you.

## How one call travels

1. The AI app sends the call to your Mac's own address on the relay, with your sign-in.
2. The relay checks your sign-in, that you were invited, that the Mac is yours and that it is online.
3. The relay sends the call to vrelay over the Mac's own connection.
4. vrelay checks your rules. By default, reads run straight away. Anything else, such as a write or a terminal command, shows an Allow / Deny dialog on your Mac.
5. If you allow it, desktop-commander runs it and the result goes back the same way.

## When to use it

Use the relay when the AI app cannot reach your Mac by itself, such as Claude on the web, the Claude phone app, or Gemini on the web. At your Mac, in a desktop app that can run local tool servers, you do not need it.

See also: "Approvals: the Allow and Deny dialogs, and check_request", "Using several computers from one conversation", and "Privacy: what the relay keeps".
