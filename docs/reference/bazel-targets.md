# Bazel targets & tools catalog

Every operational and developer-facing `bazel run` target in the repo, grouped by
purpose. This is the practical index behind the rule that **all tooling is a
discoverable Bazel target, never a bare script**
([Principles §2.2](../engineering/application-development-principles.md#22-infra-ops-run-only-through-the-bazel-wrappers)).

Discover targets live with `bazel query //tools/...` — if this page and the build
graph disagree, the graph wins.

```mermaid
mindmap
  root((bazel run))
    Dev loop & SDLC
      //:doctor
      //tools/worktree
      //tools/git:commit·push·sync
      //tools/agent-guard:install
      //tools/agent-app
      //tools/watch-pr
      //tools/landed
      //tools/pipeline-status
      //:tidy
      //tools:bazel_env
    Infra & Cloud
      //<pulumi project>:preview·up·…
      //tools/gcp-token
      //tools/gcp-cloudrun:describe
      //tools/cloud-bootstrap
      //tools/gitops:*
      //tools/cluster:*
    Secrets
      //tools/gcp-secrets:*
      //tools/sync-env-secrets:*
      //tools/saas-cli:*
      //tools/sentry:ci-integration
      //tools/sentry:pagerduty-install
      //tools/sentry:send-test-event
      //tools/pagerduty:read
      //tools/pagerduty:resolve-incident
    Ship & Preview
      //tools/ci:gen
      //tools/deploy:cloud-run
      //tools/preview:*
      //tools/charts:publish
      //tools/release:publish-local
      //tools/copybara/sync
```

## Dev loop & repo hygiene

| Target | What it does |
|---|---|
| `//:doctor` | Verifies your core toolchain (bazel, git required; node/pnpm/go/gh/gcloud/docker/direnv advisory) |
| `//<app>:doctor` | Same check scoped to one app's exact requirements (`//apps/suites/vitruvian-tabs:doctor`, `//apps/cli/vitruvian-devx:doctor`, …) |
| `//tools/worktree -- <branch>` | Creates an isolated git worktree with its own Bazel server. `-- --init [--force] [--quiet] [--if-linked]` (initialize Bazel isolation in an existing harness-created linked worktree), `-- --detach <ref> <name>` (scratch tree, no branch), `-- --list`, `-- --remove <branch\|name> [--delete-branch]` (also removes its Bazel caches), `-- --lock [reason]` / `-- --unlock`, `-- --prune [--execute]` (removes only clean, landed, unlocked worktrees, and scratch trees unused for a day; dry run by default). Branch work in the primary checkout is blocked — this is the sanctioned path |
| `//tools/git:commit -- -m <msg> <paths>` | Stages and commits, after a secret scan of what is staged. Refuses on `main`, in the main checkout, with nothing staged, or a non-Conventional message. `--agent <name>` (author and committer = that agent's bot), `--all`, `-F <file>`, `--fixup <sha>`; with no paths during a merge, concludes it (refusing leftover conflict markers) |
| `//tools/git:push` | Pushes the current branch to `origin` under its own name and sets its upstream, after scanning the unpushed commits. Never `main`, never plain `--force`. `--force-with-lease`, `--agent <name>` (pushes as that agent's App via `//tools/agent-app -- env`), `--dry-run` |
| `//tools/git:sync` | Fetches and rebases the current branch onto `origin/main`; undoes the rebase on a conflict and lists the files. `--autosquash` (with `--keep-base` to fold fixups in without moving onto new main), `--merge` (leaves a conflicted merge for `//tools/git:commit` to finish; a branch with merge commits is only ever merged, never rebased), `--abort`. Never stashes |
| `//tools/git:update-main` | Fetches and fast-forwards the **main checkout** to `origin/main`, from any worktree. Refuses if it isn't on `main`, has commits of its own, or has uncommitted changes to tracked files; untracked files are left alone. Never merges, rebases or stashes |
| `//tools/git:clone -- <url> <dest>` | Clones an external repository (`https://`, `ssh://`, `git@...`, `file://`) into `<dest>` outside this repo and its worktrees. Supports `--branch`, `--depth`, and `--single-branch`; refuses self-clones of `origin` (`//tools/worktree`), existing destinations, and unsafe transports (`ext::`) |
| `//tools/agent-app -- env <agent>` | Mints scoped GitHub App credentials (`GH_TOKEN`, `GIT_AUTHOR_*`, `GIT_COMMITTER_*`) for automated agents and bots (`atlas`, `quill`, etc.), plus `pr-{create,edit,comment,review,ready,close,enqueue,hold,unhold}`, `issue-{create,comment,close}`, `run-{rerun,cancel}`, `workflow-run`, `branch-delete`, and `read` (any `gh` read of the repo, which agent-guard sends there) |
| `//tools/watch-pr -- <pr#\|branch\|sha>` | Autonomous PR watchdog: monitors CI checks, extracts failed logs, tracks merge queue, and verifies post-merge pipeline on `main` |
| `//tools/landed -- <pr#\|branch\|sha>` | Resolves whether a PR or branch has landed on `origin/main` by inspecting the squashed commit (`main` is squash-only). `-- --branch <name>` is the stricter delete gate: is every commit on that LOCAL branch on `origin/main` |
| `//tools/pipeline-status -- <pr#\|sha>` | Evaluates the health of post-merge push workflows on `main`, asserting that CI, delivery, and image builds completed green |
| `//tools/merge-queue-stats -- --since <date>` | How `main`'s merge queue did over a window of days: queue time, ejections, failed push runs, reverts. `-- --flow` reports where each pull request's time went, who filled the queue, and why the queue ejected the ones it did (infrastructure, flaky, clash, real bug), over REST only. `-- --releases` reports how long a merged change takes to become installable, for each product, and which release step took the time. `-- --runners` reports workflow runs per merged pull request, how long a job waits for a runner, and runner time and its list price per merge |
| `//:tidy` | **The single hygiene entrypoint**: gazelle → python manifest → all formatters. Required check (`tidy-check`); run before every PR |
| `//:gazelle` | Regenerate `BUILD` files after adding/moving code |
| `//tools/pnpm:lock` | Re-lock `pnpm-lock.yaml` after editing a `package.json` (`-- --check` reports drift, changes nothing). `-- --dir <path>` re-locks a separate pnpm workspace inside the repo instead, such as `apps/suites/vitruvian-relay/connector/dc` (with `--check` too) |
| `//tools:bazel_env` | Exposes every Bazel-managed tool (go, node, pnpm, python, prettier, …) on your `$PATH` via direnv |
| `//tools/ci-preflight` | The repo-side counterpart to `//:doctor`: every `secrets.*`/`vars.*` the workflows reference, and whether it is actually configured. Flags secrets that PR-triggered workflows read but the **Dependabot** store lacks — those silently resolve to `""` on dependency PRs. `-- --list` for the required set without touching the network |
| `//tools/gomod:tidy` | `go mod tidy` across the `replace`-coupled Go modules (library ↔ go-foundation examples), which Dependabot cannot keep in step on its own. The fix side of `//tools/gomod:check` |
| `//tools/antigravity-telemetry` | Antigravity & `agy` OTLP telemetry CLI: workstation setup (`setup`), diagnostics (`status`), test metric/trace emission (`emit`), and hook event exporter (`export`) |
| `//tools/agent-guard:install` | **agent-guard** runs from the repo: `.claude/settings.json` (Claude Code) and `.agents/hooks.json` (Antigravity) run `tools/agent-guard/hook.sh`, which runs the guard from `origin/main`. Project hooks load only in sessions started inside the repo, so this installs a thin per-user backstop: entries in `~/.claude/settings.json` and `~/.gemini/config/hooks.json` that run the main checkout's `hook.sh` by absolute path. It migrates and deletes the old copy in `~/.local/share/agent-guard`, self-tests and rolls back on failure. Guard updates need no reinstall; moving the main checkout does. `-- --dry-run`, `--check` (repo wiring, backstop, launcher answering real Claude Code and agy payloads), `--uninstall`. Run it from your own terminal (agents may only `--check` or dry-run). See [tools/agent-guard](../../tools/agent-guard/README.md) |
| `//tools/agent-plugins:refresh` | Puts the current agent plugins (default `vitruvian-orchestrator`) into Claude Code, Antigravity and OpenCode on this Mac, from the main checkout, and checks each installed copy matches. Fast-forwards the main checkout first (refuses on another branch or with local changes); reinstalls when Claude Code's versioned copy is stale. `-- --check` (report only, exit 1 if stale), `--no-pull`, `--plugin <name>`. See [tools/agent-plugins](../../tools/agent-plugins/README.md) |
| `//tools/model-prices:update` | Refreshes `packages/orchestrator-core/src/prices.mjs` per-million-token USD estimates from `tools/model-prices/models.tsv` and OpenRouter's public `/api/v1/models` catalog; follow with `//tools/agent-roster -- --write` to sync the vendored plugin copies. `-- --check` (compare only, exit 1 if prices differ), `--offline <file>`, `--max-change <percent>` (default 50). See [tools/model-prices](../../tools/model-prices/README.md) |
| `//tools/claude-cli-pin:update` | Moves `tools/testinfra/claude_cli.bzl` (the Claude Code CLI that runs the orchestrator plugin tests) to npm's latest release and its four platform `sha512` checksums. `-- --check` (exit 1 if newer), `--version x.y.z`, `--offline <dir>`. Run weekly by `claude-cli-pin.yaml`. See [tools/claude-cli-pin](../../tools/claude-cli-pin/README.md) |
| `//tools/devtool -- <list\|status [name]\|install <name>\|upgrade <name\|--all>>` | Installs, upgrades and checks developer CLIs on this Mac from an allowlist (`tools/devtool/tools.json`: codex, opencode, claude, colab), through the package manager that owns each copy (npm, Homebrew, or `uv tool`), never sudo. `status` lists every copy on PATH, which one runs, versions, and flags a copy whose `--version` fails as BROKEN. `--dry-run`, `--force`, `--version X` (npm/uv-tool), `--all-copies`. Exit 0 done, 1 nothing to do or check found something, 2 error. See [tools/devtool](../../tools/devtool/README.md) |
| `//tools/colab -- <status\|login\|setup-ssh\|usage\|sessions\|stop\|verify>` | Google Colab CLI wrapper for interactive OAuth `login`/`logout`, compute-unit `usage`, non-interactive readiness `status`, ed25519 SSH key provisioning (`setup-ssh`), runtime `sessions`/`stop`, and offline or `--live` end-to-end verification of Vitruvian Scribe and Vitruvian Speaker Colab GPU workflows. See [tools/colab](../../tools/colab/README.md) |
| `//tools/harness2 -- <command>` | **Harness²** (arXiv:2610.14224) for Antigravity: `install` puts a live plugin in `~/.gemini/config` whose hooks enforce the user's stated constraints (locked files, no image generator on pixel edits, no blind retries) and pin lessons from an improvement library; `distill <conversation> [--apply]` has Claude Opus edit that harness from a transcript, validated before adoption. Also `status`, `validate`, `library`, `probe`, `lock`/`unlock`, `apply`. See [tools/harness2](../../tools/harness2/README.md) |
| `//tools/bazel-cache:gc` | Reclaims Bazel output bases whose workspace is gone, or that are stale, across the default root, the per-worktree roots in `~/.cache/bazel/worktrees/` and stray bases; never one with a live server or a live worktree. Dry run unless `--execute` |
| `//tools/bazel-cache:status` | Read-only inventory of local developer caches (Bazel, Go, pnpm/npm/yarn/bun, Cargo, uv/pip, Maven/Gradle, Xcode, Homebrew) sorted by size, resolving symlinks and flagging broken links. Supports `--all`, `--json`, and `--paths-only` |
| `//tools/remote:setup` | Opt-in build caching / RBE bootstrap — writes `user.bazelrc` for BuildBuddy or any REAPI provider. See [build cache](../guides/build-cache.md) / [remote build](../guides/remote-build.md) |

## Checks (run locally what CI gates)

| Target | Gate |
|---|---|
| `//tools/license:check` / `:verify` / `:add` | License headers: presence, MIT+holder content, auto-fix |
| `//tools/conformance:check` | Version canonicalization, merge-queue check names, app metadata ↔ CODEOWNERS, `packages/README.md` index freshness, visibility firewall, nightly-sweep pairing |
| `//tools/conformance:workflow-labels` | Every Bazel label a workflow or composite action runs resolves (runs in tidy-check) |
| `//tools/secret-scan` | `secret-scan`: CI's gitleaks version and `.gitleaks.toml` over this branch's commits (`--staged`, `--range a..b`, `--unpushed`). Names file and line, never the secret |
| `//tools/ci:actionlint` | `actionlint`: the pinned actionlint with shellcheck over `.github/workflows`, then the commit-SHA pin check |
| `//tools/ci:go_test_lanes` | Fails when a Go `_test.go` exists that no CI lane runs: not in a non-manual `go_test`, and not under a `go_test_with_retry` root in `ci.yaml`. Deliberate exceptions live in `tools/ci/src/go_test_lanes/allowlist.txt` (runs in lint-naming) |
| `//tools/techdocs:check` | Verifies that all 15 TechDocs sites compile cleanly with `mkdocs-techdocs-core` |

| `//tools/lint-naming` | Monorepo naming convention audit (`--check`, `--root <path>`). Validates file casing, test suffixes, and rule boundaries across all languages |
| `bazel test //apps/extensions/atrium/vitruvian-scribe:linux_typecheck` | Compiles Scribe's Swift, and the packages it imports, with swift.org's Linux toolchain: a Swift compile error shows up without a Mac. Not a CI gate (the macOS lane is); see [`tools/swift-linux`](../../tools/swift-linux/README.md) |
| `//tools/dupcheck` | Detects added code duplicating `packages/` (`--diff <base>...<head> [--strict] [--allow <glob>]`) and reproduces the duplicated helper-family table (`--families [--ref <commit>]`) |
| `//tools/owners` | Validates and compiles per-subtree `OWNERS` files into `.github/CODEOWNERS` (`--check`, `--validate-only`, `--coverage-check`) |
| `//tools/packages-index` | Generates (`--write`) and drift-checks (`--check`, also enforced by `//tools/conformance:check`) the `packages/README.md` package index from `packages/**/catalog-info.yaml` |
| `//tools/osv-scan` | Lockfiles vs. the OSV advisory database (every lockfile osv-scanner reads; fails on ones it cannot). Gate: `osv-scan` |
| `//tools/npm-publish-audit:check` | Verifies against the npm registry that packages claimed published by CI actually exist |
| `//tools/registry-trust:inventory` | Lists every package we publish, its registry, mirror, workflow and environment, read from release-please |
| `//tools/registry-trust:setup` | Sets up trusted publishing on crates.io and npm from that list; prints what PyPI needs entered by hand (`-- --dry-run` first) |
| `//tools/registry-trust:check` | Asks npm, crates.io and PyPI, with no token, whether every released version came from the workflow ([runbook](../engineering/registry-trust.md)) |
| `//tools/gomod:check` | The `replace`-coupled Go modules (`packages/pulumi/library/go` ↔ `packages/pulumi/examples/go-foundation`) are in sync. Read-only. Gate: a step in `example-build`. Fix with `//tools/gomod:tidy` |
| `aspect lint //...` | rules_lint linters (eslint, golangci via nogo, ruff, …) |

## Infrastructure — Pulumi

Every Pulumi project package (app stacks, foundation stages, platform projects)
carries the same nine verbs, generated by the `pulumi_project` macro:

```
bazel run //<project-package>:{setup,preview,up,refresh,destroy,config,stack,state,import}
```

- **Identity is injected, never ambient** — the wrapper resolves the correct GCP
  account per project from `infrastructure/gcp-identities.tsv` and fails fast if it
  isn't logged in.
- `:preview` is your everyday verb. `:up` from a workstation is **break-glass only** —
  the pipeline is the trigger for applies
  ([Principles §2.14](../engineering/application-development-principles.md#214-the-pipeline-is-the-only-trigger-nothing-waits-on-a-humans-keystroke)).
- `:import` is the one sanctioned local state-write: adopting an existing cloud
  resource into state.

Project packages include:
- `//infrastructure/pulumi/platform/repo-config` (repository configuration, GitHub settings, sync-auth credentials)
- `//infrastructure/pulumi/platform/{dev-local,stripe,zitadel-apps,zitadel-apps-mcp-slack,zitadel-apps-relay,zitadel-mcp-viewer}`
- `//infrastructure/pulumi/foundation/...` (all stages × environments: org-folders, gcp-projects, etc.)
- `//apps/suites/vitruvian-tabs/infra/{identity,build,data,app}`
- `//apps/web/oauth-user-inspector/infra/{identity,app}`

Full estate map: [infrastructure reference](../infrastructure/reference.md).

Additional tooling:

| Target | What it does |
|---|---|
| `//tools/pulumi:create-app` | One-time repo-level GitHub App manifest-flow bootstrap for Pulumi Cloud / GitHub provider integration |

## Infrastructure — GitOps & cluster

| Target | What it does |
|---|---|
| `//tools/gitops:{apply,delete,diff,exec,get,patch,status,helm,kubeseal}` | kubectl/helm/kubeseal passthroughs with the right kubeconfig baked in |
| `//tools/gitops:{describe,logs,events,top,explain,api-resources}` | Read-only kubectl passthroughs (agent-guard sends raw `kubectl` reads here) |
| `//tools/gitops:prom-query` | One PromQL instant query against the homelab Prometheus, read only, one series per line (`-- '<promql>'`; `--json` for the raw answer) |
| `//gitops/argocd/platform/<component>:{apply,diff,delete}` | Per-component manifest ops (cert-manager, cilium, cnpg, prometheus, grafana, …) |
| `//gitops/drills/cnpg-restore-zitadel:{apply,diff,delete}` | Restore drill: rebuild Zitadel's database from its MinIO backups into a scratch cluster and compare it with live ([runbook](../../gitops/drills/cnpg-restore-zitadel/README.md)) |
| `//tools/gitops:sealed-secrets-{backup,restore,verify}` | Bitwarden-backed custody of the sealed-secrets controller keys — **losing these loses every sealed secret** |
| `//tools/gitops:argocd-secret-{backup,restore,verify}` | Same custody pattern for the ArgoCD server secret |
| `//tools/gitops:headscale` | Full operational CLI for Headscale tailnet control plane (`-- <args...>`) |
| `//tools/gitops:headscale-apikey-{create,list,expire}` | Manage Headscale API keys |
| `//tools/gitops:headscale-user-{create,list,destroy}` | Manage Headscale user accounts |
| `//tools/gitops:headscale-node-{list,register,delete}` | Manage registered tailnet machines |
| `//tools/gitops:headscale-preauthkey-{create,list}` | Mint and list pre-authentication keys for node onboarding |
| `//tools/gitops:headscale-policy-{check,set}` | Validate, or validate then apply, the ACL policy in `gitops/argocd/platform/headscale/policy.hujson` |
| `//tools/gitops:seal-headscale-key-exporter` | Mint a Headscale API key for headscale-key-exporter and seal it (`--expiration`, `--apply`); the key is never printed |
| `//tools/gitops:ntfy-bootstrap-users` | One-time user provisioning for self-hosted ntfy instance |
| `//tools/gitops:ntfy-user-{list,add,del,change-pass,change-role,access}` | Full user lifecycle and topic ACL permissions management for ntfy |
| `//tools/gitops:ntfy-rotate-ci-password` | Rotate the ntfy password CI uses: sets it on the server and as `NTFY_GITHUB_ACTIONS_PASSWORD`, checks it works, never prints it |
| `//tools/gitops:rotate-github-otel-webhook-secret` | Generate/rotate the GitHub → CI-collector webhook secret: sealed into git and stored as `OTEL_GITHUB_WEBHOOK_SECRET` (Actions + Dependabot); never printed |
| `//tools/gitops:rotate-relay-github-webhook-secret` | Generate/rotate the GitHub → relay status-push webhook secret: sealed into git (`relay/relay-github-webhook`) and stored as `RELAY_GITHUB_WEBHOOK_SECRET` (Actions + Dependabot); never printed |
| `//tools/gitops:seal-alert-ntfy` | Encrypt and seal the alert delivery endpoint for Alertmanager |
| `//tools/gitops:seal-pagerduty-readonly` | Seal the read-only PagerDuty REST API key (on stdin) for pagerduty-exporter and Backstage's PagerDuty plugin; never printed |
| `//tools/gitops:seal-alert-pagerduty` | Seal the PagerDuty Events API keys Alertmanager pages with, read from the PagerDuty stack's outputs on stdin; never printed |
| `//tools/gitops:seal-alert-heartbeat` | Seal the healthchecks.io ping URL that the Watchdog dead-man's switch pings (prompts for it; `--apply` to apply now) |
| `//tools/gitops:seal-backstage-github-app` | Seal the vitruvian-backstage GitHub App's id, client id/secret and private key into `backstage/backstage-github-app` (`-- <key.pem> <creds.json> [--apply]`; the inputs come from `//tools/agent-app -- convert`) |
| `//tools/gitops:alert-test` | Fire one test alert through Alertmanager, hold it (default 90s), then resolve it, to prove alerts reach ntfy and clear themselves (`--hold SECS`, `--fire-only`, `--resolve TEST_ID`) |
| `//tools/gitops:seal-argocd-backstage-token` | Mint and seal read-only ArgoCD token for Backstage UI |
| `//tools/gitops:seal-headplane-secret` | Generate and seal 32-character cookie secret for Headplane |
| `//tools/gitops:seal-zitadel-login-cookie-secret` | Generate and seal the Zitadel Login UI session-cookie signing secret (re-running signs everyone out) |
| `//tools/gitops/appset-render:appset-render` | Offline local rendering of ArgoCD ApplicationSets for syntax and generator validation |
| `//tools/cluster:{kubectl,cordon,uncordon,drain,delete-node,label-node}` | Live-node operations |
| `//tools/cluster:{balance,placement,minio-status}` | Read-only cluster diagnostics |

Remember the GitOps rule: these are for diffing, diagnostics, and sanctioned
break-glass — the cluster's source of truth is git, reconciled by ArgoCD.

## Secrets & Cloud Identity

| Target | What it does |
|---|---|
| `//tools/gcp-secrets:status -- <app-infra-dir>` | Which GCP Secret Manager secrets still need a value |
| `//tools/gcp-secrets:seed` | Seed/rotate a secret value — **value on stdin**, never argv or logs |
| `//tools/sync-env-secrets:{apply,set,bw-push,bw-pull,unlock,lock}` | Sync GitHub Actions environment secrets from the Bitwarden-backed store |
| `//tools/sync-env-secrets:{agent-keys-pull,agent-keys-push}` | Sync GitHub App private keys for bot identities (`atlas`, `quill`, etc.) to/from Bitwarden |
| `//tools/gcp-token` | Mints short-lived GCP access tokens over the tailnet on-demand when the current machine has no local credentials (essential for cloud sessions) |
| `//tools/gcp-cloudrun:describe -- --app <app> (--service <name> \| --revision <name>)` | **Read-only** look at a Cloud Run service or revision: describe (with the traffic split), revision list, and recent logs. Project from `gcp-identities.tsv` or `--env <env>` (the app's `Pulumi.<env>.yaml`); token from `//tools/gcp-token`. Runs only gcloud `describe`/`list`/`read`; any other verb is refused |
| `//tools/cloud-bootstrap` | Bootstraps a bare cloud sandbox into an authenticated developer environment (`:whoami`, `:profiles`, `:install`, `:auth`, `:configure-tailscale`) |
| `//tools/rotate-buildbuddy-key` | Guided BuildBuddy API key rotation |
| `//tools/pulumi:rotate-access-token` | Rotate the Pulumi Cloud token CI uses (`PULUMI_ACCESS_TOKEN`); never printed. `--cleanup` deletes old ones once CI is green |
| `//tools/github-app-key` | Create a GitHub App (`--create`), or store/rotate its private key as a repo secret; checks it is the right App first |
| `//tools/saas-cli:{neon,upstash,whoami}` | Pre-authenticated vendor CLIs for troubleshooting. **Read-mostly** — provisioning belongs to the Pulumi data stacks, not these CLIs |
| `//tools/pagerduty:read -- <api-path>` | Read-only GET against the PagerDuty REST API (schedules, users, notification rules, incidents) with contact details masked; changes belong to the PagerDuty Pulumi stack |
| `//tools/pagerduty:resolve-incident -- <id> --from <email>` | Resolve one PagerDuty incident (a test page, a known false alarm) with an exported write key; key on curl stdin only |
| `//tools/sentry:ci-integration` | Ensures the scoped Sentry internal integration `vitruvian-ci` exists for `sentry` and `sentry-pagerduty` and prints its UI link (`--name`, `--url`, `--org`); `--check` verifies `SENTRY_CI_TOKEN` |
| `//tools/sentry:pagerduty-install` | One-shot, idempotent bootstrap for self-hosted Sentry's PagerDuty integration via the `integration_pipeline` API (requires `SENTRY_TOKEN` user token `sntryu_...`) |
| `//tools/sentry:send-test-event` | Sends one synthetic Sentry envelope event (`--dsn`, optional `--level`, `--message`) with a unique fingerprint to prove Sentry → PagerDuty alerting end to end; creates a real issue to resolve afterwards |

The three-tier secrets model itself (Secret Manager / sealed-secrets / env-injected
stack config) is in [CONTRIBUTING §7](../../CONTRIBUTING.md#7-secrets-handling).

## Ship: deploy, release, mirror

| Target | What it does |
|---|---|
| `//tools/ci:gen` (or `//tools/delivery/gen:gen`) | Regenerates the declarative delivery workflows, one per app (`.github/workflows/delivery-<app>.yaml`), from declared units |
| `//tools/delivery/orchestrate` | The decision and execution engine for graph-affected deployments on push to `main` |
| `//tools/pipeline/plan` / `//tools/pipeline/gen` | Computes affected units and generates presubmit matrix jobs from `.pipeline.json` manifests |
| `//tools/pipeline/replay -- --map <map.json>` | Plans recent `main` commits through the presubmit planner with the dependency map, without running Bazel: Mac unit wakes under the old and new rule, or with `--overlap` how often pull requests that would wait in the merge queue together touch the same files, Bazel targets or CI units |
| `//tools/deploy:cloud-run` | The generic blue-green sequencer (candidate at 0% → smoke → promote). The reusable deploy workflow calls exactly this, so the same rollout runs from a workstation when Actions is down |
| `//apps/suites/vitruvian-tabs/infra/app:deploy`, `//apps/web/oauth-user-inspector/infra/app:deploy` | Per-app wrappers with service/region/smoke baked in; support `--dry-run` |
| `//tools/preview:provision-preview` | Provisions ephemeral PR preview environments (allocates Neon Postgres branch, provisions stack, posts PR comment) |
| `//tools/preview:neon-branch` / `:pr-comment` | Standalone Neon database branch management and PR comment reporting for preview environments |
| `//tools/charts:publish` | Packages and publishes changed Helm charts across apps to GitHub Container Registry (GHCR) |
| `//apps/suites/vitruvian-tabs/api:image_push` | Push the API image to Artifact Registry |
| `//apps/suites/vitruvian-tabs/api:migrate_deploy_bin` | Prisma migrations (`--phase expand` / `--phase contract`) |
| `//tools/release:publish-local` | Break-glass local publisher for mirror releases (dry-run by default; `--execute` to publish) |
| `//tools/copybara/sync -- export <component>` | Drive a mirror export (CI does this on push; local = break-glass) |
| `//tools/copybara/sync -- import_pr <component> <pr>` | Import an external mirror PR as a monorepo PR |

## App binaries (inner loop)

`//apps/suites/vitruvian-tabs/cli:vitruvian-tabs` · `//apps/suites/vitruvian-tabs/api:api_bin` · `//apps/cli/vitruvian-devx:devx` ·
`//apps/cli/vitruvian-homelab:homelab` · `//apps/desktop/vitruvian-code:bot` · macOS apps:
`bazel build --config=macos-app //apps/desktop/vitruvian-code/macos:VitruvianCode`,
`bazel build --config=macos-app //apps/desktop/vitruvian-atrium:VitruvianAtrium` (tests:
`bazel test --config=macos-app //apps/desktop/vitruvian-atrium:unit_tests //apps/desktop/vitruvian-atrium:selftest`;
after changing its `build.sh` source lists: `bazel run //apps/desktop/vitruvian-atrium:sync_sources`).
Vitruvian Desktop Relay's Mac agent: `bazel run //apps/suites/vitruvian-relay/connector/scripts:install`
(signs `vrelay` and installs it as a LaunchAgent; `-- --unsigned`, `-- --node <path>`) and
`:uninstall` (keeps the sign-in, key, rules and logs); `//apps/suites/vitruvian-relay/connector:vrelay`
runs it from the tree. The release (run by `.github/workflows/vitruvian-relay-connector-release.yaml`):
`bazel run -c opt //apps/suites/vitruvian-relay/connector/scripts:package -- --out <dir>` (`--sign` with a
Developer ID in the keychain) writes `vrelay-<version>-darwin-arm64.tar.gz`, its `.sha256` and the Claude
Desktop extension `vitruvian-desktop-relay-mcp-<version>.mcpb`, and `:publish -- --tag <tag> --dir <dir>` attaches the three to
the release. On a Mac with vrelay installed, `vrelay agents install|uninstall` (run by the installer) sets the
agent plugin up in Claude Code, Claude Desktop, Codex, Antigravity, Gemini CLI and OpenCode. See
[the connector's README](../../apps/suites/vitruvian-relay/connector/README.md).

## CI helper scripts (context, not targets)

`tools/ci/` holds the scripts the pipeline calls: `//tools/ci:affected_targets` (what to
test), `//tools/ci:deploy_affected` (whether to deploy — fail-open), `//tools/ci:migration_safety`,
`//tools/ci:gitops_validate`, `//tools/ci:bisect_culprit`, and friends. You rarely run these by hand;
read [CI/CD approach](../engineering/ci-cd-approach.md) for how they fit together.
