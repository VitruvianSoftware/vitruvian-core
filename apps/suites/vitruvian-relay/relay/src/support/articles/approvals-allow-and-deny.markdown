---
id: approvals-allow-and-deny
title: "Approvals: the Allow and Deny dialogs, and check_request"
summary: By default reads run at once and anything else asks you first on your Mac. If you are slow to answer, the AI app collects the result with check_request.
tags: approval, approvals, allow, deny, dialog, prompt, prompts, permission, waiting, check_request, request_id, session, ask
---
Your Mac decides what runs, not the relay and not the AI app.

## What asks, and what does not

By default, reads run straight away: reading a file, listing a folder, and searching. Anything else, such as writing or moving a file or running a terminal command, shows an Allow / Deny dialog on your Mac first.

You can ask less often, or not at all. See "rules.toml: hide tools and ask less often". The settings are:

- `prompts = "off"` turns every dialog off. Anything the AI app asks for runs. Use it only on a Mac where that is what you want.
- `no_prompt_commands` lists terminal commands that run without asking.
- `session_allow_minutes` adds an **Allow for session** button to the dialog.

## When you take a while to answer

1. The AI app asks for something that needs a dialog. The dialog appears on the Mac.
2. If you have not answered after about 10 seconds, the AI app is told: "Waiting for you to allow this" and is given a `request_id`.
3. Tell the AI app when you have answered. It calls `check_request` with that `request_id` and gets the result. Each `check_request` waits a few seconds.
4. If nobody answers within 60 seconds, the request is cancelled.

The AI app should not send the same call again while it is waiting: `check_request` is how it collects the result.

A request belongs to you, so `check_request` finds it on whichever of your computers it was sent to. A `request_id` that has finished, has expired, or is not yours gets the same answer: send the original request again.

`check_request` is answered by the relay, so it works even if the Mac goes offline.

## If you do not see the dialog

Look at the Mac the reply names. The dialog is on that computer, not on the device you are chatting from. AI apps that can show MCP App cards also show a live approval card while a request waits.
