---
id: privacy-what-the-relay-keeps
title: "Privacy: what the relay keeps"
summary: The relay keeps tool names, sizes, times and outcomes for 30 days. It never keeps what was in a call or its answer. The full log stays on your Mac.
tags: privacy, data, logs, log, activity, retention, keep, store, delete, calls.log, what is recorded
---
The relay never writes down what was in a request or its answer. They exist only in the relay's memory while the request is handled, and for at most 5 minutes after it finishes, in case your AI app comes back for a result that took a long time.

## What the relay keeps

- **Your computers:** the name you gave each one, its public key, your account id, when it was added and when it was last online.
- **Activity:** for each request, your account id, which computer, which AI app, the tool's name, the time, how long it took, its size and whether it worked. Activity records are deleted after 30 days. You can see them on the dashboard's Activity page.
- **Operational logs:** the same kind of details, never request contents.
- **Help tools:** when an AI app uses the relay's help tools, the relay records which help articles it returned or read, and how the problem ended. It never records the search words or the notes.

## What stays on your Mac

vrelay keeps a full log of each request, including its contents, in `~/Library/Logs/vrelay/calls.log`. Only you can read it. The relay cannot see it, and you can delete it at any time.

## Your AI app

The AI app you connect, such as Claude or Gemini, sees what it asks your computer to do and what comes back. Its own privacy policy covers that.

## The full policy

Read the privacy policy at https://vitruviansoftware.dev/privacy
