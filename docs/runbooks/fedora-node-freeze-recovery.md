---
id: "fedora-node-freeze-recovery"
title: "Fedora control-plane node freeze recovery (NUC12I9)"
services: ["Homelab cluster"]
alert_patterns:
  - "(KubeNodeUnreachable|KubeNodeNotReady|EtcdServerNodeDown).*fedora"
autonomy: confirm
tags: ["homelab", "k3s", "fedora", "nuc12i9"]
---
# Fedora control-plane node freeze recovery (NUC12I9)

## Symptoms
- `KubeNodeUnreachable`, `KubeNodeNotReady`, or `EtcdServerNodeDown` fires on service `Homelab cluster` for node `fedora` (Intel NUC 12 Extreme, LAN `192.168.86.64`, Tailscale `100.64.0.7`).
- Direct Kubernetes API calls to `192.168.86.64:6443` fail with `connect: host is down` or timeout.
- Cascading alerts fire shortly after: all 8 `CNPGClusterUnderReplicated` alerts (standbys on `fedora`), `PrometheusTargetDown` for exporters on `fedora`, and `NodeContainersStuckWaiting` on `nuc9i9` (`sentry-snuba-*` consumers in `CrashLoopBackOff` while `sentry-kafka-0` on `fedora` is offline).

## Diagnostics
Run these read-only checks first (using healthy control-plane node `nuc9i5` at `192.168.86.201:6443`):
1. Confirm `fedora` is `NotReady` while `nuc9i5` and `nuc9i9` remain `Ready`:
   ```bash
   bazel run //tools/gitops:get -- --server=https://192.168.86.201:6443 nodes --no-headers
   ```
2. Confirm LAN/Tailscale unreachability on `fedora` while `nuc9i5` responds:
   ```bash
   ping -c 2 -W 2 192.168.86.64
   ping -c 2 -W 2 192.168.86.201
   tailscale ping -c 1 --timeout=2s fedora
   ```
3. Check smart-plug power draw for Socket 6 (`NUC12I9`) on the Kasa HS300 (`192.168.86.48`):
   ```bash
   bazel run //tools/gitops:fedora-power-cycle -- --status
   ```
   - `>40W` while unreachable indicates a hard OS/CPU freeze.
   - `~1-3W` indicates ACPI S5 standby (ready for Wake-on-LAN).

## Remediation
Follow `docs/operations/fedora-node-recovery-runbook.md` in `vitruvian-core` (Longhorn is not deployed; skip Step 4):
1. Run the automated out-of-band power cycle and Wake-on-LAN script (cuts Kasa Socket 6 for 10s, restores power, waits 4s, sends WoL to `1c:69:7a:d5:11:4f`, polls Tailscale):
   ```bash
   power-cycle-fedora
   ```
   Check: `fedora` responds to ping or power draw rises above `40W`.
2. If `fedora` still does not respond after `power-cycle-fedora` finishes, re-check smart-plug wattage (`bazel run //tools/gitops:fedora-power-cycle -- --status`). If still in standby (`~1-3W`), send a follow-up Wake-on-LAN magic packet and verify wattage jumps above `40W`:
   ```bash
   /opt/homebrew/bin/wakeonlan -i 192.168.86.255 1c:69:7a:d5:11:4f
   ```
3. Wait up to 4-5 minutes after power-on for Fedora Silverblue, Tailscale, and k3s to finish booting and rejoin the cluster as `Ready`.
4. Once `fedora` is `Ready`, inspect not-ready/backoff pods and delete any pods left stuck in exponential `CrashLoopBackOff` backoff timers from the outage (commonly `sentry/sentry-snuba-*` consumers and `kube-system/cilium-operator-*`):
   ```bash
   bazel run //tools/gitops:delete -- pod -n <namespace> <pod-name>
   ```
   Check: replacement pods start and reach `1/1 Running` (`ready=true`).
5. SSH to `james@192.168.86.64` (or `100.64.0.7`) to verify `/proc/cmdline` includes `intel_idle.max_cstate=2` and `module_blacklist=intel_oc_wdt`, `cpuidle` only exposes `POLL`/`C1E` (no `C8`/`C10`; `disable-deep-cstates.service` is unneeded once `max_cstate=2` is active), and `/dev/watchdog0` (`wdat_wdt`) reports `state=active`. If those kernel arguments are missing, stage them without rebooting (they apply on the next clean `systemctl reboot`):
   ```bash
   sudo rpm-ostree kargs --append=intel_idle.max_cstate=2 --append=module_blacklist=intel_oc_wdt
   ```

## Verification
Wait 30-60 seconds after backoff pod cleanup, then confirm all of the following via `bazel run //tools/gitops:get`:
- `nodes --no-headers`: `6/6` nodes `Ready` (including `fedora`).
- `pods -A --field-selector=status.phase!=Running,status.phase!=Succeeded`: `No resources found`.
- All running containers report `ready=true`.
- `cluster.postgresql.cnpg.io -A`: all 8 clusters report `3/3` ready and `Cluster in healthy state`.
- `pvc -A --no-headers`: all PVCs `Bound`.
- `pods -n monitoring -l 'app.kubernetes.io/name in (prometheus,alertmanager)' -o wide`: `prometheus-server-0` and `prometheus-alertmanager-0` are `Running` on `fedora`.
- `applications.argoproj.io -n argocd`: all applications `Synced` and `Healthy`.
- Alertmanager auto-resolves the cascading PagerDuty incidents within 2-5 minutes.

## Rollback
- Power-cycling a frozen node has no software rollback; if workloads fail to attach after boot, check for stale `VolumeAttachment` objects on `fedora` and stuck `Terminating` pods per `docs/operations/fedora-node-recovery-runbook.md` Step 5.
- If `rpm-ostree kargs` stages an unwanted deployment, undo it before rebooting with `sudo rpm-ostree cleanup -p`.

## Escalation
Stop and escalate to James for local HDMI/console inspection on `fedora` (NUC12I9) if:
- `fedora` remains unreachable on both `192.168.86.64` and `100.64.0.7` for more than 5 minutes while drawing `>40W` after power-cycle and follow-up WoL.
- Wake-on-LAN fails to move `NUC12I9` out of `~1-3W` standby power (physical power button press needed).
- Any CNPG cluster remains under-replicated or any ArgoCD app remains `Degraded` after `fedora` rejoins `Ready`.
