# Tracking upstream God's Eye View

`apps/web/gods-eye-view` is a copy of
[bilawalsidhu/gods-eye-view](https://github.com/bilawalsidhu/gods-eye-view), which
ships fixes and features most days. This directory keeps the copy in step with it.
It is the counterpart of `apps/desktop/vitruvian-atrium`'s upstream tracking, adapted for
a copy that was not refactored. Everything in it is this repository's own: upstream
has no `upstream/` directory.

## What this copy is

Upstream at one commit (the base), plus three things:

- the MIT header `bazel run //tools/license:add` puts on every source file.
  Upstream's own notice stays in `LICENSE`;
- the local changes [`local-changes.tsv`](local-changes.tsv) lists, each with why:
  files only here (`added`), files changed here (`modified`) and upstream files
  left out (`deleted`);
- nothing else.

`check` proves it: it sets each file's header aside, compares the rest with the
base, and fails on any difference the list does not name, or on a row that no
longer matches a difference.

## Why the whole tree, not commit by commit

The Vitruvian desktop app was restructured after its import, so each upstream
commit has to be placed by hand and the fork keeps a ledger of every commit. This
copy keeps upstream's layout, so a sync is one three-way merge of the whole tree
from the old base to upstream's latest. Files this copy never changed take
upstream's version as they are; only the listed files need a merge. No commit is
skipped, so no per-commit ledger is needed: the base line records where the copy
stands, and each sync's pull request lists what landed upstream.

## The pieces

- **The list**, [`local-changes.tsv`](local-changes.tsv): its `# base` line is the
  upstream commit this copy matches, with its tree, so the base is found again if
  upstream rewrites its history. Each row is `path<TAB>change<TAB>why`. A path
  ending in `/` covers a directory of files only here.
- **The tool**, run as `bazel run //apps/web/gods-eye-view:track_upstream -- <command>`:
  - `status` shows how far upstream has moved past the base, its merged pull
    requests, and anything `check` would fail on;
  - `check` exits non-zero unless the copy is the base plus the listed changes;
  - `sync` merges upstream's latest into the copy and moves the base line. It
    writes conflicts into the files with markers, as git does, and prints a
    report: what merged into a local change, what to resolve, and the follow-ups
    below;
  - `check-changes` validates the list's format, offline.

  `bazel test //apps/web/gods-eye-view:upstream_test` tests the tool against
  throwaway repositories and checks the committed list. It runs in this app's
  presubmit.
- **The watch**, `.github/workflows/gods-eye-view-upstream-watch.yaml`, runs
  daily. It keeps one issue, "Upstream gods-eye-view: changes to sync", that
  lists the upstream pull requests not yet in the copy and any unlisted local
  change. It comments when new ones land, and closes the issue when the copy is
  caught up.
- **The weekly sync**, [`SYNC.md`](SYNC.md), is what an agent follows to merge
  upstream and land it. Antigravity's scheduled automation (`Weekly Upstream
  Projects Sync`, `weekly-atrium-extensions-sync`) runs it every Monday at
  7:30 AM (`America/Los_Angeles`) alongside sibling projects in
  `docs/guides/upstream-sync.md`. The automation holds only the schedule and
  points to those runbooks on `origin/main`, so the steps change through pull
  requests like any other file here.

## Local changes

Keep the list short. Each row is a merge to resolve in every sync from then on.

- Put what only this repository needs in a file of its own (`BUILD.bazel`,
  `Dockerfile`, `server.mjs`, `scripts/bazel-unit-tests.mjs`) rather than in an
  upstream file.
- Change an upstream file only when there is no other way, and say why in its row.
- When upstream makes a local change unnecessary, drop the change and its row.
  `check` names a row that no longer matches anything.
- A fix that would help upstream too belongs upstream as a pull request. Once it
  lands there, the next sync drops the local copy of it.

## Upstream docs that name deleted scripts

Many upstream files still say to run `./scripts/dev-fresh.sh` and its siblings.
Those shell scripts are gone from this copy. Native Rust launchers replaced them.
We left the upstream files alone on purpose. Each edit would be a merge to
resolve in every weekly sync. Use this table instead:

| Upstream docs say | Run here |
|---|---|
| `./scripts/dev-fresh.sh` | `bazel run //apps/web/gods-eye-view:dev_fresh` |
| `./scripts/dev-secure.sh` | `npm run dev:secure` (runs `:dev_secure`) |
| `./scripts/dev-cctv.sh` | `bazel run //apps/web/gods-eye-view:dev_cctv` |
| `./scripts/opensky-import-client.sh` | `npm run opensky:import` (runs `:opensky_import_client`) |
| `scripts/verify-cesium-assets.sh` | `bazel run //apps/web/gods-eye-view:verify_cesium_assets` |

The files that mention them: `README.md`, `CONTRIBUTING.md`, `SECURITY.md`,
`CHANGELOG.md`, `docs/CURRENT-STATE.md`, `docs/opensky-auth.md`, a comment in
`vite.config.js`, and the `scripts/` helpers `qa-recent-imagery.mjs`,
`qa-vessel-cards.mjs`, `qa-vessel-datum.mjs`, `setup-doctor.mjs`,
`track-regression.mjs` and `qa-l9-matrix.mjs`. Their hints tell you to start
the dev server with `dev-fresh.sh`; start it with the first row instead.

One of them breaks rather than misleads. `scripts/qa-l9-matrix.mjs` is upstream's
file and not in the list. Its check A8 reads `scripts/dev-fresh.sh`, so it
reports a crash (the other checks still run). A8 tests the launcher's
localhost-by-default and LAN warning, which the Rust launcher in
`scripts/src/dev_helpers.rs` now does. Skip it with `--skip A8`, and cover the
same ground with `bazel test //apps/web/gods-eye-view:scripts_test`.

## The production server

Upstream serves its `/api` routes from its Vite dev server. The production image
runs `server.mjs`, which serves the built `dist/` and mounts upstream's own route
handlers: the provider plugins in `server/providers/local.js`, installed through
each plugin's `configurePreviewServer` hook, as `vite preview` installs them. So
a route upstream adds or changes under `server/providers/` reaches production
with the sync that brings it; nothing re-implements it here.

Running upstream's code the way `vite preview` does has two consequences:

- Upstream's credential panel (`/api/setup/*`) installs in its dev server only,
  so production never serves it.
- Upstream's same-site gate stays on. Its paid routes (OpenAI, Google Places,
  Street Level) refuse a request carrying reverse-proxy headers, which every
  request through the cluster gateway does, so the public site never spends a
  configured key.
