# SOP: Rotating secrets & API keys

Standard operating procedure for rotating the credentials this repo depends on —
primarily the **BuildBuddy RBE API key**, but the same mechanics apply to the
other GitHub Actions secrets listed below.

## When to rotate

- **Suspected exposure** — the secret showed up in a log, screenshot, chat
  message, committed file, or was handled insecurely. Rotate immediately.
- **Offboarding** — someone with access to the secret (or its source account)
  leaves.
- **Schedule** — on a regular cadence (e.g. quarterly) as hygiene.

## This repo's secrets

List them with `gh secret list -R VitruvianSoftware/vitruvian-core`:

| Secret | Purpose | Source of truth |
|---|---|---|
| `BUILDBUDDY_API_KEY` | RBE: authenticates Bazel to BuildBuddy (remote execution + cache + BES) | BuildBuddy → Org API keys |
| `PULUMI_ACCESS_TOKEN` | CI's login to Pulumi Cloud (state) | Pulumi Cloud — rotate with `bazel run //tools/pulumi:rotate-access-token`, then `-- --cleanup` once a Pulumi CI run is green |
| `SYNC_APP_ID`, `SYNC_APP_PRIVATE_KEY` | Copybara sync dispatch (GitHub App) | the GitHub App's settings — store with `bazel run //tools/github-app-key -- copybara-sync` |
| `RENOVATE_APP_PRIVATE_KEY` | Renovate's own identity (GitHub App `vitruvian-renovate`; must never be a merge-queue bypass actor) | the GitHub App's settings — store with `bazel run //tools/github-app-key -- renovate` |
| `NTFY_GITHUB_ACTIONS_PASSWORD` | CI's login to self-hosted ntfy (notify-ci-issues) | the ntfy server — rotate with `bazel run //tools/gitops:ntfy-rotate-ci-password` (one step, nobody sees the value) |
| `PAGERDUTY_CI_ROUTING_KEY` | Events API v2 key notify-ci-issues opens PagerDuty incidents with (the "CI / delivery" service) | the PagerDuty stack's `ciIntegrationKey` output, copied by `repo-config` (`pagerduty_environments.go`); nobody handles it. To rotate, replace the service's integration in `infrastructure/pulumi/platform/pagerduty`, let its delivery apply, then run the Repo Config Apply workflow |
| `OTEL_GITHUB_WEBHOOK_SECRET` | Signs GitHub's CI webhook deliveries to the CI collector | generated — rotate with `bazel run //tools/gitops:rotate-github-otel-webhook-secret`, then **in order**: merge the sealed-file PR and let Argo CD sync; `kubectl -n cicd-telemetry rollout restart deploy/github-actions-collector` (it reads the secret at start); run the Repo Config Apply workflow (updates the webhook); redeliver any failed deliveries from the webhook's log. Between the restart and the apply, deliveries fail with 400 and GitHub does not retry them |
| `RELAY_GITHUB_WEBHOOK_SECRET` | Signs GitHub's finished-run and release deliveries to the relay (status pushes) | generated — rotate with `bazel run //tools/gitops:rotate-relay-github-webhook-secret`, then **in order**: merge the sealed-file PR and let Argo CD sync; `kubectl -n relay rollout restart deploy/vitruvian-relay` (it reads the secret at start); run the Repo Config Apply workflow (updates the webhook); redeliver any failed deliveries from the webhook's log. Between the restart and the apply, the relay refuses deliveries with 401 |
| `DNS_CLOUDFLARE_API_TOKEN` | Cloudflare token for the website's custom-domain records (`repo-config`, `internal/site_domain`). DNS:Edit and Zone:Read on the `vitruviansoftware.dev` zone **only**; the zone also carries the Workspace mail records | Cloudflare dashboard, API Tokens. The value is kept in Bitwarden item `vitruvian-core/cloudflare-dns-token`. Store it with `bw get item vitruvian-core/cloudflare-dns-token \| jq -j '.fields[]\|select(.name=="CLOUDFLARE_API_TOKEN").value' \| gh secret set DNS_CLOUDFLARE_API_TOKEN -R VitruvianSoftware/vitruvian-core` (the value never prints) |
| `DEVX_SYNC_SSH_KEY`, `HOMELAB_SYNC_SSH_KEY`, `MCP_SLACK_SYNC_SSH_KEY`, `NEXUS_AGENT_SYNC_SSH_KEY` <!-- legacy name: Copybara deploy key secret for vitruvian-code --> | Copybara per-component deploy keys | each component's standalone-repo deploy keys |

The detailed steps below are for `BUILDBUDDY_API_KEY`. For the others, only **how
you create the new credential** differs (see each source of truth) — the
**update → verify → revoke** mechanics are identical.

---

## Rotating `BUILDBUDDY_API_KEY`

