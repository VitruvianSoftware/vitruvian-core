---
name: tesla-setup
description: Connect a Tesla for the first time, or fix access that stopped working. Use when the user wants to set up, log in to, pair or reconnect their Tesla, or when a tesla tool reports "not set up", "not logged in", or a key / pairing error.
---

# Tesla setup

The car is reached through Tesla's official Fleet API. Tesla requires five
one-time steps before anything works. The user does them in a terminal with
`teslactl`; you guide them and check progress with `get_setup_status`.

Never ask the user for their Tesla password, client secret, or tokens in the
chat. `teslactl` asks for the client secret itself and never saves it.

## Before anything else: is the server running?

If the tesla tools are missing, or the MCP server "failed to connect",
`teslactl` is not on `PATH`. Download a prebuilt binary from
[Releases](https://github.com/VitruvianSoftware/vitruvian-tesla-mcp/releases),
install with `go install github.com/VitruvianSoftware/vitruvian-tesla-mcp/cmd/teslactl@latest`,
or in the vitruvian-core monorepo run
`bazel build //apps/mcp/vitruvian-tesla-mcp/cmd/teslactl` and copy
`bazel-bin/apps/mcp/vitruvian-tesla-mcp/cmd/teslactl/teslactl_/teslactl` to
`~/.local/bin/`. Then restart the agent session.

## Steps

Call `get_setup_status` first and skip the steps it reports done.

1. **Make the key and host it:** `teslactl keygen` creates
   `private-key.pem` and `public-key.pem`. Host the public key so
   `https://<domain>/.well-known/appspecific/com.tesla.3p.public-key.pem`
   serves `public-key.pem` exactly, on a domain the user controls. Never
   publish `private-key.pem`.
2. **Create the app.** At https://developer.tesla.com (signed in with the
   Tesla account, multi-factor auth on), create an application:
   - Allowed origin: `https://<domain>`.
   - Redirect URI: `http://localhost:8787/callback`.
   - Scopes: profile information, vehicle information, vehicle location,
     vehicle commands, vehicle charging management.
   - Note the client id and client secret.
3. **Save settings:** `teslactl setup --client-id <id> --domain <domain>`
   (add `--region eu` in Europe). It keeps the key from step 1.
4. **Register and log in:** `export TESLA_CLIENT_SECRET=...`, then
   `teslactl register` and `teslactl login` (it opens the browser).
5. **Pair the key:** `teslactl pair` prints `https://tesla.com/_ak/<domain>`.
   Open it on the phone with the Tesla app, near the car, and approve.
6. `teslactl doctor` checks every step.
7. **Other agents:** `teslactl install` adds this plugin to Claude Code,
   Antigravity and OpenCode on the same machine.

## Costs

Tesla bills Fleet API use (from 2025): about $0.002 per data read, $0.001 per
command and $0.02 per wake, with a $10 monthly credit for individual
developers. New accounts start with a $0 billing limit; the user may need to
add a payment method and raise the limit on developer.tesla.com if access is
suspended. Do not poll the car.

## Troubleshooting

| What the tool says | What to do |
|---|---|
| has not accepted this app's key | Step 5 again; the key must be approved in the Tesla app. |
| refreshing the Tesla login failed | `teslactl login` again (a password reset ends the login). |
| missing scopes / 403 | Add the scope on developer.tesla.com, then `teslactl login` again. |
| key at ... is not this machine's key | The hosted file differs from `public-key.pem`; republish it. |
| the car did not wake up in time | The car may be offline (no signal). Try again later. |