- So production sets no `MAPILLARY_CLIENT_TOKEN`. Street Level gets its
  coverage tiles only through the gated `/api/mapillary/tiles` proxy, which
  answers 403 behind the gateway, so a token would change nothing a visitor
  sees. The build would also put the token in the public bundle. Turning
  Street Level on in production means exempting the two `/api/mapillary`
  routes from the gate first, and only then adding the token.

The Dockerfile copies `server/`, `src/`, `config/` and `scripts/` whole, since
upstream's handlers import from all four and read `config/` and
`src/data/local_data/` at run time. `:server_test` boots `server.mjs` from the
image's layout, with outbound network stubbed, and checks that it serves every
route upstream mounts for `vite preview` and none of the dev-only ones; a new
dev-only route fails it until someone decides about it. `sync` still lists
upstream's changes to its dev-server wiring (`server/` outside
`server/providers/`, and `build/`), such as a plugin `vite.config.js` adds
outside `localProviderPlugins` or a header `build/vite.js` sets, which
production does not run.

Satellites are the one feed production does not take straight from its
source: connections from the homelab to celestrak.org time out, so
`.github/workflows/gods-eye-view-tle-mirror.yaml` runs the Rust mirror
(`scripts/src/tle_mirror.rs`, `:tle_mirror`) every 6 hours from GitHub's runners and publishes each group the client
requests on the `gods-eye-view-tle` branch. The deployment points
`CELESTRAK_TLE_MIRROR_URL` at that branch, and the Celestrak provider tries it
before CelesTrak (a local change to `server/providers/space/celestrak.js`).
`:tle_mirror_test` fails when the client requests a group the mirror lacks,
or when the mirror's URL drifts from the server's.

## Subdirectories & Boundaries
- [src](./src/README.md): Component package providing implementation for apps/web/gods-eye-view/upstream/src.

