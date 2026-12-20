# Upstream-Backed Vitruvian Atrium Extensions (SOP & Conventions)

This guide is the authoritative standard for building, tracking, syncing, testing, and releasing **upstream-backed Vitruvian Atrium extensions** in `vitruvian-core` — Protocol 2 extensions that wrap or incorporate an upstream open-source project (such as **Vitruvian Hub** wrapping DashHub, or **Vitruvian Scribe** wrapping Handy).

Follow this guide so every upstream-backed extension shares one exact directory layout, one zero-duplication upstream-tracking engine (`//packages/upstream-track`), one daily watch workflow, and one release + catalog lifecycle.

- **Worked examples:** [`apps/extensions/atrium/vitruvian-hub/`](../../apps/extensions/atrium/vitruvian-hub/) (Python runtime supervised by Rust `vitruvian_tool_kit`), [`apps/extensions/atrium/vitruvian-github/`](../../apps/extensions/atrium/vitruvian-github/) (native Swift `VitruvianToolKit`), and [`apps/web/gods-eye-view/upstream/`](../../apps/web/gods-eye-view/upstream/) (whole-repo upstream copy).
- **Shared tracking package:** [`packages/upstream-track/`](../../packages/upstream-track/README.md) (`//packages/upstream-track:defs`).
- **Extension placement rule:** [`apps/extensions/README.md`](../../apps/extensions/README.md) (enforced by `//tools/conformance:check` in `layout.rs`).

---

## 1. Naming & Branding Conventions

Every extension that lives only inside Vitruvian Atrium follows one naming scheme across paths, manifests, releases, and catalog entries:

| Artifact | Convention | Example (`hub`) | Example (`scribe`) |
|---|---|---|---|
| Directory | `apps/extensions/atrium/vitruvian-<noun>/` | `apps/extensions/atrium/vitruvian-hub/` | `apps/extensions/atrium/vitruvian-scribe/` |
| Tool ID (`vitruvian-tool.json`) | `dev.vitruvian.<noun>` | `dev.vitruvian.hub` | `dev.vitruvian.scribe` |
| Display name | `Vitruvian <Noun>` | `Vitruvian Hub` | `Vitruvian Scribe` |
| Release tag prefix | `vitruvian-<noun>-v` | `vitruvian-hub-v` | `vitruvian-scribe-v` |
| Release zip asset | `Vitruvian<Noun>-{version}-tool.zip` | `VitruvianHub-0.1.1-tool.zip` | `VitruvianScribe-0.1.0-tool.zip` |
| Release workflow | `.github/workflows/vitruvian-<noun>-release.yaml` | `vitruvian-hub-release.yaml` | `vitruvian-scribe-release.yaml` |
| Watch workflow | `.github/workflows/vitruvian-<noun>-upstream-watch.yaml` | `vitruvian-hub-upstream-watch.yaml` | `vitruvian-scribe-upstream-watch.yaml` |
| Tracking issue title | `Upstream <UpstreamName>: changes to sync` | `Upstream DashHub: changes to sync` | `Upstream Handy: changes to sync` |

**Rules:**
1. **Check for naming collisions first** across `apps/`, `packages/`, `catalog/tools.json`, and `docs/`.
2. **Placement is enforced by CI:** `vitruvian-tool.json` MUST sit directly at `apps/extensions/atrium/vitruvian-<noun>/vitruvian-tool.json` (or `<app>/atrium-extension/vitruvian-tool.json` for a standalone app). `//tools/conformance:check` fails on any other path.
3. **Trademark & brand hygiene:** Permissive open-source licenses (MIT, Apache-2.0, BSD) cover source code, not upstream trademarks or logos. Use Vitruvian branding (`Vitruvian <Noun>`, SF Symbol `icon`), attribute the upstream project in `description`, `UPSTREAM.md`, and `THIRD_PARTY_NOTICES.md`, and exclude upstream logos/icons/promotional assets from `upstream/`.

