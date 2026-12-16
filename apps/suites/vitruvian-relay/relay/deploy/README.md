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


# Deploying the relay

The relay runs on the homelab cluster, public at
`https://relay.vitruviansoftware.dev`.

- **Image:** `Dockerfile` here, built and pushed to
  `ghcr.io/vitruviansoftware/vitruvian-relay` by
  `.github/workflows/vitruvian-relay-image.yaml` on every push to `main` that
  touches the relay workspace or `packages/mcp-auth`. The run's
  summary prints the digest to pin.
- **Chart:** `chart/` (`vitruvian-relay`). It refuses to render without the
  image digest, the Zitadel ids and the role a person must hold. CI renders it
  with `tools/ci/chart-render/vitruvian-relay.values.yaml` (the real client
  ids, a placeholder digest): `bazel run //tools/ci:chart_render`.
- **Devices and call history** live in Postgres: the CloudNativePG cluster
  `relay-db` in the `relay` namespace (3 instances, nightly backups to MinIO;
  manifests in `gitops/argocd/platform/relay/`). The relay takes its connection
  string from the `relay-db-app` secret and checks the server's certificate
  against `relay-db-ca`. It creates its own tables at start. The relay keeps no
  content: the tables hold names, sizes, times and outcomes, never arguments or
  results.
- **Idle connections:** a `BackendTrafficPolicy` makes Envoy drop an idle
  upstream connection after 60 s, before the relay's own 75 s close.
  Cloudflare's tunnel talks to Envoy, not to the pod, so nothing else needs
  changing.

## Connecting Gemini

Gemini signs in through the relay's own sign-in (app sign-in, below), so a new
Gemini user or relay URL needs no Zitadel change. Claude's callback is fixed
and needs nothing either.

## Who may sign in

Access is by the Zitadel project role `relay-user` (`oidc.requiredRole`, passed
to the relay as `REQUIRED_ROLE`). It is the only check, so the chart refuses to
render without it: an empty role would admit every account in the instance.
`//tools/ci:chart_render` pins that refusal.

## App sign-in (Gemini with one URL), off until switched on

`appSignin.enabled` (default off) makes the relay an OAuth server for AI apps
that register themselves, so a person pastes one URL into Gemini and leaves the
client id and secret blank. It is wired in three places, all inert until the
switch is on, and turning it on is its own values PR
(`gitops/argocd/platform/relay/values.yaml`):

