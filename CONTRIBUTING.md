# Contributing to vitruvian-core

This is the developer Standard Operating Procedure (SOP) for the `vitruvian-core` monorepo. It is a practical runbook: how to set up your machine, run and test each app, get a change through CI and the merge queue, and ship it.

Two companion docs sit alongside this one and are referenced throughout:

- **Applications & Categories** — the app catalog and the MECE category taxonomy (the shared vocabulary for "app type" used below).
- **Alignment Gaps** — the surfaced inconsistencies (local-dev, promotion ladders, hosting/stack non-uniformity, secrets, IaC reproducibility, testing/observability). Where this SOP says "the standard is X but app Y doesn't do it yet," that doc tracks the gap.

> **How to read this doc.** Anything marked **🎯 Target** is the standard we are aligning to but is **not yet universally adopted** — do not assume an existing app already follows it. Anything stated plainly is the current, enforced reality. When in doubt, the merge queue's required checks (Section 5) are the source of truth for what actually gates a PR.

---

## 1. Prerequisites & toolchain

The build graph is **Bazel** (Bzlmod, via Bazelisk) with Aspect rulesets. Almost everything routes through Bazel, but you still need the underlying toolchains installed for the out-of-band paths (goreleaser, gcloud, direct `pnpm`/`go` work, and editor integration).

| Tool | Version / source | Why you need it |
|------|------------------|-----------------|
| **Bazelisk** (→ Bazel) | Bazel **9.3.2** is pinned by the repo; Bazelisk reads it | The primary build/test/run entrypoint for the whole repo |
| **pnpm** | **10.20.0** (workspace) | JS/TS workspace package management; not used at build time by Bazel but needed for container builds and local `pnpm dev` |
| **Node** | **26.13.1**, pinned in `.nvmrc` (and fed into the Bazel node toolchain) | All TS/JS apps. Use `nvm use` (or a manager that reads `.nvmrc`) |
| **Go** | go.work toolchain (currently **1.26.6**); see note below | `devx`, `homelab`, and all `infrastructure/pulumi/*` programs |
| **gcloud** | latest | Cloud Run deploys (CI does this for you; needed locally only for a per-app GCP dev project) |
| **devx** | `brew tap vitruviansoftware/tap && brew trust vitruviansoftware/tap && brew install vitruviansoftware/tap/devx` | Local-dev orchestrator (Lima VMs / devcontainers / ephemeral DBs / local k3s). See Section 3 |
| **gh** | latest | PRs, merge queue, looking at CI runs |

> **Go version drift is real.** `go.work`/`homelab` are on 1.26.6, `infrastructure/pulumi` on 1.26.6, `devx` on 1.26.6. Nothing enforces a single Go version yet. **🎯 Target:** every `go.mod` pins the `go.work` toolchain version with a CI check on drift. Until then, install the highest (1.26.6) and expect `devx` to lag. See the Alignment Gaps doc.

### One-time setup

```bash
# 1. Clone (use a worktree if you share this checkout across sessions/agents — see Section 4)
git clone <repo-url> vitruvian-core && cd vitruvian-core

# 2. Node toolchain
nvm install            # reads .nvmrc -> 26.13.1
npm install -g pnpm@10.20.0

# 3. Bazelisk — install it AS `bazel` so the `bazel` command honors .bazelversion (-> 9.3.2).
#    MODULE.bazel also declares a bazel_compatibility range, so an out-of-range or
#    non-Bazelisk `bazel` fails fast with a clear message instead of cryptic errors.
bazel version          # -> 9.3.2

# 4. Verify your environment has the right tools + versions (//<app>:doctor checks one app)
bazel run //:doctor

# 5. Smoke-test the build graph (warms the BuildBuddy remote cache)
bazel build //...

# 6. (Optional, for local-dev orchestration) install devx + gh.
#    Homebrew 7 refuses to load anything from a third-party tap until you trust
#    it, so trust ours once, then install by its full name.
brew tap vitruviansoftware/tap
brew trust vitruviansoftware/tap
brew install vitruviansoftware/tap/devx
gh auth login
```

> **devx stuck on an old version?** Homebrew skips untrusted taps in `brew upgrade` and `brew outdated` without saying so. Run `brew trust vitruviansoftware/tap && brew upgrade vitruviansoftware/tap/devx`.

`bazel run //:doctor` checks the core toolchain; `bazel run //<app>:doctor` (e.g. `//apps/suites/vitruvian-tabs:doctor`) checks
that app's exact requirements and fails if anything is missing or the wrong version. Run it first whenever a
build or test behaves unexpectedly — it's faster than diagnosing a cryptic toolchain error.

A root **`.devcontainer/`** exists (Bazel + Kind + gcloud + Pulumi, Codespaces-capable) if you prefer a container-based setup. It is currently **generic and app-agnostic** — there is no per-app devcontainer wiring and no documented hosted-dev path. **🎯 Target / gap:** remote dev (Codespaces / Cloud Workstations) is not a supported standard today; everything is local + CI.

---

## 2. Repo layout