---

## 2. Standard Directory Layout

Keep vendored upstream runtime files strictly inside `upstream/` and first-party tracking/supervisor files outside `upstream/`. That ensures `glob(["upstream/**"])` bundles only runtime assets into the extension zip and `.gitattributes` / `//tools/license` exclusions stay scoped to `upstream/**`.

```text
apps/extensions/atrium/vitruvian-<noun>/
├── BUILD                          # Hand-written (# gazelle:ignore); loads upstream_tracking(...)
├── CHANGELOG.md                   # Maintained by release-please
├── LICENSE                        # First-party VitruvianSoftware MIT license
├── README.md                      # Component README (Overview, Interface, Invariants, Side Effects, Verification)
├── SYNC.md                        # Step-by-step upstream sync runbook (agent + human)
├── THIRD_PARTY_NOTICES.md         # Upstream project attribution & license notice
├── UPSTREAM.md                    # Upstream URL, license, pinned commit, vendored subset, patch index
├── catalog-info.yaml              # Backstage Component (spec.type: application)
├── local-changes.tsv              # Pinned # base commit/tree + every added/modified/deleted path in upstream/
├── release-please-config.json     # release-please package config (extra-files -> vitruvian-tool.json)
├── .release-please-manifest.json  # release-please version state
├── tool_folder.bzl                # Starlark rule assembling built/vitruvian-<noun>/
├── vitruvian-tool.json            # Protocol 2 manifest (release-please 2-space, 1-item-per-line JSON layout)
├── patches/                       # Numbered, env-gated local patches (001-..., 002-...) for auditability
│   └── 001-<topic>.patch
├── scripts/src/                   # Extension-specific tests & release publisher
│   ├── publish_tool/              # Zips built/vitruvian-<noun>/ + .sha256 sidecar and uploads to GitHub Release
│   ├── vitruvian_<noun>_test.rs   # Folder structure/size limits + //packages/vitruvian-sdk:conformance
│   ├── version_test.rs            # Holds vitruvian-tool.json to release-please layout & version lockstep
│   └── minos_test.rs              # macOS-only Mach-O LC_BUILD_VERSION minos <= Atrium LSMinimumSystemVersion
├── src/ (or Sources/)             # Protocol 2 supervisor (Rust vitruvian_tool_kit or Swift VitruvianToolKit)
└── upstream/                      # Vendored runtime-required upstream files ONLY (no tracking metadata!)
    ├── LICENSE                    # Verbatim upstream license (distributed in the tool zip)
    └── ...                        # Minimal runtime subset of upstream
```

### Protocol 2 Supervisor & Bundling (`src/`, `vitruvian-tool.json`, `tool_folder.bzl`)

