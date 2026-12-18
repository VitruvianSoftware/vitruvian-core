# A Mac merge-queue runner on James's M4 Max — design

**Date:** 2026-12-17 · **Status:** on hold — the S0 gate failed (see "S0 result"); security review passed · **Owner:** beacon

## S0 result (2026-12-17, ~8 PM Pacific)

The gate (oMLX decode with one loaded VM ≥ 90 % of baseline) **failed** for one and two VMs.

| Load on the M4 Max | Decode, median | Paired A/B (VM running ÷ VM stopped) | Memory pressure |
|---|---|---|---|
| Quiet | 126.0 tok/s | — | normal |
| 1 VM, 4 vCPU / 14 GB, ~220 % host CPU | 65.9 tok/s | **0.765** (slower in 10/10 pairs) | normal |
| 2 VMs, ~390 % host CPU | 51.0 tok/s | **0.641** | warn (level 2), 26–27 GB of VM RAM compressed |

Model Qwen4-35B-A3B-oQ6e-mtp; load inside each VM was looped clean `bazel build --config=macos-app`
of the ci.yaml macos-build apps with no remote cache. Other sessions' host builds disturbed the
absolute numbers, so the paired ratio (alternate runs with the VM processes `SIGSTOP`ped) is the
figure to trust. Corrections to the decisions below: Tart now installs as
`brew install openai/tools/tart` (2.43.0); the pinned image is
`ghcr.io/cirruslabs/macos-golden-gate-xcode:27@sha256:324ea5656dee8ab9b0a0df70fda2cfed8912051ad0eca3b1b883bf6ddac88fab`
and takes **81 GB** on disk (68.9 GB download), not ~39 GB.

Options before any S1 work, for James to choose:
1. **A dedicated Apple Silicon Mac** (e.g. a base Mac mini) running this design unchanged: no
   oMLX contention, and the host no longer holds James's keys, which removes most of the
   security controls' cost.
2. **Run the VM only while oMLX is idle** and freeze it (`SIGSTOP`, measured to restore full
   speed) while oMLX serves a request. Untested: how long a frozen runner survives before GitHub
   drops the job.
3. **A smaller VM** (2 vCPU). Likely still below 0.9 at ~half the CPU, and fewer cores make
   Mac jobs slower than on hosted runners.
4. **Drop the self-hosted Mac pool** and rely on reducing Mac demand (planner and macos-build
   wake fixes).

## Why

