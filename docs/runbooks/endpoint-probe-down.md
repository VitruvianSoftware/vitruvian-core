---
id: "endpoint-probe-down"
title: "Endpoint probe down (tailnet vs gateway vs tunnel vs app)"
services: ["Grafana", "Argo CD", "Sentry", "Umami Analytics", "Kubernetes API", "Backstage", "Vitruvian Relay", "Zitadel Auth", "Homelab apps and GitOps"]
alert_patterns:
  - "InternalEndpointDown"
  - "InternalEndpointDownViaTailnet"
  - "PublicUrlDown"
autonomy: confirm
tags: ["homelab", "blackbox", "envoy-gateway", "cloudflared", "tailnet"]
---
# Endpoint probe down (tailnet vs gateway vs tunnel vs app)

## Symptoms
- `InternalEndpointDown` or `InternalEndpointDownViaTailnet`: a `*.lab` endpoint fails the in-cluster or tailnet probe.
- `PublicUrlDown`: a public URL fails the external probe.

## Diagnostics
Read-only. Work from the network edge inward to find the failing layer.
1. Tailnet route (only if the tailnet-path alert fired or several `.lab` endpoints fail together). Follow `headscale-subnet-route-down` if `HeadscaleSubnetRouteDown` is firing:
   ```bash
   bazel run //tools/gitops:headscale -- nodes list-routes
   ```
2. Other alerts: if the in-cluster probe passes but the tailnet probe fails, the tailnet route is the cause.
   ```bash
   bazel run //tools/gitops:status
   ```
3. Envoy Gateway: data plane pods and routes.
   ```bash
   bazel run //tools/gitops:get -- pods -n envoy-gateway-system
   bazel run //tools/gitops:get -- httproutes -A
   ```
   Unaccepted or missing HTTPRoutes, or crashing proxies, point at the gateway.
4. cloudflared (public URLs only):
   ```bash
   bazel run //tools/gitops:get -- pods -A -l app.kubernetes.io/name=cloudflared
   bazel run //tools/gitops:logs -- -n <cloudflared-namespace> <pod> --tail=50
   ```
5. Backing app and its database:
   ```bash
   bazel run //tools/gitops:get -- pods -n <app-namespace> -o wide
   bazel run //tools/gitops:events -- -n <app-namespace>
   bazel run //tools/gitops:get -- cluster.postgresql.cnpg.io -A
   ```
6. Argo CD health:
   ```bash
   bazel run //tools/gitops:get -- applications.argoproj.io -n argocd
   ```

## Decision table
| Observation | Layer |
|---|---|
| Only the tailnet probe fails, in-cluster passes | Tailnet route |
| All `.lab` endpoints fail in-cluster | Envoy Gateway |
| Only public URLs fail | cloudflared / tunnel |
| One app fails, others fine, pod not ready | App pod or database |

## Remediation
Requires confirmation before each change. Fix the layer found above:
- Tailnet: `headscale-subnet-route-down`.
- Stuck pod after an outage:
  ```bash
  bazel run //tools/gitops:delete -- pod -n <namespace> <pod-name>
  ```
- Out-of-sync Argo CD app: let Argo CD reconcile; do not edit live objects by hand. If the cause is in git, fix it through a PR.

## Verification
- Probe alerts resolve within a few minutes.
- The endpoint answers, for example `curl -skI https://grafana.lab.ipv1337.dev/login`.
- Pods `Ready`, applications `Synced` and `Healthy`.

## Rollback
Pod deletion has no rollback; the controller recreates it. Revert a bad config through git.

## Escalation
Escalate to James if the failing layer cannot be identified, the Kubernetes API itself is unreachable, a database is not healthy, or the fix needs a tool or target that does not exist.