```
vitruvian-core/
├── apps/
│   ├── suites/vitruvian-tabs/            # SaaS, multi-component (API→Cloud Run, extension, web, cli, shared)
│   ├── web/oauth-user-inspector/ # SaaS, single-container web app → Cloud Run
│   ├── cli/vitruvian-devx/       # CLI / developer tool (Go)
│   ├── cli/vitruvian-homelab/    # CLI / infra-ops tool (Go)
│   ├── mcp/slack/                # Agent / MCP service (Node/TS)
│   └── desktop/vitruvian-code/   # Agent / MCP service (Node bot + Swift macOS app)
│
├── tools/                        # Shared build/ops tooling (Bazel rules + run-wrappers)
│   ├── pulumi/                   # //tools/pulumi — bazel-only Pulumi wrapper (identity injection)
│   ├── gitops/                   # //tools/gitops — bazel-only ArgoCD / sealed-secrets wrapper
│   ├── copybara/                 # one-way export config (copy.bara.sky)
│   ├── oci/                      # OCI node/go/py image rules
│   └── ci/, format/, lint/, ...  # affected-targets, formatters, presets
│
├── infrastructure/
│   ├── pulumi/                   # IaC: dev-local, vitruvian-tabs, oauth-user-inspector(+-deploy-identity),
│   │                             #      lab-gmail, repo_config; root = copybara sync-auth
│   └── gcp-identities.tsv        # per-Pulumi-project GCP account/project map
│
├── gitops/                       # ArgoCD app-of-apps for the dev-local k3s cluster
│   └── argocd/{projects,platform,applications,root-applications.yaml}
│
├── docs/                         # infra, concepts, guides, operations, engineering + cross-cutting
│                                 #   (per-app docs live in each app dir, e.g. apps/suites/vitruvian-tabs/docs/)
├── .github/workflows/            # CI/CD (ci.yaml, per-app deploy, copybara, charts-publish, ...)
├── .nvmrc / BUILD / MODULE.bazel # repo-root pins and the //:tidy target
└── AGENTS.md / README.md
```

For the full per-app catalog and the category definitions (SaaS web service, CLI / developer tool, Agent / MCP service, IaC / platform definition, etc.), see the **Applications & Categories** doc — the per-app commands below are organized by those same categories.

---

## 3. Local development

Each app type has its own inner loop. The table below is the practical per-type recipe; the same information — plus backing services, `devx.yaml` status, and local secrets — is collected per app on one page in **[docs/guides/local-development.md](docs/guides/local-development.md)**. Where an app's own README contradicts this, trust this SOP (several READMEs are stale; see the gap notes).

### 3.1 Inner loop by app type

