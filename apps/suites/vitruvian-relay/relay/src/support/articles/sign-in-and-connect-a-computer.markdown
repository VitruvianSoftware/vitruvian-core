---
id: sign-in-and-connect-a-computer
title: Sign in and connect a computer
summary: Use vrelay login to sign in and add your Mac. Each person can connect up to 5 computers, and access is by invitation.
tags: login, sign in, signin, connect, add computer, register, invite, invitation, limit, 5 computers, remove, troubleshooting
---
Vitruvian Desktop Relay is by invitation. Sign in with the account you were invited with. If sign-in works but the relay refuses you, ask the person who invited you.

## Connect a Mac

1. Install vrelay on the Mac ("Install vrelay on a Mac").
2. In Terminal on that Mac, run `vrelay login`. To choose the name the Mac shows up under, run `vrelay login --name <name>`. Without it, the name is what System Settings calls the Mac.
3. Follow the sign-in it prints. When it finishes, it prints the address to add in Claude.
4. Open https://relay.vitruviansoftware.dev and sign in. Your Mac is listed under Computers, with its address and the steps to add it to Claude or Gemini.

A Mac that is already registered keeps its address when you run `vrelay login` again.

## The 5-computer limit

Each person can have up to 5 computers connected. If you try to add a sixth, the relay says: "You already have 5 computers connected. Remove one in the dashboard first."

To free a place:

1. Open the dashboard and choose the computer you no longer use.
2. Choose **Remove this computer**, then confirm.

Removing a computer takes effect straight away: Claude and Gemini can no longer reach it, and a call still running fails. Your other computers are not affected. To connect it again later, run `vrelay login` on that Mac.

## Over SSH

macOS does not let a process in an SSH session use the login Keychain. When that happens, `vrelay login`, `vrelay logout` and `vrelay status` run themselves again in your desktop session and show you the output. If nobody is logged in at the Mac's desktop, they say so and fail: log in at the Mac, or use Screen Sharing, and run the command again.

## Sign out

`vrelay logout` removes the sign-in and the device key from the Mac, and the running agent drops its connection.
