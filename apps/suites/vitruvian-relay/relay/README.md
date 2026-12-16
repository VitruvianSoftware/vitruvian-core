<!--
Copyright (c) 2026 VitruvianSoftware

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
-->

# Vitruvian Desktop Relay server

The server AI apps and Macs both connect to. It keeps no call content: only
names, sizes and outcomes are logged, as JSON lines on stdout.

| Route | Who | What |
|---|---|---|
| `POST /mcp/d/{device}` | AI app (its own Zitadel client) | MCP over Streamable HTTP, answered as JSON |
| `POST /devices` | `vrelay login` | `{public_key, name, device_id?}`: with the `device_id` this person already has, replaces that computer's key; without one, adds a computer (up to 5 per person) |
| `GET /connect` | `vrelay run` | The device's WebSocket |
| `GET /.well-known/oauth-protected-resource[/mcp/d/{device}]` | anyone | Where to sign in |
| `GET /`, `/auth/login`, `/auth/callback`, `POST /auth/logout`, `GET /devices`, `/devices/{id}`, `POST /devices/{id}/rename`, `POST /devices/{id}/remove`, `GET /activity?device={id}`, `GET /static/relay.css` | a signed-in browser | [The dashboard](#the-dashboard) |
| `GET /waitlist`, `/waitlist/callback`, `POST /waitlist`, `POST /waitlist/remove` | anyone with a sign-in account | [The waitlist](#the-waitlist) (404 unless switched on) |
| `GET /admin/waitlist` | an admin's signed-in browser | The waitlist's list of people (404 unless switched on, and for anyone not in `ADMIN_SUBJECTS`) |
| `GET /healthz` | the cluster | Liveness |

Settings come from the environment (`src/config.rs`): `PUBLIC_URL`,
`ISSUER`, `PROJECT_ID`, `MCP_CLIENT_IDS`, `CONNECTOR_CLIENT_ID`,
`DASHBOARD_CLIENT_ID` (all three client id lists must be disjoint),
`MCP_CLIENT_LABELS` (optional, `Claude=<id>,Gemini=<id>`: what the dashboard
calls each AI app), `TOKEN_URI` (optional, overrides
`{ISSUER}/oauth/v2/token` for local runs and tests; it, `ISSUER` and
`JWKS_URI` must be https, or http on localhost or 127.0.0.1, or the relay will
not start),
`REQUIRED_ROLE` (default `relay-user`), `DATABASE_URL` (Postgres; the
connection is TLS checked against `DATABASE_CA_FILE`, or the system's
certificates, unless the URL says `sslmode=disable`, which is for tests),
`PORT`. The waitlist adds `WAITLIST_CLIENT_ID`, `WAITLIST_PROJECT_ID` and
`WAITLIST_ORG_ID` (all three or none: the relay refuses to start with only
some, or if the client id is also one of the other client ids) and
`ADMIN_SUBJECTS` (optional, comma-separated Zitadel user ids). It stops on
SIGTERM.

Access is invite-only: being able to sign in is not enough, the token must
carry the Zitadel project role `REQUIRED_ROLE`
(`urn:zitadel:iam:org:project:{PROJECT_ID}:roles`). A token without it is
refused with a 403 and logged as `auth_refused` code `role_missing`. The relay
authorises on client id and subject, never on audience alone, and a device
answers only its owner: one check (`App::owned_device`) decides it for every
route, so someone else's device looks exactly like one that does not exist.

## The dashboard

A few server-rendered pages (no JavaScript; `src/dashboard/`) where a signed-in
person sees their computers (online or not, last seen, the address to give an
AI app), the steps to add one to Claude or Gemini, and the last 200 calls, and
renames or removes a computer. Sign-in is the authorization-code flow with
PKCE (S256) against the `relay-dashboard` client; its token goes through a
third verifier pinned to `DASHBOARD_CLIENT_ID` and the same role, so a
dashboard token is refused at `/mcp`, `/devices` and `/connect`, and an AI
app's or the connector's is refused at `/auth/callback`. A sign-in becomes an
in-memory session (cookie `vr_session`; it ends at 12 hours or when the access
token expires, whichever is sooner, so a role taken away stops working with
the token; a restart signs everyone out). The sign-in always asks which
account (`prompt=select_account`), and at most 8 code exchanges run at once
(a ninth gets a plain 503 page). Every `POST` needs the session's CSRF token and an `Origin` equal to
`PUBLIC_URL`, or it gets a 403. Every route that names a computer goes through
`App::owned_device`. The activity page shows the tool, the time, the outcome
and the duration, never arguments: the relay keeps none. To look at the pages
without a database or an identity service, run
`DASHBOARD_PAGES_DIR=<dir> <relay test binary> --ignored write_pages_for_a_look`.

It closes an HTTP connection idle for 75 s (the first request's headers must
arrive within 10 s). A proxy in front must drop its idle upstream
connections sooner, or it will now and then reuse one the relay just closed
(a 503): set the gateway's upstream idle timeout to 60 s.

```
bazel test //apps/suites/vitruvian-relay/relay:unit_tests
bazel run //apps/suites/vitruvian-relay/relay:vitruvian-relay -- --version
```

## The waitlist

A public page where anyone with a sign-in account asks to be invited to
Vitruvian Desktop Relay. They sign in at `/waitlist` (their own Zitadel client
and project, so signing up grants no access to the relay), say
which AI app they use most (Claude, ChatGPT, Gemini or Other) and, in up to 500
characters, what they would use it for, and can take themselves off the list
again. Both answers are optional, are shown back only to the person who gave
them (escaped) and the admin page, and are never logged: logs carry codes and
counts only. Entries not updated for 365 days are deleted.

It is **off until `WAITLIST_CLIENT_ID`, `WAITLIST_PROJECT_ID` and
`WAITLIST_ORG_ID` are set** (the chart: `oidc.waitlistClientId`,
`oidc.waitlistProjectId`, `oidc.waitlistOrgId`; see
[deploying](deploy/README.md#the-waitlist-off-until-switched-on)). While it is
off, every waitlist and admin route answers like a path that does not exist.
Its sign-in uses its own cookies (`vr_waitlist`, `vr_waitlist_auth`, both
`Path=/waitlist`) and its own in-memory session store, so a flood of sign-ups
cannot push a dashboard session out. A waitlist token is refused everywhere
else, and no other client's token is accepted here. Every `POST` needs the
session's CSRF token and an `Origin` equal to `PUBLIC_URL`, or it gets a 403.

**To see who is waiting,** sign in to the dashboard as a person listed in
`ADMIN_SUBJECTS` (their Zitadel user id) and open `/admin/waitlist`: it lists
each person's sign-in id, when they joined, the AI app, whether they have added
a computer, and what they wrote. An empty `ADMIN_SUBJECTS` means nobody can open
it. Anyone else gets a 404.

**To invite someone,** add their sign-in id (shown on that page) to
`inviteUserIds` in `infrastructure/pulumi/platform/zitadel-apps-relay` and merge;
CI grants them the `relay-user` role. There is no invite button: roles are code.

## Status pushes: CI runs and releases

GitHub tells the relay when a GitHub Actions run finishes or a release is
published, and an AI app hears about it from two of the relay's own tools, so
an agent waiting on CI does not have to ask GitHub again and again:

- **`wait_for_status`** waits (up to 75 s, under the call budget and
  Cloudflare's 100 s) for the next run or release that matches its filters
  (`repo`, `kind`, `branch`, `pull_request`, `run_id`, `tag`), and answers with
  how it ended and a cursor. Calling it again with `after` set to that cursor
  picks up where it left off, so nothing is missed between calls. A `run_id`
  or `tag` that already finished is answered at once.
- **`recent_status`** lists what finished in the last day.

Both are **read-only and need no approval**: they read what GitHub reported,
never reach the computer (they work with it offline), and start, re-run or
cancel nothing. They have their own rate bucket (the `check_request` one), so
waiting on CI never uses up a person's calls, and they are left out of the
activity list, which is for what happened on the computer.

GitHub posts to **`POST /hooks/github`** (a repository or organisation webhook,
content type `application/json`, events "Workflow runs" and "Releases"). A
delivery counts only with a valid `X-Hub-Signature-256` for the configured
secret; a redelivery (same `X-GitHub-Delivery`) is kept once. Only
`workflow_run` with action `completed` and `release` with action `published`
are kept. Who hears about which repository is the relay's setting, never the
payload's. Every string from GitHub (a branch name is chosen by whoever opens a
pull request) is cut to plain characters and a short length before an AI app
sees it, and the tools say to treat it as data. Events are kept in memory, 200
per person for a day; a restart forgets them.

It is **off until `GITHUB_WEBHOOK_SECRET` (32+ characters) and `STATUS_REPOS`
(`owner/name=<Zitadel user id>`, comma separated) are both set** (the chart:
`statusHooks`; see [deploying](deploy/README.md#status-pushes-off-until-switched-on)).
While it is off, `/hooks/github` is a 404 and the two tools are not listed.

**Which AI apps show these.** MCP lets a server push notifications, but the
apps differ in what they do with them, which is why this is a tool the agent
calls rather than a notification:

- Claude on the web, desktop and phone do not support resource subscriptions,
  and the relay answers JSON with no event stream, so an unasked push would
  reach no one. A tool call reaches every app.
- Claude Code shows `list_changed` and, in its research-preview "channels", a
  local server's pushes; neither reaches it through a remote connector today.
- The next step is to answer `wait_for_status` as an MCP task, which Claude's
  apps check for themselves and hand to Claude when it finishes.

## Tenant isolation, and its canaries

One person must never reach another's computer or request.
`tests/isolation.rs` has Alice and Bob, each with two computers (both call one
"MacBook Pro"), and checks that what Alice is told about Bob's computer or
request is byte for byte what she is told about one that does not exist, and
that Bob's side is untouched. There are two checks, and each is the only place
its question is decided: `App::owned_device` for every route that names a
computer, and `Mcp::owned_request` for every request id.

```
bazel test //apps/suites/vitruvian-relay/relay:vitruvian_relay_isolation_test
bazel test //apps/suites/vitruvian-relay/relay:vitruvian_relay_isolation_canary_test
bazel test //apps/suites/vitruvian-relay/relay:vitruvian_relay_isolation_request_canary_test
```

A check that cannot fail would prove nothing, so each check has a canary: the
same tests built against a relay with that one check broken on purpose (the
`relay_broken_ownership` and `relay_broken_request_ownership` cfgs, each in
exactly one place), run by `tests/expect_failure.sh`. A canary passes only if
the tests named for its break all fail, and some other test still passes (so
the failures are the break being noticed, not the database being down).

- The device canary (`App::owned_device`) must fail
  `mcp_initialize_tools_list_and_call_on_bobs_device`,
  `dashboard_device_page_rename_remove_for_bobs_device`,
  `hello_with_bobs_device_id` and `check_request_on_bobs_device_endpoint`.
- The request canary (`Mcp::owned_request`) must fail
  `check_request_with_bobs_request_id`.

Other isolation tests are not protected by a canary, because something else
holds even when those two checks are broken, and they pass in both canaries:
`register_with_bobs_device_id` and the rename and remove forms (the store only
changes a row its owner asks about), `rejoin_never_crosses_people` (a retry's
key includes the person), `activity_lists_only_own_rows` (the activity query
is by person), `protected_resource_metadata_for_bobs_device` (a public route
that never looks at who owns what) and `same_names_stay_separate`. They are
there to show those layers hold, not to notice a broken check.
