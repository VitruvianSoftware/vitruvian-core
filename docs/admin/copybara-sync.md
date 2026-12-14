# Copybara Sync — Admin Runbook

**Scope:** how each `vitruvian-core/<component>/` subtree is mirrored to its standalone
`github.com/VitruvianSoftware/<component>` repo, how to operate and maintain it, and what to watch
out for. **The monorepo is the single source of truth for every component.** No component syncs
bidirectionally — see [§0 Sync shapes](#0-sync-shapes-what-replaced-bidirectional).

> [!NOTE]
> **This runbook described bidirectional sync until 2026-07.** Every component has since converged
> on one-way (the monorepo writes; the mirror is read-only), which removed the silent-divergence
> failure mode this doc used to open with a warning about. `copy.bara.sky` keeps `is_one_way=False`
> as a knob for a future component that genuinely needs writable-both-ways sync, but **no component
> uses it**. The pilot history is in `docs/archive/planning/2026-05-25-copybara-bidi-sync-{design,plan}.md`.

---

## 0. Sync shapes (what replaced bidirectional)

`copy.bara.sky` selects a shape per component:

| Shape | Flag | Components | Generates |
|---|---|---|---|
| **One-way w/ PR-import** | `is_one_way=True` | `vitruvian-slack-mcp`, `vitruvian-roborock-mcp`, `vitruvian-devx`, `vitruvian-homelab`, `vitruvian-code`, `oauth-user-inspector`, `catalog-userkit` | `export_<comp>` (push to mirror `main`) + `import_pr_<comp>` (a labelled mirror PR → a **monorepo PR**, `CHANGE_REQUEST` mode) |
| **Export-only** | `export_only=True` | `pulumi-library`, `pulumi_go-example-foundation`, `pulumi_ts-example-foundation`, `site-vitruviansoftware-dev`, `gh-watch`, `vitruvian-tesla-mcp`, `vitruvian-pagerduty-mcp`, `vitruvian-orchestrator-antigravity`, `vitruvian-orchestrator-opencode`, `vitruvian-sdk`, `vitruvian-github`, `vitruvian-atrium`, `vitruvian-courier`, `vitruvian-speaker`, `vitruvian-remote`, `vitruvian-deck`, `vitruvian-wand`, `vitruvian-party` | `export_<comp>` only — no import path of any kind |
| **Bidirectional** | `is_one_way=False` | *(none)* | legacy shape, retained as a knob only |

There is deliberately **no push-to-`main` `import_<comp>`** for any component. External
contributions arrive as PRs on the mirror and are imported as monorepo PRs for human review — the
Google-style round trip. That convergence removed the #1 drift risk.

---

## 1. TL;DR

- **Export is on-push, near-real-time.** A push under `vitruvian-core/<component>/**` is exported to
  that mirror. The mirror is never written by hand.
- **Import is gated and periodic.** `copybara-import-pr.yaml` polls every mirror **hourly** for open
  PRs carrying the `import-to-monorepo` label and imports each as a monorepo PR under `<component>/`.
  Applying the label in the mirror UI *is* the maintainer approval gate.
- **Centralized hub.** All sync logic (the Copybara config + the reusable export workflow) lives in
  **vitruvian-core**.
- **One config, N components.** `copy.bara.sky` generates the workflows for every component from a
  `COMPONENTS` list.
- **No bounce.** Per-direction rev-id labels + a per-commit skip-guard stop an exported change from
  returning as an import (and vice-versa).
- **Auth is IaC.** A write SSH deploy key + a GitHub App, provisioned by Pulumi.

---

## 2. Architecture at a glance

```mermaid
flowchart LR
    subgraph VC["VitruvianSoftware/vitruvian-core (monorepo = source of truth)"]
        comp["&lt;comp&gt;/ &lpar;component subtree&rpar;"]
        cfg["tools/copybara/copy.bara.sky<br/>COMPONENTS loop · ITERATIVE · rev-id loop-prevention"]
        exp["copybara-export-&lt;comp&gt;.yaml → _copybara-export.yaml<br/>on push to &lt;comp&gt;/**"]
        imp["copybara-import-pr.yaml<br/>hourly poll, all mirrors"]
        pr["monorepo PR under &lt;comp&gt;/"]
    end
    subgraph MS["VitruvianSoftware/&lt;comp&gt; (read-only mirror)"]
        root["repo root &lpar;= the component&rpar;"]
        mpr["mirror PR labelled<br/>import-to-monorepo"]
    end
    exp == "export: push commits (SSH deploy key)" ==> root
    mpr -- "polled hourly" --> imp
    imp == "CHANGE_REQUEST import" ==> pr
    pr -- "reviewed + merged here" --> comp
```

> §3–§4 walk the flow using **mcp-slack** as the worked example; every one-way component behaves
> identically (substitute `<comp>` and its `<COMP>_*` secrets / `<COMP>_REV_ID` label).

### Moving parts

| File | Repo | Purpose |
|---|---|---|
| `tools/copybara/copy.bara.sky` | vitruvian-core | The Copybara config. A `COMPONENTS` list drives a function (run via a top-level comprehension — Starlark forbids top-level `for`) that generates the per-component workflows: `ITERATIVE` mode, rev-id labels, skip-guards, path `core.move`, `**/BUILD` + context-file excludes. |
| `.github/workflows/_copybara-export.yaml` | vitruvian-core | **Reusable** (`workflow_call`). All export logic + the pinned Copybara image, parameterized by `component` / `standalone_only` / `sync_ssh_key`. Runs the conflict pre-check before Copybara. |
| `.github/workflows/copybara-export-<comp>.yaml` | vitruvian-core | Thin caller (one per component). Owns the `push` path trigger (`<comp>/**`) + per-component concurrency group; calls the export reusable. |
| `.github/workflows/copybara-import-pr.yaml` | vitruvian-core | The **only** import path. Hourly poll across all mirrors for PRs labelled `import-to-monorepo`; imports each as a monorepo PR (`CHANGE_REQUEST`). |
| `.github/workflows/copybara-import-pr-close.yaml` | vitruvian-core | On merge of an import PR, closes the originating mirror PR by API (read from the `Mirror-Of:` footer). Cross-repo closure can't be done by a commit trailer. |
| `.github/workflows/copybara-config-smoketest.yaml` | vitruvian-core | Validates `copy.bara.sky` parses and generates the expected workflows. |
| `tools/copybara/conflict-precheck/` (Rust; the Go original stays as `:conflict-precheck-go`) | vitruvian-core | Component-aware pre-push guard; Bazel-built, invoked by the export reusable. Refuses to export when the mirror holds an un-synced genuine change. A parity test holds the two builds to the same output. |
| `infrastructure/pulumi/platform/repo-config/internal/copybara_sync/sync.go` | vitruvian-core | IaC: loops `syncedProjects`, provisioning each component's deploy key + Actions secrets. |

### Versions / identifiers (pinned)

| Thing | Value |
|---|---|
| Copybara image | `olivr/copybara@sha256:87e2e9089344e64693faebb2ee0ed33b8797358c0420b0fa98325ca611e98679` (2023-01 build, reports "Unknown version") |
| Dispatch token action | `actions/create-github-app-token@bcd2ba49218906704ab6c1aa796996da409d3eb1` (v3.2.0) |
| GitHub App | `vitruvian-copybara-sync`, **App ID 3863936**, installed on `vitruvian-core` (Contents: Read & write; Pull requests: write for the import PRs + Dependabot auto-merge). **Reused by all components.** |
| Export-push secret | `<COMP>_SYNC_SSH_KEY` (in vitruvian-core) ↔ write deploy key on the mirror. e.g. `DEVX_SYNC_SSH_KEY`, `NEXUS_AGENT_SYNC_SSH_KEY` (`VitruvianSoftware/vitruvian-code` keeps the `nexus-agent` logical project key and `NEXUS_AGENT_*` secret/rev-id names while its deploy key and dispatch secrets target `vitruvian-code` directly). |
| Import gate label | `import-to-monorepo`, applied on the **mirror** PR by a maintainer. |
| Rev-id labels | export stamps `MONOREPO_REV_ID` (shared — each lands on a *separate* mirror); `import_pr` stamps a per-component `<COMP>_REV_ID` (unique — they all land in the *shared* monorepo). |

---

## 3. How the EXPORT flow works (monorepo → standalone)

**Trigger:** a push to `vitruvian-core` `main` touching `apps/mcp/vitruvian-slack-mcp/**`.

1. `copybara-export.yaml` fires (`on: push`, `paths: apps/mcp/vitruvian-slack-mcp/**`).
2. It writes auth to the runner: the deploy key → `~/.ssh/id_rsa` (with a guaranteed trailing
   newline), and `GITHUB_TOKEN` → `~/.git-credentials`.
3. It runs `docker run olivr/copybara@sha256:… copybara` with `COPYBARA_WORKFLOW=export_vitruvian_slack_mcp`.
4. Copybara **reads** vitruvian-core over **HTTPS** (`GITHUB_TOKEN`), strips the `apps/mcp/vitruvian-slack-mcp/` prefix
   (`core.move`), and **pushes** the migrated commit(s) to the standalone over **SSH** (deploy key),
   stamping each with `MONOREPO_REV_ID`.
   Before any of that, each caller's `await-repo-config` job (`_await-repo-config.yaml`) waits
   until no **Repo Config Apply** run is queued or in flight (and, if this push changed
   `infrastructure/pulumi/platform/repo-config/`, until that push's apply has appeared; a manual run compares the head commit with its parent). The
   caller's `export` job, which maps `<COMP>_SYNC_SSH_KEY`, `needs` it. The apply can replace the
   mirror's deploy key and that secret (a mirror rename always does); an export already holding
   the key would push with the old one and be refused. That happened on 2026-11-13 (#4661).
   If the push changed repo-config, the job then hands the export to a fresh run, created after
   the apply, because a run cannot see a secret written after it was created (see "One PR is
   enough" below).
   The wait sits in the caller, not in `_copybara-export.yaml`, because the caller is where the
   key is mapped. `//tools/conformance:check` fails if a key-reading job stops waiting, if a caller
   drops the `actions: read` the wait needs, or if the wait stops polling the apply.
5. Nothing on the mirror side reacts. The mirror is read-only; the only way a change re-enters the
   monorepo is a labelled mirror PR (§4), and that path skip-guards any commit carrying
   `MONOREPO_REV_ID` (no bounce).

```mermaid
sequenceDiagram
    actor Dev as Developer
    participant VC as vitruvian-core main
    participant EXP as copybara-export.yaml
    participant CB as Copybara image
    participant MS as vitruvian-slack-mcp main
    participant IMP as import (via dispatch)
    Dev->>VC: push under apps/mcp/vitruvian-slack-mcp/**
    VC->>EXP: on: push
    EXP->>CB: docker run (export_vitruvian_slack_mcp, ITERATIVE)
    CB->>VC: read origin (HTTPS + GITHUB_TOKEN)
    CB->>MS: push migrated commit (SSH deploy key), stamp MONOREPO_REV_ID
    MS->>IMP: push triggers dispatch → import
    IMP-->>IMP: commit carries MONOREPO_REV_ID → SKIP (no bounce)
```

---

## 4. How the IMPORT flow works (mirror PR → monorepo PR)

**Trigger:** `copybara-import-pr.yaml` on its **hourly schedule** (or `workflow_dispatch`). There is
no push trigger and no `repository_dispatch` — a push to a mirror does **not** reach the monorepo.

1. A contributor opens a PR on `VitruvianSoftware/vitruvian-slack-mcp`.
2. A maintainer applies the **`import-to-monorepo`** label on that mirror PR. **Applying the label
   is the approval gate** — nothing is imported without it.
3. On the next hourly cycle the workflow queries each mirror for open PRs carrying the label.
4. For each one it runs `COPYBARA_WORKFLOW=import_pr_vitruvian_slack_mcp` in **`CHANGE_REQUEST`** mode:
   Copybara reads the mirror PR, adds the `apps/mcp/vitruvian-slack-mcp/` prefix, and opens a **monorepo PR** on branch
   `vitruvian-slack-mcp-import-pr-<N>`, stamping `MCP_SLACK_REV_ID` and embedding a
   `Mirror-Of: VitruvianSoftware/vitruvian-slack-mcp#<N>` footer.
5. That monorepo PR goes through normal review and the merge queue like any other change.
6. On merge, `copybara-import-pr-close.yaml` reads the `Mirror-Of:` footer and closes the
   originating mirror PR by API (a commit trailer can't close a PR cross-repo).
7. The merge to `main` touches `apps/mcp/vitruvian-slack-mcp/**`, so the **export** fires and reflects the change back
   out to the mirror — where the export's own skip-guard sees `MCP_SLACK_REV_ID` and does not
   re-import it.

```mermaid
sequenceDiagram
    actor Ext as External contributor
    participant MS as vitruvian-slack-mcp (mirror)
    actor Maint as Maintainer
    participant IMP as copybara-import-pr.yaml (hourly)
    participant CB as Copybara image
    participant VC as vitruvian-core
    Ext->>MS: open PR
    Maint->>MS: apply label import-to-monorepo
    IMP->>MS: poll for labelled PRs
    IMP->>CB: docker run (import_pr_vitruvian_slack_mcp, CHANGE_REQUEST)
    CB->>VC: open monorepo PR, stamp MCP_SLACK_REV_ID + Mirror-Of footer
    VC->>VC: review + merge queue
    VC->>MS: on merge, auto-close the mirror PR (API)
    Note over VC,MS: merge triggers export - change reflected back out
```

> **Best-effort and idempotent.** A PR unlabelled between poll and import is dropped by Copybara's
> `required_labels` skip-guard (exit 4, logged). A PR labelled *after* a poll window is picked up on
> the next cycle. Re-running the workflow does not duplicate an already-imported PR.

---

## 5. How loop-prevention works (and why `ITERATIVE` is mandatory)

Two cooperating mechanisms, **both required**:

1. **Per-direction rev-id labels.** Export stamps `MONOREPO_REV_ID`; import stamps `MCP_SLACK_REV_ID`
   (via `experimental_custom_rev_id`). A change's label tells you which side it originated on.
2. **A per-commit skip-guard** (`core.dynamic_transform` → `core.fail_with_noop`): if a commit
   carries the *other* direction's label, drop it instead of migrating it back.

```mermaid
flowchart TD
    A["Copybara processes ONE commit (ITERATIVE)"] --> Q{"carries the PEER<br/>direction's rev-id label?"}
    Q -- "yes = a synced-in change" --> S["fail_with_noop → SKIP<br/>(breaks the loop)"]
    Q -- "no = a genuine local change" --> M["migrate to destination<br/>+ stamp THIS direction's label"]
```

> [!IMPORTANT]
> **A component with an import path must use `ITERATIVE`, never `SQUASH`.** In SQUASH mode the skip-guard sees the labels of the *whole
> squashed range*, so a range that merely **contains** one peer-origin commit is skipped **entirely**
> — including genuine changes batched with it. Because an import lands on monorepo `main` via
> `GITHUB_TOKEN` (which doesn't advance the export baseline), the next export range includes that
> import commit, and SQUASH would skip the genuine change too — **the export direction gets stuck.**
> `ITERATIVE` evaluates the guard per commit, so only peer commits are skipped. (Verified the hard
> way in CI on 2026-05-26.)
>
> **Export-only mirrors may use `SQUASH`.** They have no import direction, so a peer label can never
> appear and there is no loop to break. `copy.bara.sky` lets them set `mode: "SQUASH"` so the seed
> lands as one clean commit. `pulumi-library`, `pulumi_go-example-foundation`,
> `pulumi_ts-example-foundation` and `site-vitruviansoftware-dev` do.

---

## 6. Auth & secrets (all IaC except the App bootstrap)

```mermaid
flowchart TD
    subgraph P["Pulumi: infrastructure/pulumi/platform/repo-config (project repo-config, stack dev)"]
        key["tls ED25519 keypair"]
    end
    key -- "public half → WRITE deploy key" --> msk["mcp-slack: Deploy keys"]
    key -- "private half → secret" --> vck["vitruvian-core: MCP_SLACK_SYNC_SSH_KEY"]
    app["GitHub App vitruvian-copybara-sync (App ID 3863936)<br/>MANUAL one-time operator bootstrap"]
    app -- "App id + private key → secrets" --> mss["mcp-slack: MCP_SLACK_DISPATCH_APP_ID + _PRIVATE_KEY"]
```

- **Export push** (vitruvian-core → mcp-slack): the **write deploy key** on mcp-slack. Private half
  is `MCP_SLACK_SYNC_SSH_KEY` in vitruvian-core.
- **Reading vitruvian-core / writing it on import:** the workflow's `GITHUB_TOKEN` over HTTPS.
- **The dispatch** (mcp-slack → vitruvian-core): the **GitHub App**. The App is installed on
  `vitruvian-core` only (least-privilege; `repository_dispatch` needs Contents: write there). Its
  credentials live as secrets in mcp-slack.
- **Provisioned by Pulumi** (`internal/copybara_sync/sync.go` inside `repo-config`): per
  component, the deploy key + all three secrets — it loops `syncedProjects`. The App itself is
  created/installed by hand (GitHub has no headless App-creation API); Pulumi only places its
  credentials, supplied as stack config secrets `syncAppId` / `syncAppPrivateKey` (set to the one
  reused App), injected via env vars `SYNC_APP_ID` / `SYNC_APP_PRIVATE_KEY` in CI.
- **Pulumi config gotchas:** the stack sets `github:owner=VitruvianSoftware` (without it the GitHub
  provider defaults to the token's user and 404s). The pulumi program is its own Go module outside the
  monorepo `go.work`, so run pulumi with **`GOWORK=off`** (else the build resolves the wrong main
  module). `Pulumi.dev.yaml` is gitignored; Pulumi Cloud (`ipv1337/repo-config/dev`)
  is the source of truth.

---

## 7. Divergence and the conflict pre-check

Under bidirectional sync this was the section that mattered most: two concurrent edits to the same
line silently overwrote each other, both runs green. **One-way removes that failure mode by
construction** — the mirror is never authoritative, so there is no second writer to race with.

What remains is the narrower case of someone pushing directly to a mirror (bypassing the PR gate).
That change is not in the monorepo, and the next export would overwrite it.

**The export refuses rather than overwriting.** Each export runs the Go pre-check
[`tools/copybara/conflict-precheck`](../../tools/copybara/conflict-precheck)
(`bazel run //tools/copybara/conflict-precheck`) **before** Copybara. It exits 1 — red, with an
error annotation — when the mirror holds a *genuine* un-synced change: a commit that does **not**
carry `MONOREPO_REV_ID`, i.e. a real edit that did not come from the monorepo. A `--force` dispatch
skips the pre-check, for deliberate re-seeds.

```mermaid
flowchart TD
    S["export about to run"] --> Q{"does the mirror have a genuine<br/>change not present in the monorepo?"}
    Q -- "no" --> OK["proceed → Copybara runs"]
    Q -- "yes (direct push to the mirror)" --> F["EXIT 1 — refuse, red CI, annotate<br/>(no overwrite; reconcile by hand)"]
```

Recovery: bring the change into the monorepo properly — open a mirror PR and label it
`import-to-monorepo` (§4), or apply the equivalent edit in the monorepo subtree — then re-run the
export.

> [!NOTE]
> **There is no drift-check workflow.** `copybara-drift-check.yaml` existed under the bidirectional
> model as a 30-minute backstop against silent divergence and was removed at the one-way cutover.
> The pre-check above is the guard now; it fails *before* any write rather than detecting damage
> afterwards. Older docs and workflow comments referring to a drift check are stale.

---

## 8. Routine maintenance (step by step)

### 8a. Re-run a sync manually
Every caller workflow exposes `workflow_dispatch` with a `copybara-options` input. Use the
**per-component** file name:

```bash
# Export (normal), e.g. devx:
gh workflow run copybara-export-devx.yaml -R VitruvianSoftware/vitruvian-core --ref main
# Import: ONE workflow for every component; it polls all mirrors for labelled PRs.
# Run it to pick up a just-labelled PR without waiting for the hourly cycle.
gh workflow run copybara-import-pr.yaml -R VitruvianSoftware/vitruvian-core --ref main
```

### 8b. Seed a fresh component baseline (first-ever export)
> **A mirror `sync.go` creates seeds itself.** Such a mirror starts as one `AutoInit` commit with no
> `MONOREPO_REV_ID`. When its first export fails for want of a baseline, `//tools/copybara/sync`
> sees exactly that (it reads the mirror's `main` with the deploy key: one commit, no label) and
> runs the export once more with `--force --init-history`. Nobody dispatches anything. It never
> does this to a mirror with more than one commit or with the label anywhere on `main`: there a
> missing baseline is a fault to look at, and the export fails as before. The recipe below is for
> those cases, and for a mirror created some other way.
>
> This recipe is for components with an import path (`ITERATIVE`). An **export-only mirror in
> `SQUASH` mode seeds itself**: the first push runs with the caller's default
> `--force --ignore-noop` and lands one "Project import generated by Copybara." commit on top of the
> mirror's existing history. No marker commit and no `--init-history`. Observed once, on
> `site-vitruviansoftware-dev` (2026-10-09, export run 37976052236, mirror commit `45a690268`); see §8f.

A brand-new destination has **no rev-id baseline**, so a normal run errors with
`Previous revision label <LABEL> could not be found … --last-rev or --init-history were not passed`.
**`--force` alone is NOT enough** — Copybara needs `--init-history`, and the baseline is anchored by
a **real migration** (a commit that touches managed paths). If the two repos are already
byte-identical the seed no-ops and stamps nothing, so seeding needs a transient diff:

```bash
COMP=devx   # the component
# 1. Add a transient marker in the monorepo (skip CI so the export doesn't auto-fire un-seeded):
#    echo seed > $COMP/.copybara-seed ; git commit -m "seed [skip ci]" ; git push
# 2. Seed the export — a SQUASH "Project import" commit on the mirror anchors MONOREPO_REV_ID:
gh workflow run copybara-export-$COMP.yaml --ref main \
  -f copybara-options="--force --squash --init-history --ignore-noop"
# 3. Remove the marker in the MONOREPO and let the normal export fan the removal out.
```
After the seed, a **normal** `--ignore-noop` export finds the baseline and no-ops. A `--force` run
always skips the conflict pre-check.

> Only the **export** baseline is seeded. `import_pr_<comp>` runs in `CHANGE_REQUEST` mode against a
> specific PR and needs no rev-id baseline of its own. (The old two-sided seed recipe — export seed,
> then an ITERATIVE import seed pinned with `--last-rev` — applied to the retired push-to-`main`
> import and is no longer needed.)

### 8c. Watch / debug a run
```bash
gh run list   -R VitruvianSoftware/vitruvian-core --workflow=copybara-export.yaml --limit 5
gh run view  <id> -R VitruvianSoftware/vitruvian-core --log-failed
```

### 8d. Rotate the deploy key (via Pulumi)
The key lives in Pulumi state. Changing the generated key is **ForceNew** on the deploy key, so it
rotates the keypair + updates the secret. From `infrastructure/pulumi/`:
```bash
export GITHUB_OWNER=VitruvianSoftware GITHUB_TOKEN="$(gh auth token)"
pulumi preview --stack dev   # confirm only the deploy key + secret change
pulumi up --stack dev
```

> [!WARNING]
> The `pulumi up` above is what the pipeline runs. Do not run it from a checkout: `repo-config` is a
> GitHub stack, so it applies through CI only (`AGENTS.md`, "Applying infrastructure"). The apply is
> `_repo-config-apply.yaml`, on merge to `main` or by `workflow_dispatch`, and it takes no input to
> replace a resource, so **a plain re-apply keeps the existing key**.
>
> **Pipeline rotation pattern (used when moving `vitruvian-code` off its `nexus-agent` redirect):**
> `tls.NewPrivateKey` in `sync.go` is named `<StandaloneRepo>-sync-key` without aliasing an older
> logical key name. Changing that `tls.PrivateKey` logical name creates a fresh ED25519 key pair
> first, replaces the `ForceNew` `RepositoryDeployKey` create-before-delete without colliding with
> the still-present old key on GitHub (`422 key is already in use`), updates `<COMP>_SYNC_SSH_KEY`
> in `vitruvian-core` with the matching private half in the same apply, and deletes the retired
> `tls.PrivateKey` from state last. Meanwhile `ActionsSecret` `repository` inputs update in place,
> and an adopted mirror renamed in place keeps its `Adopt` block and original `ImportID` (e.g.
> `"nexus-agent"`) so Pulumi neither deletes nor re-imports the protected `Repository` resource.

> **Renaming a mirror in place (no repository is ever deleted).** A repository is renamed by
> changing `StandaloneRepo` in `sync.go`, never by hand and never through the API.
> - A mirror `repo-config` creates (`CreateRepo`) records its old name in `LegacyRepo`. The Pulumi
>   resource keeps that name (`repoResourceName`), so only the `Name` argument changes and the
>   provider renames the repository in place; releases, stars and tags come with it, and GitHub
>   redirects the old URL. A renamed repository is also `Protect`ed, so a change that planned a
>   replace or a delete would fail the update instead of removing it.
> - A mirror `repo-config` does not yet manage (as `devx`, `homelab` and `mcp-slack` were in #4651)
>   is adopted first with an `Adopt` block, at its live name. Pulumi fails an import that also
>   renames, so the rename is a second change, after the adoption has applied: it moves
>   `StandaloneRepo` and keeps the original `ImportID`.
> - Keep the logical `name`, the `<COMP>_*` secret names, the `*_REV_ID` label and the workflow file
>   names. Move `repo` in `copy.bara.sky`, `component:` in the export workflow, the `notify-ci-issues`
>   list, `sponsor-button-repos.txt`, the site data and the mirror's own links. The export workflow
>   name follows `repo` (`export_vitruvian_courier`), so update the list in
>   `copybara-config-smoketest.yaml` too, and give `conflict-precheck`'s `import_label` the old label.
> - Order: the `repo-config` apply on merge renames the repository and rotates its key. Exports wait
>   for it on their own (below), so they push to the new name with the new key.

### 8e. Rotate / replace the GitHub App private key
The App is a manual resource. Generate a new private key in the App settings. The program reads it
from the `SYNC_APP_PRIVATE_KEY` pipeline secret in CI (stack config `syncAppPrivateKey` is the local
fallback; §6). A re-apply writes the new value to every place it is placed: the `SYNC_APP_PRIVATE_KEY`
secrets on vitruvian-core and the `<COMP>_DISPATCH_APP_PRIVATE_KEY` secrets on the non-`OneWay`
mirrors. Apply through `Repo Config Apply` (merge, or `workflow_dispatch`), never a local `pulumi up`.
The config key this section used to name, `mcpSlackDispatchAppPrivateKey`, no longer exists in
`sync.go`.

### 8f. Onboard another component

The roster is the table in §0 and the `COMPONENTS` list in `copy.bara.sky`; this section does not
repeat it.

**Pick the shape first (§0).**
- **Export-only** when the project is developed and released from the monorepo and nothing flows
  back: a website, a library, a reference example. This is the default for new work.
- **One-way with PR-import** when outside contributors will open PRs on the mirror and you want
  them imported as monorepo PRs. See the variant at the end.

**Do it as two PRs, in this order.** The export workflow in the second PR needs the key from the
first. If the export reaches `main` before the key exists, it has nothing to push with.
**One PR is enough, because the first export restarts itself.** A run takes its secrets when it
is created, so a mirror key the apply writes after the push is missing from that push's export
run. That gave Wand's first export (run 44252366231, 2026-11-18) and Mini Party's (run
44477286297, 2026-11-19) an empty key: `Load key "/root/.ssh/id_rsa": invalid format`, then
`Permission denied (publickey)`. Their export jobs started 24 and 6 minutes after the key was
written, so waiting longer does not help; Wand's re-run, a new attempt, got the key.

So when a push changes `infrastructure/pulumi/platform/repo-config/`, `await-repo-config` waits for
the apply (by polling that push's own apply run until it completes: GitHub's run list can miss a run
created seconds earlier, which restarted the vitruvian-party rename's export too soon on 2026-11-20),
then starts a fresh run of the same export with `workflow_dispatch` on `main` (step 3 of
`_await-repo-config.yaml`). That run is created after the key exists. The original run skips its
`export` job. A dispatched run never restarts, so it cannot loop. The two-PR order below still
works, and avoids the extra run.

#### PR 1: the key

1. **`sync.go`** (`infrastructure/pulumi/platform/repo-config/internal/copybara_sync/`). Append to
   `syncedProjects`: `Name`, `StandaloneRepo`, `OneWay: true`.
   - `CreateRepo: true` and `Description` if the repo does not exist yet. Otherwise it must already
     exist; this setup does not create repos by default.
   - `UnprotectedMirror: true` if the repo's `main` has **no** branch protection today. Check with
     `gh api repos/VitruvianSoftware/<repo>/branches/main/protection`; a 404 means none. The apply
     adopts an existing protection with `pulumi.Import`, and importing one that does not exist fails
     the **whole** update, including every other mirror's resources.
   - Do **not** set `<comp>DispatchApp*` config. That belonged to the retired import-back dispatch and
     nothing reads it now.
2. **Merge it.** `Repo Config Apply` runs on push to `main` for anything under
   `infrastructure/pulumi/platform/repo-config/**` (when `REPO_CONFIG_AUTO_APPLY` is `true`;
   otherwise dispatch it). Never run `pulumi up` from a checkout.
3. **Confirm it landed**, with `<COMP>` the name uppercased and `-` turned into `_`:
   - `gh api repos/VitruvianSoftware/<repo>/keys` shows a deploy key titled `copybara-sync (write)`,
     not read-only.
   - `gh secret list -R VitruvianSoftware/vitruvian-core` shows `<COMP>_SYNC_SSH_KEY`.
   - `main` on the mirror now requires a pull request. The key still pushes: deploy keys bypass the
     rule while "include administrators" is off.

#### PR 2: the subtree and its export

4. **Copy the files in** under `apps/<kind>/<name>/`. **History is not replayed.** `main` accepts
   squash merges only (`CONTRIBUTING.md` §4.1), so a merge of unrelated history cannot land. The old
   commits stay in the standalone repo, which keeps them as the mirror. Put the source commit SHA in
   your commit message. Leave local tool state behind (`.agent/`, `.cursor`, `.bundle/`). The graft
   in `docs/archive/planning/2026-07-05-pulumi-library-monorepo-migration.md` only worked while merge
   commits were allowed.
5. **`copy.bara.sky`**: add a `COMPONENTS` entry.
   - `name`: the **mirror repo's** name. The comment above the list says "subfolder name", which is
     only true when there is no `subtree`.
   - `repo`, `subtree` (the monorepo path), `standalone_rev_id` (`<COMP>_REV_ID`).
   - `mode: "SQUASH"` and `export_only: True`.
   - `standalone_only`: files that exist **only** on the mirror. List them, or the export deletes
     them. `[]` is normal for export-only.
   - `**/BUILD` and `<subtree>/infra/**` are excluded automatically.
6. **Export caller**: `.github/workflows/copybara-export-<repo>.yaml`. Copy an export-only one
   (`copybara-export-site-vitruviansoftware-dev.yaml`). Set `paths` to the subtree **and**
   `tools/copybara/copy.bara.sky`, `component`, and the `<COMP>_SYNC_SSH_KEY` secret. No import caller
   is needed.
7. **The steps that are easy to miss.** Nothing fails when you skip most of these.
   - Add `export_<repo with - as _>` to the `for wf in` list in `copybara-config-smoketest.yaml`.
   - Add `VitruvianSoftware/<repo>` to `MIRRORS` in `notify-ci-issues.yaml`, or a failing mirror
     raises no alert. (Conformance now fails if either list is missing a component.)
   - A `.github/CODEOWNERS` line for the subtree.
   - The subtree's own `catalog-info.yaml`, with `metadata.name` equal to the **folder** name, and a
     target for it in the root `catalog-info.yaml`.
   - An entry in `tools/license/BUILD` `_IGNORE_GLOBS` if the files cannot carry a licence header
     (a Jekyll page must start with its front matter).
8. **The steps CI tells you about**, each with the exact fix in its message: a Dependabot
   `directories:` entry for a nested `.github/workflows`; a `BUILD` file declaring the app boundary;
   `osv-scan` on any lockfile you import (bump what it flags); the formatter rewriting imported
   JavaScript (exempt vendored files in `.gitattributes`).
9. **Seed and check.** Merging PR 2 triggers the export. An export-only `SQUASH` mirror seeds itself
   (§8b). Confirm: the mirror's newest commit message ends `MONOREPO_REV_ID: <merge sha>` and the
   mirror matches the subtree.
10. **If the mirror is also the publisher** (GitHub Pages, a release, npm): the export push is the
    trigger. A green export means the change reached the mirror. It does **not** mean it is live;
    check the thing itself.

    **GitHub Pages and the custom domain belong to the mirror repo, not the monorepo.** Moving the
    source here changes none of it. `sync.go` does not create any of it either; it is set up with the
    `devx sites` command (`apps/cli/vitruvian-devx/cmd/sites.go`):
    - `devx sites init --domain <zone>` enables workflow-based Pages on the repo and creates a
      Cloudflare CNAME (DNS-only) for `<name>.<zone>` pointing at `<org>.github.io`.
    - `devx sites verify` creates the org-level `_github-pages-challenge-<Org>` TXT record that GitHub
      uses to verify the domain.
    - `devx sites status` shows the Pages and certificate state.

    To see the live state without the tool: `gh api repos/VitruvianSoftware/<repo>/pages` returns the
    custom domain (`cname`), `build_type`, `protected_domain_state` and the certificate. For
    `site-vitruviansoftware-dev` on 2026-10-10 that was `vitruviansoftware.dev`, `workflow`,
    `verified`, certificate approved. The zone is on Cloudflare. The apex is **one CNAME record**,
    `vitruviansoftware.dev` to `vitruviansoftware.github.io`, DNS-only. Cloudflare flattens it, so a
    resolver sees GitHub's four A and four AAAA Pages addresses, but the zone itself holds **no A or
    AAAA records**. GitHub routes by the custom domain, not by the CNAME target. (It pointed at
    another account's hostname, `bluecentre.github.io`, until 2026-10-12.) The apex CNAME, the
    `_github-pages-challenge-VitruvianSoftware` TXT record and the Pages setting were created by hand,
    before this repo had Pulumi. Since 2026-10-12 `repo-config` manages them (`internal/site_domain`,
    switched on by the `SITE_DOMAIN_MANAGED` repo variable, which is declared in `pipelineGates`). They
    are imported and protected, so change them through `repo-config`, not the Cloudflare dashboard;
    a dashboard edit shows as drift on the next apply. A lost record comes back with a re-apply.
    The zone's other writers are listed in `docs/engineering/domain-zone-conventions.md`.

#### Variant: one-way with PR-import

Same two PRs, with these differences:
- `is_one_way: True` instead of `export_only: True`, and leave `mode` at the default `ITERATIVE`
  (§5). `import_pr_<comp>` is generated for you.
- The mirror needs the `import-to-monorepo` label; the poll fails fast if it is missing. For a
  mirror `sync.go` creates (`CreateRepo`), set `ImportLabel: true` and the apply creates it
  (`catalog-userkit` does). For an older mirror, create it by hand.
- Add the repo to the `component:` matrix and the `only-component` list in
  `copybara-import-pr.yaml`, and to the allowlist in `copybara-import-pr-close.yaml`.
- A `CreateRepo` mirror starts with one commit (`AutoInit`), so its first export needs
  `--init-history`. The sync tool adds it itself, once, when it finds the mirror in that state
  (§8b), so merging PR 2 seeds the mirror. Exports after that run on their own.
- If the mirror carries a `sync-to-monorepo.yaml` (historically), list it in `standalone_only`.
  It **must pass the mirror's own CI**, which enforces the MIT header (§12), so header it before
  pushing: `addlicense -c "VitruvianSoftware" -l mit .github/workflows/sync-to-monorepo.yaml`.
  The monorepo's CI never sees this file, so a missing header only shows as a red run on the
  mirror's `main`.
- Confirm the seed: the mirror's newest commit carries `MONOREPO_REV_ID` (§8b).

### 8g. Release, distribution & migration invariants

Migrating or mirroring a standalone repo into the monorepo introduces several downstream
invariants across releases, downloads, and documentation:

1. **The Monorepo "Single Latest Release" Constraint & Vanity Endpoints:**
   - Standalone repos represent a single product, so GitHub natively resolves `/releases/latest`
     and `/releases/latest/download/<asset>`.
   - In a multi-component monorepo, releases use prefix-namespaced tags (e.g. `vitruvian-v*`,
     `vitruvian-deck-v*`). GitHub supports only **one global `latest` release tag** repo-wide, so
     `/releases/latest` cannot route to multiple independent monorepo components.
   - For downloadable apps (DMGs, binaries, zip packages), provide permanent vanity redirect
     endpoints on `vitruviansoftware.dev` (e.g. `/downloads/latest/<component>.dmg` using HTML
     meta-refresh / JavaScript redirect) rather than linking directly to version-pinned GitHub
     release assets in documentation.

2. **GitHub Releases Search Tokenization Quirks:**
   - When linking users to a component's historical release list on GitHub, avoid hyphenated
     prefix queries like `/releases?q=<comp>-v` (e.g., `?q=vitruvian-v`).
   - GitHub's full-text search tokenizer treats punctuation and hyphens as word delimiters,
     causing queries with trailing hyphens or sub-tokens to return zero search results. Use the
     alphanumeric product stem (e.g., `?q=vitruvian`).

3. **Subtree Path Divergence in Source Links:**
   - Standalone documentation and packages link to `github.com/VitruvianSoftware/<comp>`.
   - Once mirrored or migrated, all external links (in site catalogs, `_data/downloads.yml`,
     READMEs, and blog posts) must be audited and updated to point to the canonical monorepo
     subtree path: `github.com/VitruvianSoftware/vitruvian-core/tree/main/<path>`.

4. **Root `.gitignore` Collisions with Component Tooling:**
   - Support scripts and automation tools for a component must avoid directory names that collide
     with root `.gitignore` patterns. For example, placing tools in `tools/site/` was silently
     ignored by git due to an existing `.gitignore:site/` rule intended for Jekyll build output.
     Place tools in distinct paths (e.g. `tools/sync-downloads/`).

5. **Automated Catalog Synchronization (`tools/sync-downloads`):**
   - In a hybrid ecosystem where some components are standalone and others are monorepo
     subtrees, download catalogs (`_data/downloads.yml`) inevitably desynchronize on new releases.
   - Wire any new downloadable component into `sync_catalog` in `tools/sync-downloads/src/sync.rs`
     (Bazel target `//tools/sync-downloads:sync_downloads`) and the daily sync workflow
     (`.github/workflows/site-sync-downloads.yaml`) to automate version, size, and URL updates.

---

## 9. Troubleshooting

| Symptom (in the run log) | Cause | Fix |
|---|---|---|
| `Cannot find last imported revision … <LABEL> could not be found` | Destination has no rev-id baseline yet | A mirror still at its single `AutoInit` commit seeds itself on that run (§8b); otherwise seed once with `--init-history --force` (§8b) |
| `Load key "/root/.ssh/id_rsa": invalid format` → `Permission denied (publickey)` | SSH key lost its trailing newline | We run the image directly and write the key with a guaranteed `\n` — do **not** switch to `olivr/copybara-action` (it trims the newline via `core.getInput`) |
| `Permission denied (publickey)` at the push step, right after a `repo-config` change | The export started before Repo Config Apply rotated the key, so it held the old one. each caller's `await-repo-config` job now prevents this; if it recurs, check that job ran and waited | Re-run the export (`workflow_dispatch`) now that the apply is done |
| A genuine change silently doesn't sync; export "succeeds" as NO_OP | Skip-guard over-fired (only possible in `SQUASH`, so only a component with an import path) | Ensure `mode = "ITERATIVE"` in `copy.bara.sky` (§5) |
| Export pushes but the standalone loses `package-lock.json` / the dispatch workflow; or import deletes a gazelle `BUILD` | Missing context-file exclude | Confirm the `glob(..., exclude=[…])` lists in `copy.bara.sky` (see below) |
| Export refuses with a red pre-check annotation | Someone pushed directly to the mirror, bypassing the PR gate | Bring the change in via a labelled mirror PR (§4), then re-run the export (§7) |
| A labelled mirror PR never appears as a monorepo PR | Label applied after the poll window, or the `import-to-monorepo` label is missing on the mirror | Wait one cycle or dispatch `copybara-import-pr.yaml` manually (§8a); create the label if absent |
| A **mirror's own** `main` CI is red (lint / license header) on a fanned-out commit, while the monorepo is green | A file the sync added or changed doesn't meet *that mirror's* conventions. The mirror runs its own CI on every fanned-out commit; the monorepo CI doesn't cover it. | Make the file satisfy the standalone's check. **Standalone-only** files (e.g. `sync-to-monorepo.yaml`) → fix on the standalone directly (they aren't synced). **Synced** files → fix in the monorepo subtree; the export fans the fix out. (Real case: the dispatch workflow lacked devx's MIT header — fixed via `addlicense`.) |

**Diff the component across both repos:**
```bash
gh api repos/VitruvianSoftware/vitruvian-core/contents/apps/mcp/vitruvian-slack-mcp/<file>?ref=main --jq .content | base64 -d
gh api repos/VitruvianSoftware/vitruvian-slack-mcp/contents/<file>?ref=main --jq .content | base64 -d
```

**Context files that must NOT cross the boundary** (already configured in `copy.bara.sky`):
- export keeps each standalone's `.github/workflows/sync-to-monorepo.yaml` (and `package-lock.json`
  for npm components: mcp-slack, vitruvian-code);
- both directions keep the monorepo-only gazelle `**/BUILD` files (devx alone has 57).

---

## 10. Why the unusual choices (so you don't "fix" them and break it)

- **Direct `docker run`, not `olivr/copybara-action`** — the action trims the SSH key's trailing
  newline. We pin the image by digest and manage auth ourselves.
- **`experimental_custom_rev_id` (not `custom_rev_id`)** and `_REV_ID` label format — required by the
  pinned 2023 image. On a newer Copybara you'd rename to `custom_rev_id` (the `_REV_ID` labels still
  work).
- **`ITERATIVE` mode** — mandatory (see §5).
- **GitHub App for the dispatch (not a PAT)** — org-managed, rotatable, least-privilege.
- **One shared import workflow, not per-component callers.** Imports are `CHANGE_REQUEST` PRs, not
  pushes to `main`, so the push-race that forced per-component import concurrency groups + retries
  under the bidirectional model no longer exists. (That retry logic lived in the deleted
  `_copybara-import.yaml`; a *shared* concurrency group had to be avoided back then because GitHub
  cancels intermediate pending runs in a group, which silently dropped a component's import.)
- **A label as the approval gate.** Import requires a maintainer to apply `import-to-monorepo` on
  the mirror PR — a human decision in the mirror's own UI, with no extra tooling to run.

### Pending hardening — mirror the Copybara image to GHCR
The sync pulls `olivr/copybara@sha256:…` from Docker Hub on every run. To remove that external
dependency, mirror the pinned digest to `ghcr.io/vitruviansoftware/copybara` and repin. **This needs
a token with `write:packages`** (the day-to-day automation token only has `repo`/`workflow`), so it
is an operator hand-off:
```bash
# With a PAT that has write:packages:
echo "$GHCR_PAT" | docker login ghcr.io -u <user> --password-stdin
docker pull  olivr/copybara@sha256:87e2e9089344e64693faebb2ee0ed33b8797358c0420b0fa98325ca611e98679
docker tag   olivr/copybara@sha256:87e2e90… ghcr.io/vitruviansoftware/copybara:2023-01-olivr
docker push  ghcr.io/vitruviansoftware/copybara:2023-01-olivr        # note the resulting GHCR digest
# Make the package public (simplest — it's a public-image mirror) OR add `packages: read` +
# `docker login ghcr.io` to the reusables. Then repin BOTH _copybara-{export,import}.yaml to
# ghcr.io/vitruviansoftware/copybara@sha256:<ghcr-digest> and re-run a sync to validate.
```
Do **not** repin the workflows before the GHCR image exists — every sync would fail pulling a
missing image.

---

## 11. Dependency updates (Dependabot)

Dependabot is **centralized in the monorepo** but split by what it can actually scan, then fanned out
to the standalones via the export. You manage every component's Dependabot config from here.

### Split model (who owns which ecosystem)
- **The monorepo owns** `gomod` (devx, homelab) **+** root `github-actions` — these live in
  `.github/dependabot.yml` and are scanned in-tree.
- **Each component's OWN workflow action pins** (e.g. its `sync-to-monorepo.yaml`) and **npm** are
  updated **per-standalone** — Dependabot can't scan a *subtree's* workflows from the monorepo, so
  those updates have to run where the workflow is the repo root.
- But the **standalone Dependabot configs still live here:** each is committed at
  `<comp>/.github/dependabot.yml` in the monorepo and **fans out via the export** to the standalone,
  where Dependabot then runs against it. **To add or adjust a standalone's Dependabot config, edit
  `<comp>/.github/dependabot.yml` in the monorepo** — the export does the rest. (See §8f when
  onboarding a new component.)

### Pipeline (a monorepo Go bump, end to end)
1. A monorepo Dependabot **Go PR** opens (e.g. a `apps/cli/vitruvian-devx/go.mod` bump).
2. [`dependabot-bazel-reconcile.yaml`](../../.github/workflows/dependabot-bazel-reconcile.yaml) runs
   `bazel mod tidy` + `bazel run //:gazelle` and **commits any fix to the PR branch via the App
   token** — which **re-triggers CI** (a bot's own `GITHUB_TOKEN` push wouldn't). Version-only bumps
   reconcile to a **no-op**.
3. **CI** (`bazel build` / `bazel test`) runs on the PR.
4. After CI succeeds, [`dependabot-auto-merge.yaml`](../../.github/workflows/dependabot-auto-merge.yaml)
   (triggered on **`workflow_run`** after `CI`) does a **direct merge** of **minor/patch** PRs **via
   the App token**, so the merge is **App-attributed**. Minor/patch is detected from the Dependabot
   **branch name** (our gomod/actions groups are `*-minor-patch`, so qualifying PRs land on
   `…/go-minor-patch-*` / `…/actions-minor-patch-*` branches); major bumps come on individual
   branches and never match. *(A direct `workflow_run` merge rather than `gh pr merge --auto` because
   the VitruvianSoftware org disables repo-level auto-merge.)*
5. The merge push triggers **`copybara-export-<comp>`**, which **fans the change out** to the
   standalone (same export flow as §3).
6. If a merge ever fails to fan out, the failure surfaces as a **red `copybara-export-<comp>` run**
   on `main`. (The 30-minute `copybara-drift-check` that used to backstop this was removed with the
   bidirectional model — see §7.)

> **Major bumps are NOT auto-merged.** Review, **reconcile by hand if CI is red**, then merge
> manually. A normal **user** merge is **user-attributed**, so it **still triggers the export** and
> fans out — only `GITHUB_TOKEN`-attributed pushes are inert.

```mermaid
flowchart TD
    DB["Dependabot PR in monorepo (apps/cli/vitruvian-devx/go.mod minor bump)"] --> RC["reconcile: bazel mod tidy + gazelle,<br/>commit via App token (re-triggers CI)"]
    RC --> CI{"CI green?"}
    CI -- "no" --> H["human review"]
    CI -- "yes" --> AM{"minor/patch?"}
    AM -- "major" --> H
    AM -- "yes" --> M["auto-merge via App token"]
    M --> EX["copybara-export-&lt;comp&gt; → fan out"]
    EX -. "if it ever fails" .-> DR["red copybara-export-&lt;comp&gt; run on main"]
```

### App permissions (prerequisite for auto-merge)
The reused `vitruvian-copybara-sync` App (App ID 3863936) needs **Pull requests: write** — to merge —
in addition to its **Contents: write** (export push + reconcile commit). If auto-merge fails with
`Resource not accessible by integration (repository.pullRequest)`, the App is missing Pull requests:
write: grant it in the App's settings and **re-approve** the new permission on the vitruvian-core
installation. (Auto-merge stays inert until this is granted; the rest of the sync is unaffected.)

### Secrets
`SYNC_APP_ID` / `SYNC_APP_PRIVATE_KEY` exist on **vitruvian-core** as **both** a **Dependabot secret**
(so Dependabot-triggered runs — e.g. the reconcile — can read them) **and** an **Actions secret** (so
the `workflow_run` auto-merge, which runs in the default-branch context, can read them). Both are
provisioned by Pulumi (`internal/copybara_sync/sync.go` inside `repo-config`).

### Invariant that keeps the reconcile safe
`bazel run //:gazelle` is kept a **no-op on `main`** — the root `BUILD` carries
`# gazelle:exclude infrastructure`. That is what makes the reconcile step's `git add -A` safe: gazelle
never rewrites unrelated `BUILD` files into the PR, so the only thing committed back is the genuine
dependency reconciliation.

---

## 12. License headers (addlicense)

Every hand-authored file in the monorepo (and therefore every standalone, since headers fan out via
the export) carries the MIT header `Copyright (c) <year> VitruvianSoftware`. It is enforced in **two
places**, both `addlicense@v1.2.0` with `-c "VitruvianSoftware" -l mit`:

- **Monorepo `CI` → `license-check` (shift-left).** Runs over the **whole repo** so a missing header
  is caught on the PR, *before* fan-out. The binary lands in `GOPATH/bin` (not on the runner PATH), so
  it's invoked as `"$(go env GOPATH)/bin/addlicense"`.
- **Each standalone's OWN CI.** devx checks in its `lint` job; homelab and mcp-slack each have a
  `license-check` job; vitruvian-code (which had no CI) gets a dedicated `license-check.yml`. This is the
  only check that covers **standalone-only** files (e.g. `sync-to-monorepo.yaml`) the monorepo never sees.

**Generated / tool-managed files are NEVER headered** — addlicense would fight their regeneration
(e.g. gazelle rewrites a headered `BUILD` back without the header → the check reddens next run). The
monorepo whole-repo check ignores them:

```
-ignore "**/BUILD" -ignore "**/BUILD.bazel"
-ignore "**/docs/**" -ignore "**/internal/scaffold/templates/**"
-ignore "pnpm-lock.yaml" -ignore "**/package-lock.json" -ignore "**/Cargo.lock" -ignore "MODULE.bazel.lock"
-ignore "**/gazelle_python.yaml" -ignore "**/*-baseline.xml" -ignore "**/.release-please-manifest.json"
-ignore "bazel-*/**" -ignore "**/node_modules/**" -ignore "**/*.venv/**" -ignore ".git/**"
```

Per-standalone ignore sets (no `**/BUILD` — standalones have no Bazel files):

| Component | Ignores |
|---|---|
| devx | `docs/**`, `internal/scaffold/templates/**` |
| homelab | *(none)* |
| mcp-slack | `package-lock.json`, `node_modules/**` |
| vitruvian-code | `package-lock.json`, `node_modules/**`, `.release-please-manifest.json` |

**Bulk-header many files:** run add-mode (drop `-check`) from the repo root with the monorepo ignore
list, then confirm `bazel run //:gazelle` is still a no-op and `git status` shows no generated file
touched **before** committing. Headers fan out like any other content change.

---

*Bidirectional pilot design + decision history (superseded — retained as the record of why one-way
won): [`docs/planning/2026-05-25-copybara-bidi-sync-design.md`](../archive/planning/2026-05-25-copybara-bidi-sync-design.md)
and [`…-plan.md`](../archive/planning/2026-05-25-copybara-bidi-sync-plan.md) (see its `## Outcome`).
One-way cutovers: [`copybara-devx-oneway-cutover.md`](../archive/copybara/copybara-devx-oneway-cutover.md) ·
[`copybara-pulumi-oneway-cutover.md`](../archive/copybara/copybara-pulumi-oneway-cutover.md).*