| What | Where |
|---|---|
| The Zitadel client the relay signs people in with | `relay-apps` in `zitadel-apps-relay` (`appsClientId` output). Created by CI on merge; the relay does not use it until the switch is on |
| The key the relay seals its sign-in state with | SealedSecret `relay-app-signin`, key `app-signin-key`, in `gitops/argocd/platform/sealed-secrets-manifests/` (not in this app's folder: the relay Argo project does not allow SealedSecret) |
| The chart | `appSignin.enabled`, `appSignin.secretName`, `appSignin.secretKey`, `oidc.appsClientId` |

With the switch on, the chart refuses to render unless `oidc.appsClientId` is set
**and** is also listed in `oidc.mcpClientIds` (the relay refuses to start
otherwise), the pod gets `APPS_CLIENT_ID` and `APP_SIGNIN_KEY`, and the HTTPRoute
also publishes `/oauth/`, `/mcp/app/` and `/.well-known/oauth-authorization-server`
(the protected-resource metadata for `/mcp/app/` is under the existing
`/.well-known/oauth-protected-resource` prefix). With it off, the render is
byte-for-byte what it was. The relay's dashboard then also shows the Gemini
address, and `vrelay login` prints it (the relay sends it back when a computer
registers, only when the feature is on).

The CI render values turn the switch on (with a placeholder client id) so the
templates and their refusals are tested; the live values do not copy that block
until the values PR.

### Turning app sign-in on, in order

1. **Merge** the change that adds app sign-in. Nothing is live yet: the switch
   is off, so the relay behaves as before.
2. **Confirm the `relay-app-signin` Secret exists** in the `relay` namespace
   (the SealedSecret is applied by Argo CD, and the controller must have
   unsealed it). The pod will not start with the switch on if it is missing.
3. **Apply the Zitadel client** (`relay-apps`, in the `zitadel-apps-relay`
   stack). CI does this on merge; check the `appsClientId` output exists before
   going on.
4. **Open the values PR** (`gitops/argocd/platform/relay/values.yaml`): turn
   `appSignin.enabled` on, set `oidc.appsClientId`, add the same id to
   `oidc.mcpClientIds`, and add its label (below).

The label is the key under `mcpClientLabels`. A label can name only one client
id, and the dashboard shows it next to the connection. Gemini signs in only
through the apps client (the direct Gemini clients were deleted in PR #5621),
so it carries the plain `Gemini` label:

```yaml
mcpClientLabels:
  Claude: "400571151425734985"
  Gemini: "<appsClientId>"
```

### Cutting off access

There is no per-app revoke yet. An Allow gives that Gemini account a token for
every computer on the person's account, so to cut access off:

- **Remove the computer** in the dashboard. It takes effect on the next
  request, and the app's refresh stops working. Removing one computer does not
  cut off the person's others.
- **Remove the person's `relay-user` role** in Zitadel. Refresh stops, but an
  access token already issued keeps working until it expires: the role travels
  inside the token, so it is not looked up again on each call.

See "Known limits" in
[the design](../../../../../docs/superpowers/specs/2026-11-22-relay-app-sign-in-design.md).

## The waitlist, off until switched on

The relay can host a public waitlist (`/waitlist`, and the admin page
`/admin/waitlist`; see [the relay README](../README.md#the-waitlist)). It is off
by default: with the three ids empty the chart renders exactly what it did
before and every waitlist route is a 404. Turning it on is its own values PR
(`gitops/argocd/platform/relay/values.yaml`), made after the owner approves.

| Value | Env var | Where it comes from |
|---|---|---|
| `oidc.waitlistClientId` | `WAITLIST_CLIENT_ID` | `waitlistClientId` output |
| `oidc.waitlistProjectId` | `WAITLIST_PROJECT_ID` | `waitlistProjectId` output |
| `oidc.waitlistOrgId` | `WAITLIST_ORG_ID` | `waitlistOrgId` output |
| `adminSubjects` (optional) | `ADMIN_SUBJECTS` | Zitadel user ids of the people who may open `/admin/waitlist`, comma-separated |

Read the three ids from the `zitadel-apps-relay` stack's outputs:

```
bazel run //infrastructure/pulumi/platform/zitadel-apps-relay:stack
```

The three are set together or not at all: the chart refuses to render with only
some of them (the relay would refuse to start). It also refuses if
`oidc.waitlistClientId` appears in `oidc.mcpClientIds` or is the connector's,
dashboard's or apps client id (the relay refuses to start then too). With the
ids set, the pod gets the three `WAITLIST_*` variables (and `ADMIN_SUBJECTS` when
`adminSubjects` is not empty) and the HTTPRoute also publishes `/waitlist` (the
page, its sign-in callback and its forms) and exactly `/admin/waitlist`. No network policy changes: the waitlist
reaches Zitadel for its code exchange over the same port 443 egress the
dashboard uses, and the new paths arrive through the same Service.

The waitlist's Zitadel client lives in its own project (people sign up in the
same Vitruvian organisation, pinned by the organisation scope), and its
sign-in redirects back to `https://relay.vitruviansoftware.dev/waitlist/callback`
(the redirect URI the `zitadel-apps-relay` stack's waitlist client must carry).
Apply the stack, and check the three outputs exist, before the values PR.

The CI render values turn the waitlist on (with placeholder ids) so the
templates and the all-or-none refusal are tested; the live values do not copy
that block until the values PR.

## Status pushes, off until switched on

GitHub can tell the relay when a CI run or a release finishes (`/hooks/github`,
and the `wait_for_status` and `recent_status` tools; see
[the relay README](../README.md#status-pushes-ci-runs-and-releases)). Off by
default: with `statusHooks.enabled: false` the chart renders exactly what it did
before.

| Value | Env var | What it is |
|---|---|---|
| `statusHooks.repos` | `STATUS_REPOS` | `owner/name=<Zitadel user id>`, comma separated: who hears about which repository |
| `statusHooks.secretName` / `secretKey` | `GITHUB_WEBHOOK_SECRET` | 32+ random characters, the same secret the GitHub webhook signs with |

Turning it on, in order:

1. Make the secret and seal it into the relay namespace (a SealedSecret
   `relay-github-webhook`, key `webhook-secret`, under
   `gitops/argocd/platform/sealed-secrets-manifests`), and give GitHub the same
   value.
2. Add the webhook to the repository: payload URL
   `https://relay.vitruviansoftware.dev/hooks/github`, content type
   `application/json`, events "Workflow runs" and "Releases". As code, next to
   the repo-config stack's other webhook.
3. A values PR (`gitops/argocd/platform/relay/values.yaml`) with
   `statusHooks.enabled: true` and `repos`. The HTTPRoute then also publishes
   exactly `/hooks/github`. No network policy changes.

The chart refuses to render with `enabled` and no `repos` (the relay would
refuse to start). The CI render values turn it on with a placeholder user id.

## The hostname

`relay.vitruviansoftware.dev` is published the way `storybook.`, `stats.` and
`mini-games-rooms.vitruviansoftware.dev` already are: the chart's `DNSEndpoint`
(`hostname`) makes a proxied CNAME to the Cloudflare Tunnel, external-dns
creates it (its `domainFilters` include `vitruviansoftware.dev`), and the tunnel
hands the request to the Gateway's plain HTTP listener, which routes by `Host`.
Cloudflare's edge terminates TLS, so there is no certificate in the cluster to
add. Nothing in a Pulumi or Cloudflare stack changes.
