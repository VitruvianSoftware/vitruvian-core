# Relay Status Webhook

## Overview
Declares the GitHub webhook that tells the relay when a CI run or a release of
vitruvian-core finishes, so the relay can pass it on to signed-in agents (the
relay's `wait_for_status` and `recent_status` tools). Off until the stack config
`relayStatusWebhook` is `"true"`.

## Interface
- `[webhook.go:Args]`
- `[webhook.go:Manage]`

## Invariants
- Events are `workflow_run` and `release` only, JSON, TLS verified, to
  `https://relay.vitruviansoftware.dev/hooks/github`.
- With the switch on, the secret `RELAY_GITHUB_WEBHOOK_SECRET` is required: the
  run fails rather than deleting the live webhook.

## Side Effects
- None while off. On: one `github.RepositoryWebhook` on vitruvian-core.

## Turning it on, in order
1. `bazel run //tools/gitops:rotate-relay-github-webhook-secret` seals the
   secret for the relay and stores it as `RELAY_GITHUB_WEBHOOK_SECRET` (Actions
   and Dependabot stores). It never prints the secret.
2. Merge the sealed file, then set `statusHooks.enabled: true` in
   `gitops/argocd/platform/relay/values.yaml`.
3. Set `relayStatusWebhook: "true"` in `Pulumi.dev.yaml`; the Repo Config Apply
   workflow then creates the webhook.

## Verification
- Run: `bazel test //infrastructure/pulumi/platform/repo-config/...`