| App type | Apps | Run / iterate | Test |
|----------|------|---------------|------|
| **Bazel monorepo (multi-component SaaS)** | `vitruvian-tabs` | `bazel run //apps/suites/vitruvian-tabs/cli:vitruvian-tabs`; load extension from `bazel-bin/apps/suites/vitruvian-tabs/extension/dist`; backing Postgres/Redis come up as Bazel-managed hermetic test services | `bazel test //apps/suites/vitruvian-tabs/...` |
| **Containerized SaaS web app** | `oauth-user-inspector` | `pnpm dev` (concurrently Vite + nodemon/tsc backend on `:8080) | `bazel test //apps/web/oauth-user-inspector/...` (jest server suite) |
| **Go CLI** | `devx` | `bazel run //apps/cli/vitruvian-devx:devx -- <args>` (developer build of record); release builds via goreleaser only | `bazel test //apps/cli/vitruvian-devx/...` |
| **Go CLI (infra/ops)** | `homelab` | `bazel run //apps/cli/vitruvian-homelab:homelab -- <args>` | `bazel test //apps/cli/vitruvian-homelab/...` |
| **Agent / MCP (Rust)** | `vitruvian-slack-mcp` | `bazel run //apps/mcp/vitruvian-slack-mcp:vitruvian-slack-mcp` (the MCP host injects the Slack tokens as env) | `bazel test //apps/mcp/vitruvian-slack-mcp/...` |
| **Agent / MCP + macOS** | `vitruvian-code` | `pnpm start` / `pnpm dev` for the bot; `bazel build --config=macos-app //apps/desktop/vitruvian-code/macos:VitruvianCode` for the menu-bar app | — (no tests yet) |

> **Known divergences you will hit (all tracked in the Alignment Gaps doc):**
> - **`vitruvian-tabs`'s docs were pre-monorepo and have been corrected.** They now live at [`apps/suites/vitruvian-tabs/docs/`](apps/suites/vitruvian-tabs/docs/index.md) (relocated so they mirror with the app), and the `getting-started/*` and `reference/infrastructure.md` pages have been rewritten to the real Bazel+pnpm+Pulumi flow (Node 22, no `docker-compose.yml`, no Terraform, no `BlueCentre` clone). If you hit any lingering `npm`/`docker-compose`/Terraform references in older vitruvian-tabs prose (e.g. deep in `apps/suites/vitruvian-tabs/CONTRIBUTING.md`), this SOP and the root README win.
> - **`oauth-user-inspector` README deploy path is dead.** `npm run deploy` / `scripts/deploy.sh` invoke a retired Cloud Build flow (`gcloud builds submit --config cloudbuild.yaml`) and **no `cloudbuild.yaml` exists**. Deploy is CI-only (Section 8). Ignore that section of the README.
> - **`vitruvian-code` is documented with bare `npm`** even though it is a member of `pnpm-workspace.yaml`. Prefer `pnpm` to keep the single lockfile honest.
> - **Two Go task runners exist out-of-band:** `devx` carries a `magefile.go`, `homelab` carries `.mise.toml`. **🎯 Target:** Bazel is the developer build of record for both; the Mage/mise runners are legacy and being retired (goreleaser stays for mirror releases only). Use the `bazel run` commands above.

### 3.2 Using devx / a local k8s cluster

`devx` is the intended local-dev orchestrator: `devx vm init`, `devx up` (brings up the databases declared in `devx.yaml` and runs your services in dependency order), `devx shell`, and `devx scaffold {go-api,node-api,next-app,go-cli,python-api}` to stamp a new app skeleton.

> **Careful — `devx up` does *not* do `.env` injection.** A `host` service gets only its own `env:` map plus `PORT`; it does not read or write a `.env` file. The app loads its own `.env` (e.g. `apps/suites/vitruvian-tabs/api` via `dotenv`, which does not override what devx already set). `.env`/vault injection happens in `devx shell`, `devx db seed`, and `devx test` — not `devx up`.

**Dogfooding status.** `apps/suites/vitruvian-tabs/api` and `apps/web/oauth-user-inspector` now ship a committed `devx.yaml` ([vitruvian-tabs/api](apps/suites/vitruvian-tabs/api/devx.yaml) declares Postgres + Redis and gates the API on both; [oauth-user-inspector](apps/web/oauth-user-inspector/devx.yaml) declares its backend + Vite frontend and deliberately declares **no** database — it has none). The remaining four apps have no backing services, so the plain `bazel run`/`pnpm` loops in 3.1 remain the whole story. Validate any `devx.yaml` change with `devx map` from that file's directory — the parser ignores unknown keys silently.

For a **local k8s** cluster, `devx` provisions zero/multi-node K3s; the `.devcontainer/` also ships a `kind-config.yaml`. Note: the **dev-local k3s homelab hosts platform infra only** (Zitadel, observability, CNPG, MinIO, etc.) reconciled by ArgoCD — first-party apps are **not** deployed there (the one wired path, `gitops/argocd/applications/vitruvian-tabs.yaml.disabled`, is disabled). See Section 9.

### 3.3 Per-app GCP dev project

The two Cloud Run apps each have a per-app GCP **dev** project for runtime secrets/integration:

- `vitruvian-tabs` → `prj-d-bu2-oss-floating-c3d1` (GitHub Environment `tabula-development`)
- `oauth-user-inspector` → `prj-d-bu1-oss-floating-648a` (GitHub Environment `oauth-user-inspector-development`)

There is **no documented local-vs-dev-project split** yet — that's a known local-dev gap. Runtime secrets live in that project's GCP Secret Manager and are read at runtime (never checked out locally); see Section 7.

### 3.4 Local secret files you need (all gitignored)

| App | File | Source |
|-----|------|--------|
| `vitruvian-tabs` (API) | `apps/suites/vitruvian-tabs/api/.env` | copy `apps/suites/vitruvian-tabs/api/.env.example`; keys: `DATABASE_URL`, `JWT_SECRET`, `WORKOS_*`, `UPSTASH_REDIS_URL` |
| `vitruvian-code` | `apps/desktop/vitruvian-code/.env` | copy `apps/desktop/vitruvian-code/.env.example`; keys: `TELEGRAM_BOT_TOKEN`, `ALLOWED_USER_IDS`, `GEMINI_*` |
| `devx` | `.env` / `.env.keys` | managed via `devx config secrets`; keys: `CF_TUNNEL_TOKEN`, `DEV_HOSTNAME` |
| Pulumi stacks | `infrastructure/pulumi/<project>/Pulumi.<stack>.yaml` | gitignored; non-secret config is committed, secrets are not (Section 7) |

> **Gap:** `oauth-user-inspector`, `vitruvian-slack-mcp`, and `homelab` ship **no `.env.example`**, so "how do I supply secrets to run this locally" is partly tribal knowledge. **🎯 Target:** every app that reads env/secret config commits a placeholder `.env.example`. See the Alignment Gaps doc.

---

## 4. Branching, commits, PRs, the merge queue

The default branch is **`main`**.

1. **Branch first — never commit on `main`, and branch work happens in a worktree.** `bazel run //tools/worktree -- <branch>` creates an isolated worktree with its own Bazel server. This is **enforced, not convention** (#502): `bazel build/run/test` from the *primary* checkout on a non-`main` HEAD fails via the workspace-status guard (`tools/githooks/check-config.sh`) with recovery instructions. `VITRUVIAN_ALLOW_PRIMARY_BRANCH=1` is the break-glass override; CI and linked worktrees are exempt.
2. **Conventional Commits.** Use `feat:`, `fix:`, `docs:`, `chore:`, scoped where helpful (`fix(gitops): …`). This feeds `release-please`. A `feat` or `fix` releases **every** product whose folder the pull request changes, so the scope must name the product it releases (`feat(vitruvian-sdk): …`). The required `release-scope` check fails a pull request that would release a product it does not name; one that truly changes two says so with a `Releases: a, b` line in its description ([`.github/workflows/README.md`](.github/workflows/README.md)).
3. **Co-Authored-By trailer.** End commit messages authored with an assistant with the appropriate `Co-Authored-By:` trailer (documented in `apps/cli/vitruvian-devx/CONTRIBUTING.md`, the de-facto template).
4. **Finish branches with a PR.** When a branch is done, **push and open a GitHub PR** (`gh pr create`) for review + CI. **Never merge locally.**
5. **The merge queue is the single enforcement authority.** Branch protection, required reviews, and the merge queue are codified as IaC in `infrastructure/pulumi/platform/repo_config` (merge queue on; `requireStatusChecks` intentionally `false` because the queue runs them). A PR merges by **entering the queue**, which runs the full required-check set against the rebased result.

PR bodies should be self-contained (what changed, why, how verified). Auto-delete of merged head branches is also managed by `repo_config`.

### 4.1 `main` is squash-only — so your branch's commit SHAs never reach it

The merge queue **squashes**. `repo_config` pins `AllowedMergeMethods: ["squash"]`, so
merging rewrites your branch's commits into **one new commit with a new SHA**, parented
on `main`. Your original SHAs are not ancestors of `main` and never will be.

**This is working as intended, not a problem to fix.** A linear, one-commit-per-change
history is the point. (Rebase-merge would not preserve the SHAs either; only a true merge
commit does, which is exactly the history the squash-only rule exists to avoid.)

The trap is that the obvious way to check "did my work land?" silently gives the **wrong
answer**:

```bash
# ❌ WRONG — reports every merged PR as missing from main.
git merge-base --is-ancestor <your-branch-sha> origin/main
```

That is a **false negative on the dangerous side**: it says "not merged" about work that
*is* merged, which can talk you (or an agent) into re-doing landed work — or into thinking
you are about to delete unmerged work when the branch is safe to delete. It bit exactly
that way on #1200/#1204/#1205.

**A branch SHA is not a durable identity across a squash. The PR number is.** Use:

```bash
bazel run //tools/landed -- 1205                 # a PR number
bazel run //tools/landed -- claude/my-branch     # a branch (even if auto-deleted)
bazel run //tools/landed -- da6612ad             # a local commit
```

It resolves whatever you give it to the PR, asks GitHub for the **squashed** commit, and
verifies *that* against your `origin/main` — so a stale fetch or a different base branch
still reports honestly instead of trusting GitHub's "MERGED" badge.

Without Bazel to hand, either of these also works, because GitHub appends `(#N)` to every
squash title:

```bash
git log --grep "(#1205)" origin/main
gh pr view 1205 --json state,mergeCommit    # then --is-ancestor that oid
```

For infrastructure changes, prefer verifying the **content or live effect** over any SHA
at all (`git show origin/main:<path> | grep …`, or query the live API). A green apply log
is not proof the change took effect — see `docs/engineering/deployment-strategy.md`.

**The whole loop at a glance:**

```mermaid
flowchart LR
    A["bazel run //tools/worktree -- my-branch"] --> B["code + test in the worktree"]
    B --> C["bazel run //:tidy"]
    C --> D["bazel test //myapp/..."]
    D --> E["git push + gh pr create"]
    E --> F{"PR checks: affected targets only"}
    F -->|red| B
    F -->|green| G["merge queue: affected checks on the rebased result"]
    G --> H["main"]
    H --> I["postsubmit verify + deploy gates + nightly full-sweep backstop"]
```

---

## 5. Build & test

**Bazel is the first-class entrypoint.** `pnpm`/`go` are fallbacks for editor flows and container builds.

```bash
# Build / test everything (the full sweep — what the NIGHTLY backstop runs;
# PR / merge-queue / postsubmit lanes all run AFFECTED targets only)
bazel build //...
bazel test  //...

# Scope to one app
bazel test //apps/suites/vitruvian-tabs/...
bazel test //apps/cli/vitruvian-devx/...

# Format + BUILD hygiene — run this before every PR. It is a REQUIRED check.
bazel run //:tidy        # gazelle + buildifier + prettier/gofmt
```

`bazel run //:tidy` is the **single formatting/BUILD-hygiene entrypoint** — it regenerates BUILD files (gazelle), formats Starlark (buildifier), and runs the per-language formatters. The `tidy-check` CI job re-runs it and **fails the PR if the tree isn't clean**.

> **Frontends are NOT bazel-built — this is a deliberate, load-bearing convention.** Bazel runs only the `jest_test` for frontends/containerized web apps; the production artifact comes from a **Dockerfile** (`apps/web/oauth-user-inspector`) or a **Bazel `oci` image** (`apps/suites/vitruvian-tabs/api`). Don't add a Bazel production build for a Vite/Next/webpack frontend.

### Fallback / direct commands

```bash
pnpm install               # workspace install (root)
pnpm --filter <pkg> dev    # run one TS app's dev loop
go test ./...              # inside apps/cli/vitruvian-devx/ or apps/cli/vitruvian-homelab/ (gazelle keeps go_test in the Bazel sweep)
```

### How CI decides what to run

**Every lane is graph-selective.** PRs, the merge queue, and postsubmit all build/test only the **affected targets** (`//tools/ci:affected_targets` via target-determinator). The whole-graph correctness backstop is the **nightly full sweep** (`periodic-full-sweep.yaml`, 06:00 UTC — files a P0 issue on red, and `culprit-finder.yaml` can bisect the range to the first bad commit). Every optimization **fails safe**: a global-impact file (`MODULE.bazel`, `.bazelrc`, `tools/**`, root `BUILD`) or *any* uncertainty inside the selection script forces the full `//...` sweep. Remote cache/RBE is **BuildBuddy** (`--config=remote` for CI builds; fork PRs degrade to local).

```mermaid
flowchart TD
    E["CI event"] --> PR["pull_request"]
    E --> MG["merge_group"]
    E --> PU["push to main"]
    E --> CR["schedule"]
    PR --> G1{"docs/gitops/md-only diff?"}
    G1 -->|yes| S1["skip heavy work, report green fast"]
    G1 -->|no| G2{"global-impact file changed? MODULE.bazel / .bazelrc / tools/ / root BUILD"}
    MG --> G2
    PU --> G2
    G2 -->|yes| FS["full bazel build + test //..."]
    G2 -->|no| TD["target-determinator: build + test AFFECTED targets only"]
    TD -->|any error or uncertainty| FS
    CR --> N["06:00 UTC nightly: full //... sweep backstop"]
    CR --> Q["06:30 UTC nightly: quarantined e2e specs only"]
    N -->|red| I["P0 issue filed, culprit-finder bisects to the first bad commit"]
```

### The required checks (merge-queue gate set)

The authoritative list lives in `infrastructure/pulumi/platform/repo_config/main.go` (`mergeQueueRequiredChecks`), and `//tools/conformance:check` asserts every name is produced by a job that reports on `merge_group` — so this table can't silently drift from reality without CI failing.

| Check | Workflow | What it gates |
|-------|----------|---------------|
| **build-test** | `ci.yaml` | `bazel test`, affected targets on every lane (full `//...` on global-impact/fallback) |
| **build-macos** | `ci.yaml` | macOS build incl. the `vitruvian-code` app (`--config=macos-app`), step-gated on macOS-relevant paths |
| **license-check** | `ci.yaml` | whole-repo header presence (`//tools/license:check`) **and** MIT+holder content (`:verify`) |
| **go-lint (devx\|homelab)** | `ci.yaml` | golangci-lint per Go module, step-gated on that module's paths |
| **go-test (devx\|homelab)** | `ci.yaml` | `go test -race` per Go module (Bazel doesn't run `-race`), step-gated likewise |
| **validate-butane** | `ci.yaml` | devx's Fedora CoreOS template renders to valid Ignition, step-gated on the template |
| **tidy-check** | `tidy-check.yaml` | `bazel run //:tidy` produced no diff |
| **conformance-check** | `ci.yaml` (steps of `build-test`) | `//tools/conformance:check` — version pins, JS catalog, merge-queue check names, app visibility firewall, app metadata ↔ CODEOWNERS, CODEOWNERS ↔ what the per-directory `OWNERS` files compile to, the nightly-sweep pairing, and the zitadel import guard |
| **gitops-validate** | `ci.yaml` | `gitops/**` renders + passes kubeconform *before* ArgoCD reconciles it live |
| **actionlint** | `ci.yaml` | the whole hand-tuned workflow tree is linted (workflow syntax, expressions, shellcheck on `run:` blocks) |
| *(dependabot PRs)* **reconcile** | `dependabot-bazel-reconcile.yaml` | Bazel lockfile/dep reconciliation |

> Required checks stay green-fast on unrelated PRs by design, and never with a workflow-level `paths:` filter (that once wedged the whole repo, and conformance now forbids it for required checks). In `ci.yaml`, the `changes` job decides on a PR which checks the diff can affect, and the others skip at the job level, which GitHub reports as passing; `license-check`, `lint-naming`, `gitops-validate`, `migration-safety`, `actionlint` and `osv-scan` work this way. The other required checks always run and skip only the *work inside*. The merge queue runs all of them in full.

> **Version policy.** The repo runs **one canonical version per tool** (`.bazelversion`, `go.work`, `.nvmrc`, root `packageManager`) and stays on the latest it has adopted. Every `go.mod`, Dockerfile `FROM node:`, and app `packageManager` must match canonical. To hold one back **temporarily**, add a justified row to [`tools/conformance/version-pins.tsv`](tools/conformance/version-pins.tsv) (`file`, `tool`, `pinned_value`, `review_by`, `owner`, `reason`) and delete it once the constraint clears — `conformance-check` fails on undeclared drift, on a pin whose file has caught up to canonical, and on a pin past its `review_by`.

---

## 6. Standards: license headers, formatting, governance

### License headers (addlicense)

The whole-repo `license-check` job runs:

```
addlicense -check -c "VitruvianSoftware" -l mit \
  -ignore "**/BUILD" -ignore "**/BUILD.bazel" -ignore "**/docs/**" \
  -ignore "**/internal/scaffold/templates/**" \
  -ignore "pnpm-lock.yaml" -ignore "**/package-lock.json" -ignore "**/Cargo.lock" -ignore "MODULE.bazel.lock" \
  -ignore "**/Pulumi.*.yaml" -ignore "**/prisma/migrations/**" ...
```

- **Covered file types:** source files addlicense recognizes — `.ts/.tsx/.js/.cjs`, `.go`, `.yaml`, `.sh`, `Dockerfile`, `.css`, **HTML**, etc.
- **Not covered:** `json`, `md`, lockfiles, `_helpers.tpl`, generated/scaffold trees (`docs/**`, `internal/scaffold/templates/**`, `dev-local/{crds,values,dashboards}/**`, prisma migrations, `Pulumi.*.yaml`).
- **The HTML gotcha:** addlicense inserts an **HTML comment** (`<!-- ... -->`) header into `.html`/`.css`-style files. If a header looks "missing," check that it wasn't stripped by a formatter or templating step — addlicense will re-add it; run `addlicense` without `-check` (or `bazel run //:tidy` adjacent flows) to fix locally.

> **`-check` only verifies a header is *present*.** The content gate, `bazel run //tools/license:verify` (`tools/license/src/lib.rs`), checks what it says: every first-party app's `LICENSE` must be MIT naming VitruvianSoftware, and a header that is present must be complete. That means the full MIT text after `Copyright (c) <year> VitruvianSoftware`, every sentence present and in order, or that line plus `SPDX-License-Identifier: MIT`. A header cut short fails and names the missing words. It reads the file types addlicense writes headers into that this repo uses (`PATHSPECS`); vendored and upstream trees are exempt in `EXEMPT_PREFIXES`. CI's `license-check` job runs both. New code must use the MIT/VitruvianSoftware header; do not copy headers from vendored or upstream trees.

### Governance files

Each first-party app should carry the governance quartet: **`LICENSE`, `CONTRIBUTING.md`, `CLA.md`, `CODE_OF_CONDUCT.md`**. `oauth-user-inspector` and `devx` are the aligned references. **🎯 Target:** generate all four from one template and add a canonical root governance set that per-app files link to (today `vitruvian-tabs` lacks a standalone `CODE_OF_CONDUCT.md`/`CLA.md`; `homelab` and `vitruvian-code` lack `CODE_OF_CONDUCT.md`).

---

## 7. Secrets handling

The model is recently formalized and is **the authoritative target**. The invariant:

> **Secrets are NEVER committed to git — not even Pulumi `secure:`-encrypted.**

Three storage tiers, each with a clear owner:

1. **k8s platform secrets → sealed-secrets, committed to git.** `gitops/argocd/platform/sealed-secrets-manifests/*.sealedsecret.yaml` (cloudflare, cloudflared, zitadel masterkey/db, minio-root, grafana, cnpg, tempo). ArgoCD decrypts in-cluster. Re-seal/rotate via the `//tools/gitops` targets (`tools/gitops/sealed_secrets_keys.sh`). The **zitadel masterkey loss = total data loss** — back it up.
2. **Cloud Run app *runtime* secrets → per-app GCP Secret Manager.** Created (empty) by the app's Pulumi program, granted to the runtime SA, read directly at runtime (`secretKeyRef` for `vitruvian-tabs`; `accessSecretVersion` for `oauth-user-inspector`). **They never transit CI.**
3. **Pulumi-stack secrets → never in git; injected in CI as env, with a gitignored config-file fallback locally.** The canonical implementation is the `internal/secrets` package inside `infrastructure/pulumi/platform/repo_config` — `secrets.EnvOrConfig(cfg, "ENV_NAME", "configKey")` (and `EnvOrConfigOptional` for a secret that may be absent): read `os.Getenv(...)` in CI, fall back to `cfg.RequireSecret(...)` locally so the same code runs both places. `Pulumi.<stack>.yaml` is gitignored; **non-secret** identifiers (project id, region, SA emails, WIF provider) are committed as config-as-code.

**Local vs CI:**

- **Local:** uncommitted/gitignored files — `Pulumi.<stack>.yaml`, `~/.kube/<cluster>.yaml`, per-app GCP dev creds, the `.env` files in Section 3.4.
- **CI:** the *same* secrets are replicated into **GitHub pipeline secrets** and injected as env at run time. Scope is via **per-app GitHub Environments** (the "vitruvian-tabs model": `tabula-development`, `oauth-user-inspector-development`); shared-infra creds stay repo-level. The only repo-level GitHub secret on the deploy path is `PULUMI_ACCESS_TOKEN` (+ `BUILDBUDDY_API_KEY` for `vitruvian-tabs`'s Bazel build).

> **Former live violation (resolved in code):** `infrastructure/pulumi/platform/repo_config/Pulumi.dev.yaml` used to commit a `secure:`-encrypted BuildBuddy key read via `cfg.RequireSecret` with no env fallback. The blob is removed and `repo_config` now routes through the shared `secrets.EnvOrConfigOptional` helper (issue #456). The remaining step is the operator key rotation — `bazel run //tools/rotate-buildbuddy-key`. See the Alignment Gaps doc.

When you add a secret to any new Pulumi stack, **follow the `internal/secrets` pattern in `repo_config` (`EnvOrConfig` / `EnvOrConfigOptional`)** — do not invent a per-stack mechanism, and never paste a `secure:` blob into a committed file.

---

## 8. CI/CD & deploy

Deploy mechanics are determined by **app type** (see the Applications & Categories doc). The mapping is conventional today; **🎯 Target** is to codify it as an explicit type→target matrix.

| App type | Target | Mechanism |
|----------|--------|-----------|
| **SaaS web service** (`vitruvian-tabs`, `oauth-user-inspector`) | **GCP Cloud Run** | image → Artifact Registry → **Pulumi `cloudrunv2`**, deployed by GitHub Actions via **keyless WIF**, keyed on a per-app **GitHub Environment** |
| **CLI / developer tool** (`devx`, `homelab`) | Standalone-repo **GitHub Releases + Homebrew tap** | `goreleaser` + `release-please` from the mirror (**released, not deployed**) |
| **Agent / MCP** (`vitruvian-slack-mcp`, `vitruvian-code`) | container image (`vitruvian-slack-mcp`) / DMG (`vitruvian-code`) | `release-please`; `vitruvian-slack-mcp` publishes its image from `main`; *DMG publishing CI is a gap — see below* |
| **Self-hosted platform** (`gitops/`) | dev-local **k3s** | **ArgoCD app-of-apps**, reconciled from git only (Section 9) |

### Cloud Run deploy (the two SaaS apps)

**When does a deploy fire?** On push to `main`, a **graph gate** (`//tools/ci:deploy_affected`) decides: it deploys iff the app's *deployable Bazel targets* are affected by the diff, or a non-graph input changed (the app's Pulumi program, the workflow files) — and it **fails open** (any uncertainty deploys; blue-green re-deploys are idempotent). No directory path-glob triggers: a shared-library change outside the app's dir correctly redeploys it; a docs-only change inside it correctly doesn't.

**How does it deploy?** Through the **reusable pipeline** `.github/workflows/_deploy-cloud-run.yaml` — extracted from vitruvian-tabs's production flow, parameterized per app via a thin caller. Deploy-time inputs (`imageTag`/`promote`/`stableRevision`) pass as **per-invocation env vars** (`TABULA_*`), never `pulumi config set` — so a local run interleaving with CI can't clobber a rollout mid-flight.

```mermaid
flowchart TD
    P["push to main"] --> GATE{"deploy gate: //tools/ci:deploy_affected"}
    GATE -->|"deploy targets affected in the Bazel graph, or pulumi program / workflow file changed, or ANY uncertainty (fail-open)"| RW["reusable _deploy-cloud-run.yaml"]
    GATE -->|confidently unaffected| SKIP["skip deploy"]
    WD["workflow_dispatch promotion: nonproduction / production"] --> RW
    RW --> B1["bazel oci image push, tagged with the commit SHA"]
    B1 --> M["prisma migrate deploy (optional, before traffic shifts)"]
    M --> C0["pulumi up: new revision at 0% traffic behind a candidate tag"]
    C0 --> SM{"smoke the candidate URL /health"}
    SM -->|pass| PRO["pulumi up: shift 100% traffic"]
    SM -->|fail| STOP["live revision keeps serving: nothing to roll back"]
```

- **Every app is delivered by its own GENERATED workflow, `.github/workflows/delivery-<app>.yaml`** (delivery-orchestrator Phase 2, `docs/superpowers/specs/2026-08-19-delivery-orchestrator-design.md`), named by each unit's `delivery(app = ...)`. Apps never share a queue: a run waiting on one app's Environment approval holds back only that app. In each, one `orchestrate` job decides which of that app's units a push affects, from the `delivery()` declarations in the Bazel graph, and per-unit job chains deploy `…-development` on an affected push and `…-nonproduction`/`…-production` on a published `tabula-api-v*` / `tabula-web-v*` / `oauth-user-inspector-v*` release, each rung behind its dev-soak interlock and its GitHub Environment. Edit the `delivery()` block next to the code, never the workflow: `bazel run //tools/ci:gen` regenerates it and tidy-check fails on drift.
- **There are no hand-written per-app deploy workflows** (delivery-orchestrator Phase 3): the eight that existed, and the reusable gate they shared, were deleted once the generated lane had run a full release cycle — see git history for what they looked like. Break-glass is the app's `delivery-<app>.yaml` `workflow_dispatch` (a `unit` + an `environment`) or the unit's `bazel run` target. The extension bundle still shares vitruvian-tabs's gate universe via `graph_targets` on the vitruvian-tabs units, so the bundle and the API re-stamp together (the update-banner coupling).
- **Advisory Pulumi previews:** PRs touching `apps/suites/vitruvian-tabs/infra/app and oauth-user-inspector,pkg}` get a `pulumi preview --diff` posted as a sticky PR comment (`pulumi-preview.yaml`). Image/traffic lines are expected noise (deploy-time inputs are absent at preview); **the signal is creates/deletes/REPLACES**.
- **App metadata:** each app's `catalog-info.yaml` records its owner team, deploy/release workflow, targets, and environments — conformance enforces it exists and its owner matches CODEOWNERS.

> **Remaining gap:** the promotion ladder beyond `development` needs committed `Pulumi.<env>.yaml` stacks (none exist for `nonproduction`/`production` yet) — tracked with the staging-environment work in issue #497. oauth's Dockerfile→`rules_oci` migration is the other alignment gap (Alignment Gaps doc).

### Deploy identity (WIF)

Deploy auth is **keyless** Workload Identity Federation per GCP project, **codified as a Pulumi bootstrap**. The reference is `apps/web/oauth-user-inspector/infra/identity` (repo-scoped WIF pool/provider + least-privilege deploy SA + runtime SA). **`vitruvian-tabs`'s WIF predates this and is click-ops** — a known gap; **🎯 Target** is a `tabula-deploy-identity` Pulumi project mirroring the reference.

### Releases

- **`apps-release.yaml`** runs per-app `release-please` for the four released apps (`devx`, `homelab`, `vitruvian-slack-mcp`, `vitruvian-code`) — version bumps in the app's manifest drive the release, so releases stay **manifest-driven by design** (not path- or graph-gated like deploys). The monorepo is the **single release authority**; mirrors self-tag off the exported manifest.
- The generated `charts-publish` job (`tools/charts/publish.sh`, break-glass `bazel run //tools/charts:publish`) publishes **OCI Helm charts to GHCR**, scoped to the chart whose directory changed in the push (fail-open to all on manual dispatch); container images stay in **GCP Artifact Registry**.

---

## 9. Infra & IaC ops

**All infra ops are bazel-only.** Never run ad-hoc `kubectl`/`pulumi`/`helm`.

```bash
# Pulumi (identity injected automatically from gcp-identities.tsv — never rely on ambient gcloud)
bazel run //tools/pulumi:<target> -- <pulumi args>

# GitOps / ArgoCD / sealed-secrets
bazel run //tools/gitops:<target> -- <args>
```

- **GCP identity** is pinned per Pulumi project in `infrastructure/gcp-identities.tsv`; the `//tools/pulumi` wrapper injects `GOOGLE_OAUTH_ACCESS_TOKEN` for the right account via `//tools/pulumi:resolve-identity`. Do not depend on whatever `gcloud` happens to be logged in.
- **GitOps closed-loop is mandatory.** The dev-local cluster reconciles **entirely** from git via the ArgoCD app-of-apps (`gitops/argocd/root-applications.yaml` → `projects`/`platform`/`applications`). **Out-of-band cluster changes** (manual `kubectl` writes, click-ops, manual AppSet applies) require **explicit per-instance approval** — the fix is always to the git source, not the live cluster. Removing an AppSet **orphans** (does not prune) its resources.
- Editing platform/AppSet inline Helm values: platform AppSets use `goTemplate: true`, so literal `{{ }}` in inline values breaks rendering — wrap such blocks in a raw-string passthrough and simulate-render before merge.

---

## 10. Code sharing / Copybara

Five of the six first-party apps (`devx`, `homelab`, `vitruvian-slack-mcp`, `vitruvian-code`, `oauth-user-inspector`) are **one-way Copybara-mirrored** to a standalone repo in the `VitruvianSoftware` org. `vitruvian-tabs` is currently **not** mirrored.

- **Edit in the monorepo. Never edit the standalone mirror** for first-party work — Copybara exports one-way (monorepo → mirror). Config lives in `tools/copybara/copy.bara.sky`; per-component export workflows are `.github/workflows/copybara-export-<app>.yaml` (plus the shared `_copybara-export.yaml`).
- A cron **import** workflow (`copybara-import-pr.yaml`) opens monorepo PRs and re-runs `//:tidy`.
- **Seeding a brand-new empty mirror** needs `copybara ... --init-history` (first export only).
- Sync-auth (standalone deploy keys + GitHub App dispatch creds) is managed by `infrastructure/pulumi/platform/repo_config` (`internal/copybara_sync/sync.go`) and is CI-automated.

---

## 11. Where to get help / where docs live

- **[`docs/README.md`](docs/README.md)** — **the documentation hub**: role-based quick starts ([app developer](docs/getting-started/app-developer.md), [platform engineer](docs/getting-started/platform-engineer.md), [operator](docs/getting-started/operator.md), [repo admin](docs/getting-started/repo-admin.md)), the [SDLC walkthrough](docs/concepts/sdlc.md), and the [Bazel targets catalog](docs/reference/bazel-targets.md).
- **`docs/` areas** — [`docs/infrastructure/`](docs/infrastructure/index.md) (the Pulumi/k8s estate), [`docs/operations/`](docs/operations/README.md) (runbooks: sealed-secrets, key rotation, break-glass deploy; incident postmortems), [`docs/admin/`](docs/admin/README.md) (Copybara sync), [`docs/guides/`](docs/guides/) (build-cache, remote-build, app onboarding). Per-app docs live in each app's own directory (e.g. [`apps/suites/vitruvian-tabs/docs/`](apps/suites/vitruvian-tabs/docs/index.md)). Historical plans/designs live in [`docs/archive/`](docs/archive/README.md) and [`docs/superpowers/`](docs/superpowers/README.md).
- **Companion docs (this orientation layer):**
  - **Applications & Categories** — what each app is and its category (the shared vocabulary).
  - **Alignment Gaps** — every "🎯 Target / not yet adopted" item above, tracked with severity and recommendation.
- **Per-app:** each app's `README.md` / `CONTRIBUTING.md` / `AGENTS.md`; `apps/cli/vitruvian-devx/docs/`, `apps/desktop/vitruvian-code/docs/`, `apps/cli/vitruvian-devx/FEATURES.md`/`IDEAS.md`.
- **Repo-root `AGENTS.md`** and `README.bazel.md` for Bazel-specific guidance.
- **CI/CD vocabulary:** [`.github/CI_DEFINITIONS.md`](.github/CI_DEFINITIONS.md) (presubmit/postsubmit/affected targets/safety floor/deploy gate). **Flaky tests:** [`docs/engineering/flaky-tests.md`](docs/engineering/flaky-tests.md) (quarantine + culprit-finder).

> ⚠️ **Doc-drift warning.** Some per-app docs are known-stale (notably `vitruvian-tabs`'s `getting-started`/`CONTRIBUTING` and `oauth-user-inspector`'s deploy section — see Sections 3 and 8). When an app's own docs conflict with this SOP, **this SOP and the merge queue's required checks win**, and please open a PR to fix the stale doc.

---