- **Choose the right SDK kit:**
  - **Rust (`//packages/vitruvian-sdk/kits/rust:vitruvian_tool_kit`):** Great for lightweight supervisors that spawn/manage an external runtime (e.g., `vitruvian-hub` supervising DashHub's Python server).
  - **Swift (`//packages/vitruvian-sdk:VitruvianToolKit`):** Preferred when you need macOS frameworks (`AVAudioEngine`, `CoreAudio`, `CryptoKit`) or live asynchronous `ui/render` / `ui/status` updates via `ToolWaker` and `every(seconds:)` timers (e.g., `vitruvian-github`, `vitruvian-scribe`). Add the extension package to `packages/vitruvian-sdk/consumers/BUILD` if required by visibility.
- **Never block Atrium's 2-second JSON-RPC reply limit:** Provision runtimes, download models, and perform network/audio I/O asynchronously off the request loop. Support a dry-run mode (e.g., outside `Application Support` or via `VITRUVIAN_<NOUN>_DRY_RUN=1`) so `//packages/vitruvian-sdk:conformance` passes hermetically in CI without network access.
- **Env-gate local patches (`patches/`):** Keep every modification to `upstream/` minimal, numbered (`001-...patch`), documented in both `UPSTREAM.md` and `local-changes.tsv`, and env-gated so upstream defaults stay intact when Vitruvian env vars are unset.
- **One upstream repo per `upstream/` directory:** `upstream/` is compared 1:1 against the single repository declared in `upstream_tracking(...)`. Never mix files from a second upstream repository inside `upstream/` — place secondary headers or bindings in first-party `src/` / `Sources/` and attribute them in `THIRD_PARTY_NOTICES.md`.
- **Self-contained bundle (`tool_folder.bzl`):** Assemble `built/vitruvian-<noun>/` containing `vitruvian-tool.json`, `bin/tool` (`0755`), `LICENSE`, `THIRD_PARTY_NOTICES.md`, and `upstream/**`. Stay well within Atrium's hard limits (**< 256 MiB** total size and **< 10,000** items, verified by `vitruvian_<noun>_test`).

---

## 3. Upstream Tracking (`//packages/upstream-track`)

**Never copy-paste upstream-tracking Rust code into an extension.** `CI/dupcheck` flags duplicated blocks across `packages/` and `apps/`. Instead, every upstream-backed extension wires `:track_upstream` and `:upstream_test` with one Starlark macro call from `//packages/upstream-track:defs.bzl`.

### 3.1 `BUILD` Wiring

```starlark
load("//packages/upstream-track:defs.bzl", "upstream_tracking")

upstream_tracking(
    upstream_name = "DashHub",
    upstream_url = "https://github.com/alexistb2904/DashHub",
    upstream_branch = "main",
    # Defaults for Atrium extensions:
    #   name = "track_upstream"
    #   test_name = "upstream_test"
    #   local_subdir = "upstream"
    #   changes = "local-changes.tsv"
    #   sync_doc = "SYNC.md"
    #   strip_mit_header = False  (vendored upstream/ keeps upstream headers verbatim)
    watch_hints = {
        "web/": "Frontend source changed upstream: rebuild `upstream/web/dist/` from the pinned commit.",
        "server/requirements.txt": "Upstream Python dependencies changed: refresh `python/requirements-{arm64,x86_64}.lock`.",
    },
)
```

> **Note for whole-repo copies (like `gods-eye-view`):** Set `local_subdir = ""`, `changes = "upstream/local-changes.tsv"`, `sync_doc = "upstream/SYNC.md"`, and `strip_mit_header = True` (so `//tools/license:add` headers are stripped before comparing blobs and preserved across three-way merges).

### 3.2 `local-changes.tsv` Contract

`local-changes.tsv` lives at the extension root beside `UPSTREAM.md`. All paths are relative to `upstream/` (the `local_subdir`).

```tsv
# How apps/extensions/atrium/vitruvian-<noun>/upstream differs from upstream <owner>/<repo>.
# base	<40-hex-commit-sha>	tree	<40-hex-tree-sha>
# path	change	why
promo/	deleted	109 MB promotional media; excluded from extension bundle
web/	deleted	Frontend source excluded (TS 7 vs monorepo TS 6); rebuilt into web/dist/ during sync
web/dist/	added	Production SPA bundle rebuilt from upstream web/ at the pinned commit
server/paths.py	modified	patches/001-paths-bundle-env.patch: honors BUNDLE env var
server/macos.py	added	patches/004-macos-native-adapters.patch: native macOS adapter
```

**Rules enforced by `:upstream_test` and `track_upstream check`:**
- **Base line:** `# base<TAB><40-hex-commit-sha><TAB>tree<TAB><40-hex-tree-sha>`. Generate it for any upstream commit via:
  ```sh
  bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- print-base <commit-sha>
  ```
  Recording the tree SHA allows `track_upstream` to re-anchor automatically if upstream rewrites history.
- **Columns:** Exactly 3 tab-separated columns: `path`, `change` (`added`, `modified`, or `deleted`), and `why` (non-empty, never `-`).
- **Directory prefixes (trailing `/`):** Allowed on `added` (e.g., `web/dist/`) and `deleted` (e.g., `promo/`, `web/`, `docs/`, `.github/`), **never** on `modified` (every locally modified file must be listed individually so three-way merges remain auditable).
- **Precedence:** Exact file paths override directory prefixes; longer prefixes override shorter prefixes. That lets `web/` (`deleted`) exclude upstream frontend sources while `web/dist/` (`added`) covers the prebuilt bundle.
- **Sync behavior with `deleted` prefixes:** When upstream adds or modifies a file inside a `deleted` directory prefix, `sync` skips writing it into `upstream/`, records it under excluded files in the report, and still evaluates `watch_hints` so rebuild reminders fire (e.g., rebuilding `upstream/web/dist/` when upstream edits `web/src/`).
- **Zero stale rows:** `check` fails if any row matches upstream verbatim or is completely shadowed and covers no actual difference.

### 3.3 `track_upstream` Commands

| Command | Purpose |
|---|---|
| `bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- check-changes` | Validate `local-changes.tsv` syntax offline |
| `bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- check` | Fetch upstream and prove `upstream/` equals `# base` + `local-changes.tsv` |
| `bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- status [--check] [--markdown] [--previous-body FILE]` | Show commits behind + drift; `--markdown` outputs the GitHub issue body |
| `bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- sync [--to REV] [--dry-run] [--report FILE] [--allow-dirty]` | Three-way merge upstream into `upstream/`, update `# base`, emit report |
| `bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- print-base [REV]` | Print `# base<TAB>sha<TAB>tree<TAB>tree` for `REV` (default: upstream head) |

---

## 4. Upstream Watch Workflow & `SYNC.md` Runbook

### 4.1 Daily Watch Workflow (`.github/workflows/vitruvian-<noun>-upstream-watch.yaml`)

Each upstream-backed extension gets a daily read-only GitHub Actions workflow matching `.github/workflows/gods-eye-view-upstream-watch.yaml`. It maintains **one** GitHub issue titled `"Upstream <UpstreamName>: changes to sync"`:

- Opens the issue when `behind + drift > 0`.
- Refreshes the issue body on every run, and posts a comment **only when `new > 0`** (computed by comparing `<!-- behind-shas: ... -->` against `--previous-body`) so watchers are notified once per new upstream landing, not daily.
- Closes the issue automatically when `behind + drift == 0`.
- Pick a distinct cron minute in the `07:xx UTC` window so daily watch jobs do not stampede.

```yaml
name: Vitruvian <Noun> Upstream Watch

on:
  schedule:
    - cron: '53 7 * * *'
  workflow_dispatch:

concurrency:
  group: vitruvian-<noun>-upstream-watch
  cancel-in-progress: false

permissions:
  contents: read
  issues: write

jobs:
  watch:
    runs-on: ubuntu-26.04
    timeout-minutes: 20
    env:
      BUILDBUDDY_API_KEY: ${{ secrets.BUILDBUDDY_API_KEY }}
    steps:
      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1
        with:
          persist-credentials: false

      - name: Set up Bazel
        uses: ./.github/actions/setup-bazel

      - name: List upstream changes to sync
        env:
          GH_TOKEN: ${{ github.token }}
          TITLE: "Upstream <UpstreamName>: changes to sync"
        run: |
          set -euo pipefail
          cache_flags=()
          if [ -n "${BUILDBUDDY_API_KEY}" ]; then
            cache_flags=(--config=remotecache-ci "--remote_header=x-buildbuddy-api-key=${BUILDBUDDY_API_KEY}")
          fi
          existing="$(gh issue list --state open --search "\"${TITLE}\" in:title" --json number --jq '.[0].number // empty')"
          previous="${RUNNER_TEMP}/previous.md"
          : > "${previous}"
          if [ -n "${existing}" ]; then
            gh issue view "${existing}" --json body --jq .body > "${previous}"
          fi
          body="${RUNNER_TEMP}/body.md"
          bazel run "${cache_flags[@]}" //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- \
            --cache "${RUNNER_TEMP}/upstream-cache" status --markdown --previous-body "${previous}" > "${body}"

          marker="$(head -n 1 "${body}")"
          read -r behind drift new < <(sed -E 's/.*behind: ([0-9]+) drift: ([0-9]+) new: ([0-9]+).*/\1 \2 \3/' <<<"${marker}")
          echo "behind=${behind} drift=${drift} new=${new}"

          if [ "$((behind + drift))" -eq 0 ]; then
            if [ -n "${existing}" ]; then
              gh issue close "${existing}" --comment "This copy matches upstream's latest, plus only the listed local changes."
            fi
          elif [ -z "${existing}" ]; then
            gh issue create --title "${TITLE}" --body-file "${body}"
          else
            gh issue edit "${existing}" --body-file "${body}"
            if [ "${new}" -gt 0 ]; then
              gh issue comment "${existing}" --body "${new} new upstream commit(s) to sync. ${GITHUB_SERVER_URL}/${GITHUB_REPOSITORY}/actions/runs/${GITHUB_RUN_ID}"
            fi
          fi
```

### 4.2 `SYNC.md` Runbook Requirements

Every extension's `SYNC.md` must be self-contained so an agent or maintainer can execute a sync in a fresh worktree without guesswork. Include:

1. **Worktree & Bazel-only rules:** Start from `origin/main` with `bazel run //tools/worktree -- <branch>`, commit/push via `//tools/git:{commit,push}`, open PR via `//tools/agent-app -- pr-create`.
2. **Pre-flight status check:** Run `track_upstream -- status`. If `0` commits behind and `0` drift, stop. Fix pre-existing drift in its own commit before syncing.
3. **Run the merge:** `bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- sync --report /tmp/<noun>-sync.md`.
4. **Resolve conflicts & refresh patches:**
   - Resolve any `<<<<<<<` markers preserving both upstream fixes and each row's `why`.
   - Re-verify every merged local change still works, and refresh `patches/*.patch` and `UPSTREAM.md` (pinned commit + date) so the patch archive stays in lockstep with `upstream/`.
   - Drop any local patch and its `local-changes.tsv` row once upstream adopts the fix.
5. **Extension-specific rebuild hooks (matching `watch_hints`):**
   - **Frontend bundles** (e.g., `vitruvian-hub`): when `web/` changes upstream, rebuild `upstream/web/dist/` from the pinned upstream commit tarball (`pnpm install --frozen-lockfile && pnpm build` in a scratch dir outside the monorepo pnpm workspace) and copy `dist/` into `upstream/web/dist/`.
   - **Runtime dependency locks** (e.g., Python `python/requirements-{arm64,x86_64}.lock`, or pinned native library SHA-256 checksums such as `transcribe.cpp` in `vitruvian-scribe`): refresh hashes and verify download/checksum tests pass.
   - **New top-level upstream paths:** decide whether to vendor or exclude in `local-changes.tsv` (never leave unlisted files).
6. **Mandatory verification gate before pushing:**
   - `bazel run //apps/extensions/atrium/vitruvian-<noun>:track_upstream -- check`
   - `bazel test //apps/extensions/atrium/vitruvian-<noun>/...` (unit tests, `:upstream_test`, `:version_test`, conformance test, and `:minos_test` on macOS)
   - `bazel run //tools/license:check` and `bazel run //tools/license:verify`
   - `bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict`
   - `bazel run //:tidy` (verify clean diff)
7. **Commit & PR conventions:** Commit as `feat(vitruvian-<noun>): sync upstream to <short-sha>` summarizing landed upstream commits, conflict resolutions, rebuilds performed, and test results. Use conventional `feat(...)` (not `chore(...)`) so `release-please` cuts a patch release and flows automatically into the Atrium catalog. Drive checks green via `bazel run //tools/watch-pr -- <pr#>`.

### 4.3 Hands-Off Weekly Sync Automation

The legacy Claude Code cloud routine (`claude.ai/code -> Routines`) is deprecated. Together with [God's Eye View](../../apps/web/gods-eye-view/upstream/SYNC.md), [Vitruvian Atrium](../../apps/desktop/vitruvian-atrium/upstream/SYNC.md), and `tinkerglass` (all indexed in the [repo-wide upstream sync registry](./upstream-sync.md)), weekly sync PRs run hands-off on the workstation through a single Antigravity scheduled automation (`Weekly Upstream Projects Sync`, sidecar `weekly-atrium-extensions-sync`) reading [`docs/guides/upstream-sync.md`](./upstream-sync.md) and [`apps/extensions/atrium/SYNC.md`](../../apps/extensions/atrium/SYNC.md) from `origin/main`:

- **One automation covers every extension and app:** Adding a new extension to the registry table in [`apps/extensions/atrium/SYNC.md`](../../apps/extensions/atrium/SYNC.md) (or any upstream-tracked component to [`docs/guides/upstream-sync.md`](./upstream-sync.md)) enrolls it in Monday syncs immediately with zero extra automation setup.
- **Workstation automation contract:**
  1. Never modify or commit inside the main checkout: fetch `origin/main`, create an isolated worktree per component (`bazel run //tools/worktree -- feat/vitruvian-<noun>-sync-<YYYYMMDD>`), and run all edits, builds, and tests there.
  2. Pass `--agent wren` to `//tools/git:commit`, `//tools/git:push`, `//tools/agent-app -- pr-create`, and `pr-enqueue`, then monitor checks and merge queue progression via `bazel run //tools/watch-pr -- <pr#>` and `bazel run //tools/pipeline-status -- <pr#>` (syncs touch zero `.github/workflows/**` paths, so they merge hands-off once green).
  3. Run native macOS (`--config=macos-app`) and Linux Bazel checks directly on the workstation (or monitor remote `xcode-27` CI runners if running from Linux).
  4. Recover disk pressure with `bazel run //tools/bazel-cache:gc -- --execute` and remove finished worktrees via `bazel run //tools/worktree -- --remove <branch> --delete-branch`.

- **Antigravity automation schedule (`weekly-atrium-extensions-sync`):**
  - **Schedule:** Every Monday morning Pacific (`CRON_TZ=America/Los_Angeles 30 7 * * 1`, staggered after the `07:xx UTC` daily watch workflows).
  - **Entrypoint:** Reads `docs/guides/upstream-sync.md` and `apps/extensions/atrium/SYNC.md` from `origin/main` and executes each project's `SYNC.md` sequentially.

---

## 5. Required Test Suite

Every upstream-backed Atrium extension must wire and pass these four test categories in `BUILD`:

| Target | Runs on | What it proves |
|---|---|---|
| Unit tests (`vitruvian_<noun>_unit_test` / `<Noun>ToolCoreTests`) | Linux &/or macOS | Supervisor logic, state machine, env-gated patches, runtime/model resolvers, error fallbacks |
| `vitruvian_<noun>_test` | Linux & macOS | Assembled `:tool-folder` satisfies Atrium size (< 256 MiB) & item count (< 10,000) limits, bundles `upstream/LICENSE`, and passes `//packages/vitruvian-sdk:conformance` in dry-run mode |
| `version_test` | Linux & macOS | `vitruvian-tool.json` matches `release-please` JSON layout (2-space indent, 1 array item per line, trailing newline), valid `X.Y.Z` semver, version matches `.release-please-manifest.json` / `initial-version`, and `release-please-config.json` has `extra-files` updating `$.version` |
| `minos_test` | macOS (`@platforms//os:macos`) | Every Mach-O slice of `bin/tool` has `LC_BUILD_VERSION` minos ≤ Atrium's `LSMinimumSystemVersion` (as `catalog::bump::APP_OLDEST_MACOS`, which `//catalog:catalog_test` holds equal to the app's Info.plist), preventing `catalog-bump` rejections |
| `upstream_test` | Linux & macOS | Generated by `upstream_tracking(...)`; validates `local-changes.tsv` syntax offline |

For macOS extensions, also run the live validator locally before release:

```sh
bazel build --config=macos-app //apps/extensions/atrium/vitruvian-<noun>:tool-folder
bazel run --config=macos-app //packages/vitruvian-sdk:vitruvian-tool -- \
  validate bazel-bin/apps/extensions/atrium/vitruvian-<noun>/built/vitruvian-<noun>
```

---

## 6. Release & Catalog Lifecycle

Extensions ship through the repository's standard release-please → GitHub Release → `catalog-bump` → `catalog-publish` pipeline:

```mermaid
flowchart LR
    A["Conventional commit on main\napps/extensions/atrium/vitruvian-<noun>/**"] --> B["vitruvian-<noun>-release.yaml\n(release-please job)"]
    B --> C["Release PR bumps\n.release-please-manifest.json\nvitruvian-tool.json + CHANGELOG.md"]
    C -->|"merge via queue"| D["Tag vitruvian-<noun>-vX.Y.Z\n& GitHub Release created"]
    D --> E["publish-tool job (macOS)\nbuilds :tool-folder, zips +\n.sha256, uploads to Release"]
    E --> F["check-release job\nverifies zip + sha256"]
    F -->|"workflow_run"| G["catalog-bump.yaml\nupdates catalog/tools.json +\nsite _data/tools.yml"]
    G -->|"catalog-check passes"| H["catalog-publish.yaml\nsigns tools.json (Ed25519)\nto vitruviansoftware.dev"]
```

### Checklist to onboard a new extension into releases & catalog

1. **`release-please-config.json` & `.release-please-manifest.json`:**
   - `"release-type": "simple"`, `"include-component-in-tag": true`, `"include-v-in-tag": true`, `"tag-separator": "-"`.
   - `extra-files` updating `vitruvian-tool.json` at jsonpath `$.version`.
   - Match the `apps/extensions/atrium/vitruvian-hub/release-please-config.json` structure.
2. **`.github/workflows/vitruvian-<noun>-release.yaml`:**
   - Mirror `.github/workflows/vitruvian-hub-release.yaml` (`release-please` with `release_pr_dequeue` / `rearm`, macOS `publish-tool` job running `:publish-tool`, and `check-release` verifying zip + `.sha256`).
3. **`catalog/sources.json` & `.github/workflows/catalog-bump.yaml`:**
   - Add the source entry (`id`, `repo: "VitruvianSoftware/vitruvian-core"`, `tagPrefix: "vitruvian-<noun>-v"`, `asset: "Vitruvian<Noun>-{version}-tool.zip"`, `uploader: "github-actions[bot]"`, `universal`, `releaseWorkflow: "vitruvian-<noun>-release"`).
   - Add `"vitruvian-<noun>-release"` to `workflow_run.workflows` in `.github/workflows/catalog-bump.yaml`.
   - Verify with `bazel test //catalog/...` (`//catalog:release_trigger_test` enforces exact parity between `sources.json` and `catalog-bump.yaml`).
4. **Initial `catalog/tools.json` entry & website sync:**
   - After the first release zip is published, add the entry to `catalog/tools.json`, update `generated` to current UTC (`date -u +%Y-%m-%dT%H:%M:%SZ`), and run:
     ```sh
     bazel run //tools/sync-site-tools:sync
     bazel test //catalog/... //tools/sync-site-tools/...
     ```
   - Subsequent releases are bumped automatically by `catalog-bump.yaml`. See [`catalog/README.md`](../../catalog/README.md) for signing and `needs-human` auto-merge rules.

---

## 7. Repository Invariants & Wiring Checklist

When adding a new upstream-backed Atrium extension, verify **every** invariant below before opening a PR:

- [ ] **MIT License Headers & Upstream Exemption:**
  - All first-party files (`BUILD`, `*.bzl`, `*.rs`, `*.swift`, `*.yaml`) carry the standard 19-line VitruvianSoftware MIT header (`bazel run //tools/license:add`).
  - Add `apps/extensions/atrium/vitruvian-<noun>/upstream/**` as a line in `tools/license/ignore-globs.txt` AND `"apps/extensions/atrium/vitruvian-<noun>/upstream/"` to the exempt prefixes in `tools/license/src/lib.rs` so upstream copyright headers stay verbatim and `//tools/license:check` + `//tools/license:verify` both pass.
- [ ] **Formatter Exemption (`.gitattributes`):**
  - Add `apps/extensions/atrium/vitruvian-<noun>/upstream/** rules-lint-ignored=true` to `.gitattributes` so `//tools/format` / `//:tidy` never reformat vendored upstream code or minified bundles (which would break upstream diffs and patches).
  - Note: `apps/**/vitruvian-tool.json` is already covered globally in `.gitattributes`.
- [ ] **Gazelle Exclusion (root `BUILD` and package `BUILD`):**
  - Add `# gazelle:exclude apps/extensions/atrium/vitruvian-<noun>` to the root `BUILD` file (in alphabetical order beside `vitruvian-github`, `vitruvian-hub`, `vitruvian-tv`), and put `# gazelle:ignore` at the top of the extension's `BUILD` file.
- [ ] **No Duplicated Shared Code (`CI/dupcheck`):**
  - Use `//packages/upstream-track:defs.bzl` for upstream tracking and `//packages/vitruvian-sdk` for Protocol 2. Run `bazel run //tools/dupcheck -- --diff origin/main...HEAD --strict` and confirm zero findings.
- [ ] **Backstage Catalog & Directory Index:**
  - Include `catalog-info.yaml` (`kind: Component`, `spec.type: application`, `owner: platform-team`) and add the extension link to [`apps/extensions/atrium/README.md`](../../apps/extensions/atrium/README.md).
  - Run `bazel run //tools/conformance:check` to verify layout, catalog entries, owners, and package index compliance.
- [ ] **Protected Workflow Paths (`@ipv1337` approval required):**
  - Per [`AGENTS.md`](../../AGENTS.md) (`guard_review.go`), any PR that creates or edits `.github/workflows/**` (such as `vitruvian-<noun>-release.yaml`, `vitruvian-<noun>-upstream-watch.yaml`, or `catalog-bump.yaml`) **cannot merge until `@ipv1337` approves it on GitHub**. Agent approvals do not satisfy this ruleset, and any subsequent push invalidates the approval. Keep workflow changes clean, well-explained in the PR description, and validated with `bazel run //tools/ci:actionlint` before requesting review.
- [ ] **Weekly Sync Registration & Catalog Readiness:**
  - Add the extension to the registry table in [`apps/extensions/atrium/SYNC.md`](../../apps/extensions/atrium/SYNC.md) so the weekly Monday Antigravity sync automation (`weekly-atrium-extensions-sync`) keeps it in sync automatically.
  - An extension is only ready for user testing once its catalog PR has merged, `catalog-publish` has signed `tools.json`, and `https://vitruviansoftware.dev/tools/catalog/tools.json` serves the entry for one-click install inside **Vitruvian Atrium → Settings → Extensions**.
- [ ] **Hygiene Gate (`//:tidy`):**
  - Run `bazel run //:tidy` and verify no unexpected diffs remain before committing via `bazel run //tools/git:commit`.
