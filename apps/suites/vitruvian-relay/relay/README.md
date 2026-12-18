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
| `POST /mcp/d/{device}` | AI app (its own Zitadel client) | MCP over Streamable HTTP, answered as JSON. The address picks the computer a call goes to by default; a call can name another of the person's computers ([several computers](#several-computers-from-one-conversation)) |
| `POST /devices` | `vrelay login` | `{public_key, name, device_id?}`: with the `device_id` this person already has, replaces that computer's key; without one, adds a computer (up to 5 per person) |
| `GET /connect` | `vrelay run` | The device's WebSocket |
| `GET /.well-known/oauth-protected-resource[/mcp/d/{device}]` | anyone | Where to sign in |
| `GET /`, `/auth/login`, `/auth/callback`, `POST /auth/logout`, `GET /devices`, `/devices/{id}`, `POST /devices/{id}/rename`, `POST /devices/{id}/remove`, `GET /activity?device={id}`, `GET /static/relay.css` | a signed-in browser | [The dashboard](#the-dashboard) |
| `GET /waitlist`, `/waitlist/callback`, `POST /waitlist`, `POST /waitlist/remove` | anyone with a sign-in account | [The waitlist](#the-waitlist) (404 unless switched on) |
| `GET /admin/waitlist` | an admin's signed-in browser | The waitlist's list of people (404 unless switched on, and for anyone not in `ADMIN_SUBJECTS`) |
| `GET /help`, `/help/{id}` | anyone, no sign-in | [The help centre](#the-help-centre): the help articles as pages (404 for an id that is not an article) |
| `GET /healthz` | the cluster | Liveness |

## The relay's own tools

Every computer's tool list ends with tools the relay answers itself. They never
reach a computer, so they work with every computer offline.

| Tool | What it does | Bucket |
|---|---|---|
| `check_request` | The result of a request that was waiting for approval (any computer of the caller's) | its own (600/min) |
| `list_devices` | The caller's computers: `id`, `name`, `online` (connected now), `last_seen` and `last_seen_ago`, `this_endpoint` (the one the address is for), and `platform` ("macOS 27.3, arm64") for a computer that is connected and said one; left out otherwise (the relay does not keep it) | 60/min, shared with `relay_help` |
| `relay_help` | A short guide: what the relay is, tool groups, approvals and long calls (`get_tool_result`), several computers, jobs, where the docs are. Optional `topic` (`overview`, `tools`, `devices`, `approvals`, `jobs`, `docs`); anything else returns all of it | as `list_devices` |
| `get_tool_result` | The status or result of a call that answered "still running" or "waiting for you to allow this", by its `call_id` (any computer of the caller's). Running: how long, and to ask again rather than resend; waiting: the approval text; finished: exactly what the call answered. Same lookup and rules as `check_request`, which keeps working as it was | the `check_request` one |
| `list_remote_tool_calls` | The caller's calls the relay is holding past their request's wait: `call_id`, computer, tool, state (`running`, `waiting_for_approval`, `finished`, `finished_with_error`, or `no_longer_available` when the relay let go of the result to stay under its memory caps), seconds since it started, and `kept`. Newest first, at most 50. Never arguments or results. Optional `device` (id or exact name) for one computer | the `check_request` one |
| `keep_tool_result` | Panels only (`_meta.ui.visibility: ["app"]`): keeps a held call's result for 30 minutes after it finished instead of 5, even once handed over, so `get_tool_result` can read it again. Works only while the relay still holds the call (within 5 minutes of it finishing). At most 10 kept results and 8 MiB per person and 32 MiB across the relay. A call still running counts as 64 KiB; when it finishes its real size is checked, and if that is over a cap it loses only its keep (it is held the usual 5 minutes). Past a cap a keep is refused in plain words, never by dropping someone else's | the `check_request` one |
| `who_am_i` | The caller's account id (the relay is given no name or email), their computers and whether each is online, their tool calls to their computers in the last 30 days (not the relay's own tools, not calls that never reached a computer, and a retry that joined a call already running is not counted again; the activity list is kept 30 days, so it cannot count further), and the per-minute limits. There is no monthly quota, so no usage percentage | as `list_devices` |
| `search_remote_support` | Ranks the help articles for a few words (`query`, and optionally `kind`: `question` or `problem`) and returns at most 4 with a link each, and a fresh `support_case_id` | its own (30/min, burst 10) |
| `read_remote_support_article` | One help article in full (`article_id`), with its source link | as `search_remote_support` |
| `report_remote_support_outcome` | Records how a case ended: `support_case_id`, `outcome` (`resolved`, `still_blocked`, `article_not_relevant`, `gave_up`) and a short `resolution` note. Changes nothing else; [what is recorded](#the-help-centre) | as `search_remote_support` |
| `wait_for_status`, `recent_status` | CI runs and releases ([status pushes](#status-pushes-ci-runs-and-releases)); only when switched on | the `check_request` one |

**Long calls.** For every AI app (Claude, Gemini, any other), a computer's
call that has not finished after 12 seconds answers "still running" with its
`call_id`, as text and in `_meta["io.vitruvian/call_id"]`, and is not an
error. This matches Desktop Commander's hosted service, and comes before the
~15 s after which Claude gives up and sends a call again. The app then calls
`get_tool_result` with the id; it must not send the call again. The call goes
on, parked: an identical retry joins it. Cancelling a request that joined a
backgrounded call stops the call, unless a panel kept it (`keep_tool_result`):
then the cancelled request only lets go and the call goes on. A dialog that
opens before 12 s keeps its own earlier reply (at 10 s), which now names
`get_tool_result` too. The relay's own tools are never answered this way.

**A panel's call is not answered early.** A tool only a panel calls
(`_meta.ui.visibility` lists `app` and not `model`, on the computer the call
goes to, such as desktop-commander's `approve_reviewed_call`) gets neither
early answer: its request waits for the result for up to the whole call budget
(90 s), and only then answers "still running" as above. The early answers are
for an AI app, which comes back with `get_tool_result`; a panel never does, so
an early answer ended its run with nothing (the review panel said "The one-time
run wasn't available" whenever the Allow dialog took more than 10 s). The
gateway in front of the relay waits 120 s on `/mcp/` for this
(`deploy/chart/templates/httproute.yaml`; Envoy's default is 15 s), and a test
in `src/mcp.rs` keeps that above the call budget.

**What the relay holds, and for how long.** A finished result is held 5
minutes (30 when kept), and goes within about a second of that: the sweeper
wakes at the next expiry, and at least every second. Memory is capped. Each
person may hold 16 MiB of ordinary results; past that their own oldest go,
those already handed over first, never anyone else's. So, by design, a result
already handed over can go before its 5 minutes are up when its person is at
the cap, and reading it again then says it is no longer available. Across the relay the
cap is 32 MiB of ordinary results and 32 MiB of kept ones, half the pod's
128 MiB, the rest left for calls in flight. Past the relay-wide cap a newly
finished result is not held. A request still waiting on it gets it as usual;
a later `get_tool_result` says it is no longer available. A `get_tool_result`
or `check_request` that finds a call still running or waiting for approval is
not put in the activity list (an app polls every few seconds); the one that
gets the result is.

The three help tools are listed after `relay_help` on every path the relay
serves (`/mcp/d/{device}` for Claude and `/mcp/app/{device}` for Gemini) and
need the same sign-in as any call.

A computer's own tool with one of these names is dropped from the list (and
logged, `tool_dropped`): the relay answers the name itself. A computer's tool that
declares a `device` input property of its own is passed through untouched (no
relay `device` argument is added to it; see below).

### The help centre

Help articles about the relay (connecting a computer, a computer showing
offline, adding it to Claude or Gemini, approvals, `rules.toml`, pausing,
updating, limits, privacy), kept as Markdown in `relay/src/support/articles/` (`*.markdown`) with a short
front matter (`id`, `title`, `summary`, `tags`) and compiled into the binary
(`src/support/`). The same files serve two readers:

- **People:** `GET /help` lists every article and `GET /help/{id}` shows one,
  with no sign-in, in the dashboard's frame, stylesheet and security headers
  (`src/support/pages.rs`). The chart publishes `/help` and `/help/`.
- **AI apps:** `search_remote_support`, `read_remote_support_article` and
  `report_remote_support_outcome`, answered by the relay, so they work with
  every computer offline. An article's source link is
  `{PUBLIC_URL}/help/{id}`.

Search is plain keyword matching over each article's title, tags, summary and
body (the title and tags weigh most; a `problem` nudges troubleshooting
articles up). To add an article, add the file and one line to `FILES` in
`src/support/articles.rs`; the tests check that it parses, has a unique id and
title, and renders.

**What is recorded.** The relay never keeps what the person or the AI app
wrote. The search words and the outcome's note are not logged, not stored and
not in a metric. A search logs `support_search` with the ids of the articles it
returned and its `case_id`; a read logs `support_read` with the article id; an
outcome logs `support_outcome` with the `case_id`, the outcome (one of four
fixed words) and the article ids that case returned (kept in memory for a day,
per person; `case_known` is false if the relay no longer has the case), and
counts the outcome in `relay_support_outcomes_total{outcome=...}` on the
metrics port. Reporting the same `support_case_id` again is allowed, and counts
again.

### Tool panels (MCP Apps)

A tool can name a page (an MCP App) that the AI app shows with its result:
`_meta.ui.resourceUri`, a `ui://` address. The relay passes each tool's
`title`, `annotations`, `_meta` and `outputSchema` through `tools/list` as the
computer listed them (next to the added `device` argument), and then serves the
page:

| Method | What it does |
|---|---|
| `resources/list` | The relay's own approval view, then each page the computer's tools name, once each (a computer that is offline lists the person's newest online one's, as `tools/list` does) |
| `resources/read` | The relay's own `ui://relay/approval`; for any other `ui://` address, the page read from the person's computer that announces it |

For a computer's page the relay looks only at the person's own computers
(`Mcp::owned_devices` again): this connection's own computer if it announces the
address, else their most recently connected online one that does, and asks it
with a `read_resource` frame (up to 20 s, under the call budget). It is told
"Resource not found" when none does, whoever's the page is and whether or not
that computer is connected; a connector too old to read pages (its `hello` does
not list the `read_resource` feature) is never sent the frame and the AI app is
told to update vrelay; a refusal from the computer comes back as the error. Whatever the computer sends is checked
before it goes on: every entry must be for the address asked and have the type
`text/html;profile=mcp-app`, or the AI app is told the computer sent something
else. `ui://relay/` belongs to the relay: a computer cannot announce or serve an
address under it, and `ui://relay/approval` is listed once. Reading pages has the
`check_request` bucket, and is in the log (tool `resources/read`) but not in the
activity list: it is a page, not something done on the computer.

#### A panel's own calls follow the panel

A panel opened by a tool run on another computer (`review_device_call` with
`device` set) makes its own calls (`prepare_reviewed_call`,
`approve_reviewed_call`) through the AI app with no `device`. They have to
reach the computer the panel came from, so the relay remembers, for each
person's session, which computer last ran a tool that names a panel, and sends
a later call with no `device` there when the tool is **only for panels**
(`_meta.ui.visibility` lists `app` and not `model`) and the panel's tool ran
within the last 10 minutes (the 10 minutes start again when the panel's tool
finishes without an error, and with each follow-up that is sent on, so a long
review is not cut off; a panel call that is refused, limited, unroutable or
ends in an error leaves nothing remembered). Whether a tool names a panel is
read from the list of the computer it goes to. Each person keeps at most 64
sessions, their oldest going first, so one person cannot push out another's.
desktop-commander 0.3.6's follow-up tools carry no
`resourceUri` (only that `visibility`), so the session's most recent panel is
the only link there is. Not followed: a tool the model also calls, even one
that names the same panel; a call that names its `device`; a computer that is
offline or no longer the person's (the call goes where it would have). The
memory is kept per person and session and the computer is checked against the
person's own computers like any `device`, so nobody's panel can route someone
else's call. A sessionless request (the 2026-07-28 style) has no session to
remember, so its follow-ups go to the endpoint's computer.

### Several computers from one conversation

Each tool the relay lists for a computer has one more optional argument,
`device`: the id, or the exact name (any capitals), of another of the caller's
computers. The relay removes it and sends the call there instead; the tool list
itself still comes from the computer the address is for (unless it is offline,
see below). Only the caller's own
computers are looked at (`Mcp::owned_devices`, the one check, which asks the
store for that person's devices only), so:

- a computer that is someone else's, removed, or never existed gets one answer
  ("None of your computers matches that device"), and nothing is sent anywhere;
- a name two of the caller's computers share gets "More than one of your
  computers has that name", and the id has to be used;
- an offline computer gets the same "offline" answer as before, naming it;
- an empty `device` (`""` or spaces) is an error, never "this computer": only
  leaving it out, or `null`, means the connection's own. Names are compared
  trimmed and ignoring case;
- a tool that declares a `device` property of its own keeps it: the relay adds
  nothing to its schema and neither removes nor routes on its `device`, so the
  arguments reach the connection's own computer untouched;
- the relay's own tools ignore `device` (`check_request` finds a request on any
  of the person's computers by itself);
- while the connection's own computer is offline, `tools/list` shows the tools
  of the person's most recently connected online computer (still only theirs, so
  the AI app can discover `device`; with none online, just the relay's tools).
  A call with no `device` to the offline one gets the usual offline answer plus
  a sentence naming the person's other online computers and saying to pass
  `device`.

The call is for that computer in every way that matters: its row in the
activity list and the call log carry its id, the retry key and the "waiting for
approval" text use it, and approval stays with that computer's connector. A
`device` call spends the caller's call limit like any other, before the
computer is looked up (so made-up names cannot hammer the database), and gives
the place back if it joins a call that is already open. A call with an
unknown `device` therefore still counts against the per-person call allowance.
A `request_id` (the same id as a `call_id`) belongs
to the person, so `check_request` and `get_tool_result` find it whichever
computer it ran on, and never for anyone else.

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
computer, and `Mcp::owned_request` for every request id (`check_request`,
`get_tool_result`, `keep_tool_result`); `list_remote_tool_calls` lists through
`Mcp::held_calls`, the same question for a list. Naming a computer in the `device`
argument or listing computers (`list_devices`, `who_am_i`) goes through a third,
`Mcp::owned_devices`.

```
bazel test //apps/suites/vitruvian-relay/relay:vitruvian_relay_isolation_test
bazel test //apps/suites/vitruvian-relay/relay:vitruvian_relay_isolation_canary_test
bazel test //apps/suites/vitruvian-relay/relay:vitruvian_relay_isolation_request_canary_test
```

A check that cannot fail would prove nothing, so each check has a canary: the
same tests built against a relay with that one check broken on purpose (the
`relay_broken_ownership` cfg breaks `App::owned_device` and
`Mcp::owned_devices`, and `relay_broken_request_ownership` breaks
`Mcp::owned_request` and `Mcp::held_calls`), run by `tests/expect_failure.sh`. A canary passes only if
the tests named for its break all fail, and some other test still passes (so
the failures are the break being noticed, not the database being down).

- The device canary (`App::owned_device` and `Mcp::owned_devices`) must fail
  `mcp_initialize_tools_list_and_call_on_bobs_device`,
  `dashboard_device_page_rename_remove_for_bobs_device`,
  `hello_with_bobs_device_id`, `check_request_on_bobs_device_endpoint`,
  `gemini_flow_reaches_only_own_computer`,
  `alice_cannot_sign_in_an_app_to_bobs_computer`,
  `device_argument_with_bobs_device_id`,
  `device_argument_with_bobs_device_name`,
  `device_argument_with_a_shared_name_is_alices_own`,
  `list_devices_never_shows_bobs_devices`,
  `reading_a_panel_never_reaches_bobs_computer`,
  `listing_resources_never_shows_bobs_panels` and
  `who_am_i_never_shows_bobs_computers_or_calls`.
- The request canary (`Mcp::owned_request` and `Mcp::held_calls`) must fail
  `check_request_with_bobs_request_id`, `get_tool_result_with_bobs_call_id`,
  `keep_tool_result_with_bobs_call_id` and
  `list_remote_tool_calls_never_shows_bobs_calls`.

Other isolation tests are not protected by a canary, because something else
holds even when those two checks are broken, and they pass in both canaries:
`register_with_bobs_device_id` and the rename and remove forms (the store only
changes a row its owner asks about), `rejoin_never_crosses_people` (a retry's
key includes the person), `activity_lists_only_own_rows` (the activity query
is by person), `protected_resource_metadata_for_bobs_device` (a public route
that never looks at who owns what) and `same_names_stay_separate`. They are
there to show those layers hold, not to notice a broken check.
