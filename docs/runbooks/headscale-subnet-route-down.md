---
id: "headscale-subnet-route-down"
title: "Headscale subnet route down (tailnet access to the homelab LAN)"
services: ["Headscale / Tailnet"]
alert_patterns:
  - "HeadscaleSubnetRouteDown"
  - "HeadscalePinnedNodeOffline"
autonomy: confirm
tags: ["homelab", "headscale", "tailnet", "subnet-router"]
---
# Headscale subnet route down (tailnet access to the homelab LAN)

## Symptoms
- `HeadscaleSubnetRouteDown` fires: `headscale_subnet_route_serving{cidr}` is `0` for `10.44.86.0/24` or `192.168.86.0/24`, so no online node is advertising and serving that route.
- `HeadscalePinnedNodeOffline` fires: `headscale_node_online{name,ip}` is `0` (or missing) for a pinned node such as `homelab-subnet-router`.
- Tailnet-only `*.lab.ipv1337.dev` endpoints stop answering, so `InternalEndpointDown` alerts often follow.

## Diagnostics
Read-only. Run these first:
1. Routes: which node advertises and which are approved.
   ```bash
   bazel run //tools/gitops:headscale -- nodes list-routes
   ```
   - Available but not approved: approval problem (see Remediation 1).
   - Approved but the node is offline: router problem (Remediation 2).
2. Node liveness:
   ```bash
   bazel run //tools/gitops:headscale -- nodes list
   ```
3. Headscale and router pods:
   ```bash
   bazel run //tools/gitops:get -- pods -n headscale -o wide
   ```
4. Current ACL policy (check auto-approvers and that `policy-sync` is not paused):
   ```bash
   bazel run //tools/gitops:headscale -- policy get
   ```

## Remediation
This runbook requires confirmation before each change.
1. Route advertised but not approved: approve it for the online router (take the node id from `nodes list`):
   ```bash
   bazel run //tools/gitops:headscale -- nodes approve-routes --identifier <node-id> --routes 10.44.86.0/24,192.168.86.0/24
   ```
   Check: `nodes list-routes` shows the CIDRs approved.
2. Router offline or pod unhealthy: delete the router pod so its Deployment (`headscale-subnet-router`) recreates it.
   ```bash
   bazel run //tools/gitops:get -- pods -n headscale
   bazel run //tools/gitops:delete -- pod -n headscale <headscale-subnet-router-pod>
   ```
   Check: the new pod reaches `1/1 Running` and the node shows online in `nodes list`.
3. Policy drift: check the `policy-sync` logs for errors or a paused state.
   ```bash
   bazel run //tools/gitops:logs -- -n headscale deploy/headscale-policy-sync --tail=50
   ```

## Verification
- `nodes list-routes` shows both CIDRs approved on an online node.
- Within one scrape (about 5 min, the exporter refresh), `headscale_subnet_route_serving` is `1` for both CIDRs and `headscale_node_online` is `1`.
- Endpoint check over the tailnet:
  ```bash
  curl -skI https://grafana.lab.ipv1337.dev/login
  ```
  Expect an HTTP 200 or 302.
- Alerts resolve and the PagerDuty incident closes.

## Rollback
- Revoke an approval you added by re-running `nodes approve-routes` with only the previously approved routes.
- A pod restart has no rollback; Argo CD owns the desired state.

## Escalation
Escalate to James if:
- The router node is `Ready` and online but routes stay unserved after approval and a restart.
- Headscale itself is down or crash-looping.
- Any step needs a tool or target that does not exist.
