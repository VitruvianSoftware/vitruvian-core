# Vitruvian Courier — Atrium Extension

Protocol 2 native-block extension (`dev.vitruvian.courier`) connecting Vitruvian Atrium to Vitruvian Courier's local loopback API (`http://127.0.0.1:23390`).

## Features
- **Island Inbox & Inline Thread Peek (`inbox`):** Filter chats (`All`, `Unread`, `Primary`, `Archived`), search, inspect the last ~8 messages as native conversation bubbles, triage, pop out to a window, or send quick replies.
- **Pop-Out Conversation Window (`thread`):** Full thread view with chronological message history, `Load earlier` pagination, archive/unarchive, 1-hour / tomorrow snooze reminders, clear reminder, `Open in Courier`, and reply composer.
- **Pinned Bars \& Markdown:** On an Atrium with `ui.pinnedBars`, the inbox pins its filter chips and search field on top, and a thread pins its triage bar, chat title and reply composer (with any error above it) while the messages scroll between. Chat rows show a one-line preview of the newest message (from Courier's `preview` field on each chat), and message bubbles render inline Markdown when Atrium has `ui.messageMarkdown`. An older Atrium gets the flat single-column layout.
- **Inline Pictures & Preview:** On an Atrium with `ui.imagePreview`, image and sticker attachments that Courier can serve (`attachments[].id`) draw as a thumbnail in the message bubble (fetched from `GET /v1/media/{hash}` at 400 px / 24 KB, cached in memory, and at most 140 KB of picture data per page, newest messages first). A captionless picture drops the `[Attachment: …]` placeholder. Pressing a picture opens it large (up to 2048 px / 650 KB, or an unscaled original up to 680 KB when Courier cannot shrink it). Anything else (older Atrium, no attachment id, video/audio/file, a failed fetch, or over the page budget) stays as `[Attachment: name]` text.
- **Live Updates:** Subscribes to Courier's authenticated `GET /v1/events` SSE change stream and falls back cleanly to 15s polling when unavailable.
- **Closed-Island Status & Badge:** Shows unread count and connection state on the closed island and Explore badge.
- **One-Click Pairing & Settings (`settings`):** Pair directly via `POST /v0/pair` or enter a token/base URL manually.

## Install in Vitruvian Atrium
Install **Vitruvian Courier** from **Vitruvian Atrium → Settings → Extensions** (signed extension catalog).

## Local Development
```sh
bazel build --config=macos-app --repo_env=XCODE_VERSION=27.2 //apps/desktop/vitruvian-courier/atrium-extension:tool-folder
```
To test an unreleased local build, open **Vitruvian Atrium → Settings → Extensions → Add from Folder…** and select `bazel-bin/apps/desktop/vitruvian-courier/atrium-extension/built/vitruvian-courier`.