### Where the key lives (everything you must update)

| Location | Holds the key? | In git? |
|---|---|---|
| BuildBuddy org → Org API keys | source of truth | — |
| `BUILDBUDDY_API_KEY` GitHub Actions repo secret | yes (encrypted) | no |
| each developer's `user.bazelrc` | yes (`--remote_header` / `--bes_header`) | **no — git-ignored** |
| `tools/remote.bazelrc` | **no** — endpoints/platform only | yes (committed; safe — no secret) |

### Steps

**1. Create the new key** (BuildBuddy — requires **org admin**)
- <https://app.buildbuddy.io> → **Settings → Org API keys → Create new API key**.
- Name it (e.g. `vitruvian-core-rbe`) and grant the capabilities RBE needs
  (**Cache** + **Remote execution**).
- Copy the value — BuildBuddy shows it **once**. Keep it out of chat, logs, and
  screenshots.

**2. Update the CI secret** — pipe via stdin so the key never lands in shell
history or a process listing:
```sh
printf '%s' '<NEW_KEY>' | gh secret set BUILDBUDDY_API_KEY -R VitruvianSoftware/vitruvian-core
```
(Or via the UI: repo → **Settings → Secrets and variables → Actions →
`BUILDBUDDY_API_KEY` → Update**.)

**3. Update local dev config** — each developer who builds with `--config=remote`
locally rewrites the key in their git-ignored `user.bazelrc`. Easiest is to
re-run the helper (it replaces the prior key line idempotently):
```sh
bazel run //tools/remote:setup -- --provider buildbuddy --no-ci
# paste the new key at the hidden prompt (or `export BUILDBUDDY_API_KEY=...` first)
```
Never commit `user.bazelrc`.

> **Shortcut:** running the full helper *without* `--no-ci`
> (`bazel run //tools/remote:setup -- --provider buildbuddy`) does steps **2 and
> 3 together** — it rewrites your local `user.bazelrc` **and** re-sets the
> `BUILDBUDDY_API_KEY` CI secret via `gh` (needs `gh` authed + repo admin).

**4. Verify the new key works — _before_ revoking the old one:**
- **CI (authoritative):** re-run the latest `build-test` job (Actions → Re-run)
  or push a trivial commit. It should authenticate and stream to BuildBuddy —
  the job stays green and the build appears in the org's build history.
- **Local (optional, macOS-safe):**
  ```sh
  bazel build --config=remote --remote_executor= //apps/cli/vitruvian-devx/internal/multinode/lima:lima
  ```
  This runs the build locally but streams to BuildBuddy with the new key (cache +
  BES, no remote execution), so it works from a Mac and confirms auth + that a
  build shows up in the org. Full remote *execution* is verified by CI (Linux).

**5. Revoke the old key** — BuildBuddy → **Org API keys → (old key) → Delete**.
Do this only **after** step 4 passes, so in-flight builds aren't cut off.

### Security rules

- The key lives **only** in the git-ignored `user.bazelrc` and the GitHub Actions
  secret. `tools/remote.bazelrc` is committed but contains **no** secret
  (endpoints + exec platform only).
- Never commit the key; never paste it into chat, PRs, logs, or screenshots. If
  it is exposed, treat it as compromised and rotate immediately.
- The key is **org-scoped** — rotating affects everyone using it, so coordinate
  the swap (update the CI secret + ask devs to refresh `user.bazelrc`).

---

## Rotating the Copybara secrets (brief)

Same **create → update secret → verify → revoke** flow; only creation differs:

- **`*_SYNC_SSH_KEY`** — generate a new deploy key pair (`ssh-keygen`), add the
  **public** key to the component's standalone repo under **Settings → Deploy
  keys** (allow write), then
  `printf '%s' "$(cat newkey)" | gh secret set <NAME>_SYNC_SSH_KEY -R VitruvianSoftware/vitruvian-core`.
  Delete the old deploy key after a sync run succeeds.
- **GitHub App keys (`SYNC_APP_PRIVATE_KEY`, `RENOVATE_APP_PRIVATE_KEY`)** —
  click **Generate a private key** in the App's settings, then run
  `bazel run //tools/github-app-key -- <app>` (`--list` shows the Apps). It
  proves the downloaded key belongs to that App, checks the App is installed
  (and, for Renovate, is not a bypass actor), stores it over stdin, and offers
  to delete the `.pem`. To create a brand-new App the same way, add it to the
  tool's list and run it with `--create`: GitHub hands the key straight to the
  tool, so it never lands in `~/Downloads`. Verify a run that uses the App, then delete the OLD key
  in the App's settings. `SYNC_APP_PRIVATE_KEY` is also written by the Pulumi
  `repo_config/internal/copybara_sync` stack, but from this same CI secret, so
  the two agree.
