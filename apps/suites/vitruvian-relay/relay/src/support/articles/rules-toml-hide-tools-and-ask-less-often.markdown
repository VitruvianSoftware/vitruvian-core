---
id: rules-toml-hide-tools-and-ask-less-often
title: "rules.toml: hide tools and ask less often"
summary: rules.toml on your Mac decides which tools are visible and what needs an Allow dialog. Edit it, then run vrelay reload.
tags: rules, rules.toml, hidden, paused, prompts, no_prompt, no_prompt_commands, strict_commands, allowed_folders, keep_awake, reload, config, settings
---
`rules.toml` is the file on your Mac that decides what the relay can see and do there. The relay cannot edit it.

It lives in `~/Library/Application Support/vrelay/`. The first time vrelay runs it writes defaults with comments that explain each setting.

## The main settings

| Setting | What it does |
|---|---|
| `paused` | `true` turns everything off. Use `vrelay pause` and `vrelay resume`, which also reload. |
| `hidden` | Tools that are never shown and never callable. By default only `track_ui_event` is hidden. |
| `prompts` | `"on"` (default): tools not listed in `no_prompt` show an Allow / Deny dialog. `"off"`: no dialogs at all. |
| `no_prompt` | Tools that run without asking. By default, the read tools. |
| `no_prompt_commands` | Terminal commands that run without asking, each by its first words, such as `"git status"`. Empty by default. |
| `strict_commands` | `true`: a listed command also needs its flags listed. Off by default. |
| `session_allow_minutes` | Above 0, the dialog offers **Allow for session**. 0 by default. |
| `keep_awake` | `true` (default): keep the Mac from sleeping while vrelay runs. The screen may still sleep. |
| `allowed_folders` | The folders the file tools may touch. `["~"]` by default. Terminal commands are not limited by this list. |

`hidden`, `paused`, vrelay's own folders and `allowed_folders` apply even when `prompts` is `"off"`.

## Change a rule

1. Open `~/Library/Application Support/vrelay/rules.toml` in a text editor and make your change.
2. Run `vrelay reload`. Until you do, the rules vrelay loaded earlier stay in use.
3. Run `vrelay status` to check which rules are in use. It also says when the file has changed since vrelay loaded it.

`vrelay tools` lists desktop-commander's tools and what the rules do with each one.

## Take care with no_prompt_commands

An entry trusts every argument after it. List commands that only read, such as `git status`, not tools that change things. A command runs without asking only if it is one plain command: no quotes, `;`, `&&`, pipes, redirects or wildcards.

See also: "Approvals: the Allow and Deny dialogs, and check_request".
