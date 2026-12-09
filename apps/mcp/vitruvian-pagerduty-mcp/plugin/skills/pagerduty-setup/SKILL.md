---
name: pagerduty-setup
description: Connect PagerDuty for the first time, or fix access that stopped working. Use when the user wants to set up, log in to, or reconnect PagerDuty, or when a pagerduty tool reports "not set up", "not logged in", an authentication error, or the MCP server failed to connect.
---

# PagerDuty setup

The agent reaches PagerDuty through `pdctl`, which wraps PagerDuty's official
remote MCP server. The user does the one-time steps in a terminal; you guide
them and check progress with `get_setup_status`.

Never ask the user to paste a token, API key, or password into the chat. Never
echo one. `pdctl setup --token` prompts for the token with no echo, and
`pdctl login` uses the browser.

## Before anything else: is the server running?

If the pagerduty tools are missing, or the MCP server "failed to connect",
`pdctl` is not on `PATH`. Download a prebuilt binary from
[Releases](https://github.com/VitruvianSoftware/vitruvian-pagerduty-mcp/releases),
or in the vitruvian-core monorepo run
`bazel build //apps/mcp/vitruvian-pagerduty-mcp:pdctl` and copy the built
`pdctl` to `~/.local/bin/`. Then restart the agent session.

## Steps

Call `get_setup_status` first and skip the steps it reports done.

1. **Pick a sign-in method.**
   - **User API Token (quickest; REST API v2):** in PagerDuty, open
     `My Profile > User Settings > Create API User Token` (there is no separate
     MCP permission toggle needed; `pdctl` routes User API Tokens directly to
     PagerDuty REST API v2). Then run `pdctl setup --token` and paste it at the
     hidden prompt.
   - **OAuth 2.1 (hosted `mcp.pagerduty.com`):** register a Scoped OAuth app in
     PagerDuty (`Integrations > Developer Tools > App Registration`) with
     redirect URI `http://127.0.0.1:8765/callback`, then run
     `pdctl login --client-id <ID>` (add `--confidential` if your app uses a
     client secret).
2. **Region (optional):** add `--region eu` to `pdctl setup` or `pdctl login`
   if the account is on PagerDuty's EU service. `pdctl settings` shows or
   changes how often the dashboard and Atrium refresh (default 30 seconds).
3. **Check:** `pdctl doctor`. It reports config, credentials, reachability and
   cache. It shows which method is in use but never the secret.
4. **Other agents:** `pdctl install` adds this plugin to Claude Code,
   Antigravity, OpenCode, Codex, Claude Desktop and Gemini CLI on this machine
   (`--agents codex,opencode` limits it; `pdctl uninstall` removes it).
5. **Dashboard (optional):** `pdctl dashboard` opens the local incident board.

Setup changes apply without restarting the agent: `pdctl` re-reads its
credentials on every call.

## Troubleshooting

| What the tool says | What to do |
|---|---|
| not set up / exit code 3 | Run step 1, then `pdctl doctor`. |
| 401 / unauthorized | The token was revoked or expired. `pdctl login` again, or create a new token and `pdctl setup --token`. |
| 403 / insufficient scope | Sign in again with `pdctl login` and approve all requested access, or use a token from a user with the needed role. |
| refreshing the login failed | `pdctl login` again. |
| audit log is not writable | The config dir (`~/.config/vitruvian/pagerduty-mcp/` or `$PAGERDUTY_MCP_HOME`) must be writable by you. Write actions are refused until it is. |
| rate limited (429) | Wait and retry. Do not poll; the dashboard shares one cache. |