GitHub gives this repository at most 5 concurrent hosted macOS jobs on every plan below
Enterprise (`docs.github.com/en/actions/reference/limits`). On 2026-12-17 Mac jobs waited
up to an hour (three Presubmit Mac units of PR #6840 queued 6:08–7:08 PM Pacific). The
Team upgrade raised the Linux limit, not the Mac one. This adds a small self-hosted Mac
pool for merge-queue jobs, built so it can never make the queue slower or put James's
workstation at risk.

It complements, and does not replace, the two zero-cost fixes running alongside it:
narrowing the Presubmit planner for non-toolchain `tools/` changes, and trimming the Mac
lane to Mac-only tests.

## Decisions

| # | Decision | Choice | Why |
|---|---|---|---|
| 1 | Host | James's MacBook Pro M4 Max (12P+4E cores, 128 GB) | Only Apple Silicon machine with headroom; james-mbp32 is a k3s node |
| 2 | Isolation | One fresh Tart macOS VM per job, destroyed after it; no shared folders; Softnet isolated networking | The host holds SSH keys, Bitwarden, gcloud tokens and agent App keys. CI code never runs on the host |
| 3 | VM size | **1 VM, 4 vCPU, 14 GB RAM**; a second VM only after the oMLX gate (Rollout S0) passes for two concurrent VMs | Hosted `xcode-27` is 3 cores; oMLX keeps ~46–60 GB resident and decode is memory-bandwidth bound |
| 4 | Storage | `TART_HOME=/Volumes/Samsung2TB/tart` (external PCIe SSD, 547 GB free) | Internal disk has 68 GB free; the Xcode 27 image is ~39 GB on disk |
| 5 | Image | `ghcr.io/cirruslabs/macos-golden-gate-xcode:27` **pinned by digest**, Xcode 27.0 to match `.xcode-version` | Same toolchain as the hosted image; a digest pin makes updates a reviewed change |
| 6 | Which jobs | `merge_group` jobs only, and only a **fixed subset** of the eligible Mac units whose expected concurrent demand fits the pool (chosen from the Mac-lane inventory) | GitHub cannot overflow a job from one label to another: a job routed to a 1-VM pool waits for that VM even if hosted Macs are idle. Routing every Mac queue job (up to 3 entries × 8 jobs) to 1–2 VMs would slow the queue |
| 7 | Never routed | Anything with signing secrets, release/publish jobs, jobs without a `merge_group` trigger, every `pull_request` job, and queue entries whose PR comes from a fork | Only reviewed, in-repo code reaches home hardware (enforced by Security controls 1–2); no signing secrets at home |
| 8 | Registration | A dedicated GitHub App `vitruvian-mac-runner`, organization permission **Self-hosted runners: read & write** only, runners in an org runner group `mac-queue` restricted to `vitruvian-core` and to the selected workflows in Security control 1. Each VM gets a single-use JIT config (`POST /orgs/{org}/actions/runners/generate-jitconfig`) passed over stdin | Narrower than reusing `vitruvian-arc` (repository Administration read & write); the org-wide reach of this permission is covered by Security control 5 |
| 9 | Key storage | The App key lives in the login Keychain of the host, its access list limited to the host agent binary, which mints JIT configs. Never in a file, never in a VM | Not the plaintext-PEM pattern of the agent keys |
| 10 | Pause policy | The host agent stops taking new jobs when on battery, lid closed, Low Power Mode, or oMLX is serving a request; a running job is allowed to finish | Killing a job ejects a queue entry and the two entries behind it rebuild |
| 11 | Fallback | `MAC_QUEUE_RUNNER` (on/off, repo-config) and `MAC_QUEUE_RUNNER_FALLBACK` (written only by a watcher canary), same pattern as the Linux pool | A sleeping laptop must cost at most one watcher interval |
| 12 | As code | A `//tools/mac-runner` target (`install`, `status`, `pause`, `resume`, `uninstall`) that writes a LaunchAgent, mirroring the devx Lima keeper | Everything as code; no hand-configured GUI app (Tartelet keeps settings outside git) |

## Security controls (from the security review, 2026-12-17)

These are requirements, not options. Items marked **gate** must exist in code and pass
before S4 (switch-on).

1. **Only the merge queue can reach the pool (gate).** A branch's own workflow files run on
   `pull_request`, `push` and `workflow_dispatch`, so a same-repo branch could name the Mac
   label itself; the routing lint runs in that same PR and cannot stop it.
   - All Mac-routed jobs live in one reusable workflow, `.github/workflows/_mac-queue.yaml`,
     whose jobs carry `if: github.event_name == 'merge_group'`; callers reference it as
     `VitruvianSoftware/vitruvian-core/.github/workflows/_mac-queue.yaml@refs/heads/main`.
   - The `mac-queue` runner group's *selected workflows* list contains exactly that file
     `@refs/heads/main` and `queue-runner-watch.yaml@refs/heads/main` (the canary). GitHub
     enforces this server-side, whatever a branch's YAML says.
   - The VM image runs an `ACTIONS_RUNNER_HOOK_JOB_STARTED` script that fails the job
     unless the repository is `VitruvianSoftware/vitruvian-core` and either the event is
     `merge_group` with workflow ref `_mac-queue.yaml@refs/heads/main`, or the event is
     `schedule` with workflow ref `queue-runner-watch.yaml@refs/heads/main` (the canary).
     Any other combination fails. Inside a reusable workflow `GITHUB_WORKFLOW_REF` holds the
     *caller's* ref, so the hook must read the called workflow's own ref (the job's
     `job_workflow_ref`), or every job fails closed. Its test proves a merge-queue job
     passes and a branch run is refused. The group's selected-workflows list stays the
     primary control; the hook is defence in depth.
   - The canary job runs with `permissions: {}`, no secrets and no `environment:`; the
     guard in Security control 4 enforces this.
2. **Fork-origin queue entries are refused (gate).** Decision 7's old wording ("fork code
   never reaches home hardware") was not true on its own: an approved fork PR's build-time
   code (BUILD, MODULE, repository rules) would run in the VM. A merge-group commit
   contains every PR queued ahead of the entry, so checking only the entry's own PR is not
   enough. The job-started hook reads `merge_group.base_sha` and `head_sha` from
   `GITHUB_EVENT_PATH`, lists every PR merged into that range (compare API), and fails the
   job if any of them has a head repository other than `VitruvianSoftware/vitruvian-core`.
   It fails closed on any lookup error, including unauthenticated rate limits. Nothing
   re-runs that job on a hosted Mac, so the entry is ejected from the queue; that is
   acceptable, since 0 of the last 1,000 merged PRs came from a fork.
3. **The VM cannot reach the host or the home network (gate).** Tart's Softnet allows the
   vmnet gateway, which is the host. Measured 2026-12-17: oMLX is bound to 127.0.0.1, but
   AirPlay (5000, 7000), Beeper (23373), the Tailscale extension, rapportd, a `vitruvian`
   process (23390), a `python3` service (43808) and sshd (Remote Login on) listen on all
   interfaces. Softnet runs with the host blocked except DNS (or a `pf` rule on the bridge
   interface does the same). An isolation test boots a VM and fails unless every probe from
   inside it to the host's addresses, `192.168.0.0/16`, `100.64.0.0/10`, IPv6 ULA
   (`fc00::/7`) and `k8s-api.lab.ipv1337.dev` fails, while `github.com:443` and
   BuildBuddy succeed.
4. **A YAML-parsing routing guard (gate).** `//tools/ci:queue_runner_routing` parses
   workflow YAML instead of matching text, and fails on any Mac-pool reference
   (`vitruvian-mac-queue`, `group: mac-queue`, `[self-hosted, macOS, …]`, multi-line
   `runs-on`) outside `_mac-queue.yaml`. For jobs in `_mac-queue.yaml` it also fails on:
   secrets other than `BUILDBUDDY_API_KEY_MAC` and `GITHUB_TOKEN` (including
   workflow-level `env` and `secrets: inherit`), `environment:`, `id-token: write`, any
   `write` permission, and `pull_request_target` / `workflow_run` triggers. The
   whole-file exemption for `queue-runner-watch.yaml` narrows to its canary job; the job
   that writes the fallback variable stays hosted.
5. **Credential blast radius (gate for the watcher).**
   - The App's "Self-hosted runners: read & write" is the narrowest permission that works,
     but it is org-wide. The watcher asserts the `mac-queue` group's repository list,
     public-repository flag and selected-workflows list, and the runner inventory; an
     unknown runner or a changed group pages and flips `MAC_QUEUE_RUNNER_FALLBACK=on`.
     The hosted watcher reads them with a separate read-only credential: a second App,
     `vitruvian-mac-runner-audit`, with organization "Self-hosted runners: read" only. Its
     key is an Actions secret used only by the watcher job. The `vitruvian-mac-runner` key
     never leaves the host's Keychain.
   - The pool gets its own BuildBuddy key, `BUILDBUDDY_API_KEY_MAC`, **read-only** (no
     cache writes), so a compromised VM cannot poison the cache hosted release builds
     read, and the key can be revoked alone.
   - JIT configs reach the VM over stdin (`tart exec`), never in argv, environment dumps
     or logs; JIT runners that never started are deleted.
6. **Host and VM hygiene.** `tart run --no-graphics` with no clipboard and no `--dir`
   shares; host-to-VM SSH (if used) with `-F /dev/null -o ForwardAgent=no -o
   IdentityAgent=none` and `SSH_AUTH_SOCK` unset; the Keychain item's access list is the
   agent binary only (not `/usr/bin/security`); the downloaded App key file is deleted
   after import; the App is private with no webhook; the VM is destroyed in a `finally`
   path with a maximum-lifetime watchdog (75 min, above the queue's 60-minute check
   timeout); the external SSD is APFS-encrypted before it holds VM images.

## Rollout

- **S0 — measure (no GitHub changes).** Install Tart, pull the pinned image to the external
  SSD, boot one 4 vCPU / 14 GB VM running a sustained Bazel build of a Mac unit, and
  benchmark oMLX decode (count `reasoning_content` and `content` deltas) idle vs loaded.
  Gate: decode with 1 VM loaded ≥ 90 % of the idle baseline. Repeat with 2 VMs to decide
  decision 3.
  S0 measures performance only: its VMs build trusted code from `main`, carry no
  credentials, and are deleted afterwards. It does not prove isolation.
- **S1 — host tooling (PR, not a protected path).** `//tools/mac-runner` plus this
  document, including the VM image's job-started hook (Security controls 1–2), Softnet
  host blocking and the isolation test (Security control 3), and the hygiene in Security
  control 6. Inert until an App key is present.
- **S2 — James (a few clicks).** Create the `vitruvian-mac-runner` and
  `vitruvian-mac-runner-audit` Apps from their manifests and the `mac-queue` runner group; `//tools/mac-runner -- install` stores the key in the
  Keychain.
- **S3 — routing (PR, protected: needs James's approval on GitHub).** The reusable
  `_mac-queue.yaml` for the chosen units (each job routes to `vitruvian-mac-queue` when
  `vars.MAC_QUEUE_RUNNER == 'on' && vars.MAC_QUEUE_RUNNER_FALLBACK != 'on'`, else
  `xcode-27`), generated from the units and called `@refs/heads/main`; the YAML-parsing
  guard (Security control 4); the label in `.github/actionlint.yaml`; the two variables,
  the `mac-queue` group's selected workflows and `BUILDBUDDY_API_KEY_MAC` in `repo-config`;
  the Mac canary, fallback and group/inventory assertions in `queue-runner-watch`
  (Security control 5); and `setup-bazel` treating a Mac VM as ephemeral (no Linux NFS
  ownership fix-up, read-only remote cache).
- **S4 — switch on, only when every gate in Security controls 1–5 passes.** `MAC_QUEUE_RUNNER=on` through repo-config. Watch a week with
  `//tools/merge-queue-stats`: Mac wait p90, queue failure rate, oMLX decode.

Rollback at any stage: `MAC_QUEUE_RUNNER=off` (all routed jobs return to `xcode-27`), and
`//tools/mac-runner -- uninstall`.

## Risks

- **Laptop asleep with jobs already routed.** Jobs already waiting are not moved when the
  fallback flips; they wait for the queue's 60-minute check timeout and the entry is
  ejected. Mitigation: route few jobs (decision 6), finish-don't-kill on pause, and the
  watcher interval.
- **oMLX slows down.** Gated by S0; the agent pauses while oMLX serves a request.
- **Cold caches per VM.** Each VM starts empty. BuildBuddy's remote cache serves macOS
  (cache only, no remote execution), so builds are slower than a warm hosted runner but
  not from scratch. Pre-baking a repository cache into the image is a follow-up.
- **Flaky Mac tests on different hardware.** Timing tests already flake on the 3-core
  hosted image (#4529, #2712, #2903, #2942); faster hardware can hide or surface them.
- **Limited gain.** Only merge-queue Mac jobs can move; PR and release Mac jobs stay on
  the 5 hosted slots. The Mac-lane trim is the larger lever.
