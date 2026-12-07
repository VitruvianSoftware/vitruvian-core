# upstream-track

## What it gives you

A standard-library-only Rust library (`vitruvian_upstream_track`) and Bazel macro
(`upstream_tracking`) that track a vendored or copied upstream Git repository
against a single `local-changes.tsv` manifest.

It provides five commands through a generated `:track_upstream` target:

- `check-changes` — validates `local-changes.tsv` syntax offline (wired as `:upstream_test`).
- `check` — proves the local copy equals the pinned upstream `# base` commit plus
  exactly the `added`, `modified`, and `deleted` rows in `local-changes.tsv`.
- `status [--check] [--markdown] [--previous-body FILE]` — reports commits behind
  upstream, drift against `local-changes.tsv`, and emits the GitHub tracking-issue
  Markdown consumed by daily `*-upstream-watch.yaml` workflows.
- `sync [--to REV] [--dry-run] [--report FILE] [--allow-dirty]` — performs a
  three-way merge (`git merge-file`) from `# base` to `REV` (default: upstream
  branch head), skips files under `deleted` directory exclusions, triggers
  configured `watch_hints` follow-ups (e.g. frontend or lockfile rebuilds), and
  updates the `# base` line.
- `print-base [REV]` — resolves an upstream commit and prints the `# base\t<sha>\ttree\t<tree>`
  line when bootstrapping a new `local-changes.tsv`.

## When to use it

Use `upstream_tracking` for every upstream-backed Vitruvian Atrium extension
(such as `vitruvian-hub` and `vitruvian-scribe`) and any whole-tree upstream
copy (such as `gods-eye-view`) whose layout matches upstream closely enough for
three-way tree merges. See
[`docs/guides/upstream-backed-atrium-extensions.md`](../../docs/guides/upstream-backed-atrium-extensions.md)
for the complete SOP.

## When not to use it

Do not use this package for heavily restructured forks where upstream commits
cannot be three-way merged by path and require a per-commit triage ledger (for
example, `apps/desktop/vitruvian-atrium/upstream/ledger.tsv`), or for normal
third-party library dependencies managed in lockfiles (`MODULE.bazel`,
`Cargo.toml`, `package.json`, `go.mod`).

## Example

```starlark
load("//packages/upstream-track:defs.bzl", "upstream_tracking")

upstream_tracking(
    upstream_name = "DashHub",
    upstream_url = "https://github.com/alexistb2904/DashHub",
    upstream_branch = "main",
    watch_hints = {
        "web/": "Frontend source changed upstream: rebuild `upstream/web/dist/` from the pinned commit.",
        "server/requirements.txt": "Upstream Python dependencies changed: refresh `python/requirements-{arm64,x86_64}.lock`.",
    },
)
```

Then run:

```sh
bazel test //apps/extensions/atrium/vitruvian-hub:upstream_test
bazel run //apps/extensions/atrium/vitruvian-hub:track_upstream -- status
bazel run //apps/extensions/atrium/vitruvian-hub:track_upstream -- check
bazel run //apps/extensions/atrium/vitruvian-hub:track_upstream -- sync --report /tmp/sync.md
```

## Depend on it

Load `upstream_tracking` from `//packages/upstream-track:defs.bzl` in your
package `BUILD` file (preferred — wires both `:track_upstream` and
`:upstream_test` with zero per-package Rust code), or depend directly on
`//packages/upstream-track:vitruvian_upstream_track`.

## Constraints

- Standard library only (zero third-party crates), so consumers add no Cargo
  dependencies and builds stay fast.
- Requires `git` on `PATH` for `check`, `status`, `sync`, and `print-base`
  (`check-changes` and `:upstream_test` are 100% offline and require no `git`).
- Directory prefix rows (ending in `/`) are allowed for `added` and `deleted`
  entries (never `modified`). Exact paths take precedence over prefixes; longer
  prefixes take precedence over shorter ones (allowing `web/` `deleted` with
  `web/dist/` `added`).
- Set `strip_mit_header = False` (default) for vendored `upstream/` trees
  exempt from `//tools/license`, and `strip_mit_header = True` for whole-repo
  copies where `//tools/license:add` prepends VitruvianSoftware MIT headers.
