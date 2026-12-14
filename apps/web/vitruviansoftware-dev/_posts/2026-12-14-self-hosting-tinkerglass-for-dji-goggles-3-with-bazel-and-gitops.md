---
title: "Self-Hosting TinkerGlass for DJI Goggles 3 with Bazel and GitOps"
description: >-
  How we brought the open-source TinkerGlass mod platform into vitruvian-core
  with zero fork drift, hermetic Android NDK and pnpm builds, and a hardened
  homelab WebUSB deployment at tinkerglass.ipv1337.dev.
date: 2026-12-14 06:00:00 +0000
categories: [bazel, gitops, homelab, webusb, embedded]
image: /images/tinkerglass-homelab-hero.jpg
---

[TinkerGlass](https://tinkerglass.org) is an independent open-source mod platform for DJI Goggles 3, built and maintained by the TinkerGlass community under the AGPL-3.0-or-later license ([`tinkerglass-org/tinkerglass`](https://github.com/tinkerglass-org/tinkerglass)), including community mods such as `MacieGx`'s Analog FPV beta module (`0.3.2` for firmware `01.00.1600`).

Rather than forking TinkerGlass or running manual laptop builds before plugging in a headset, we brought the upstream repository directly into `vitruvian-core` (PR #6475) and stood up our own WebUSB deployment at `https://tinkerglass.ipv1337.dev/app/`. All credit for TinkerGlass and its device mods belongs to the upstream authors. This post covers the systems work on our side: keeping an AGPL upstream copy verbatim inside a mixed-license monorepo, building its Android NDK and SvelteKit targets hermetically in Bazel, fixing four non-obvious CI failures, and serving a read-only WebUSB origin from homelab k3s.

![Isometric Vitruvian blueprint illustration of dual-lens FPV goggles linked via a USB-C cable to a sealed translucent container chassis over geometric compass lines](/images/tinkerglass-homelab-hero.jpg)
*Figure 1: TinkerGlass splits hardware access cleanly between a USB-C connection in the desktop browser and a static WebUSB origin served from an immutable container.*

---

## 1. Importing an AGPL Platform Without Forking It

Vendoring an active upstream project into a monorepo fails quickly when local build edits start creeping into upstream files. Six months later, nobody remembers which line came from upstream and which line was a quick monorepo hack.

Inside [`apps/embedded/tinkerglass/`](https://github.com/VitruvianSoftware/vitruvian-core/tree/main/apps/embedded/tinkerglass), we kept every upstream directory (`contract/`, `device/`, `mods/`, `host/`) and upstream's `LICENSE` file (AGPL-3.0-or-later) verbatim, with `strip_mit_header = False` and zero MIT header rewrites. Our monorepo glue lives beside upstream rather than patched into it, and every divergence is tracked in a machine-checked ledger:

- **Pinned base and diff ledger:** [`UPSTREAM.md`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/UPSTREAM.md) records the pinned upstream commit (`f5042f0e659ed44044d432cf1161fec74ce1bbb6`), while [`local-changes.tsv`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/local-changes.tsv) explicitly lists every added monorepo file (`BUILD`, `version.bzl`, `OWNERS`, `catalog-info.yaml`, `release-please` metadata, and `host_tools/**`) and the excluded upstream `.github/` workflows.
- **Daily drift watch:** [`upstream_tracking`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/packages/upstream-track/defs.bzl) and [`.github/workflows/tinkerglass-upstream-watch.yaml`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/.github/workflows/tinkerglass-upstream-watch.yaml) run on a daily cron (`35 7 * * *`) to detect new upstream commits or unintended local drift, updating one deduplicated tracking issue instead of opening noisy daily issues.
- **One-way Copybara mirror:** [`tools/copybara/copy.bara.sky`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/tools/copybara/copy.bara.sky) defines an `export_tinkerglass` workflow that mirrors `apps/embedded/tinkerglass` back out to `VitruvianSoftware/tinkerglass` with monorepo-only glue (`BUILD`, `version.bzl`, `OWNERS`, `host_tools/**`, sync docs) excluded.
- **Automated releases:** [`apps/embedded/tinkerglass/version.bzl`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/version.bzl) pins `TINKERGLASS_VERSION` alongside `package.json` and `.release-please-manifest.json`, enforced in CI by [`host_tools/src/version_test.rs`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/host_tools/src/version_test.rs).

![Architecture diagram of TinkerGlass upstream tracking, hermetic Bazel Android NDK and pnpm staging build, and three outputs for release zip, OCI web image, and Copybara mirror](/images/tinkerglass-bazel-upstream-flow.svg)
*Figure 2: Upstream files stay verbatim under `local-changes.tsv`, while Bazel and `tg_bazel.sh` handle cross-compilation, web bundling, OCI packaging, and mirror exports.*

---

## 2. Hermetic Android NDK and Isolated pnpm Builds in Bazel

Upstream TinkerGlass builds native C binaries (`device/` core, SDK, and 10 mod directories under `mods/`, including `analog`) using Android NDK, then compiles a static SvelteKit web installer (`host/web/`) with the compiled device bundle embedded inside it.

In `vitruvian-core`, we refused to let an embedded subproject pollute the monorepo root `pnpm-workspace.yaml` or rely on whatever `ANDROID_NDK_HOME` and global `node` happened to be installed on a developer laptop or CI runner. Instead, [`apps/embedded/tinkerglass/BUILD`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/BUILD) wires Bazel's pinned `@androidndk`, `@nodejs_toolchains`, and `@pnpm` through [`host_tools/scripts/tg_bazel.sh`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/host_tools/scripts/tg_bazel.sh):

1. **`:bundle`** resolves Bazel's `@androidndk` clang toolchain path for macOS or Linux (`ANDROID_NDK_HOME`) and invokes `./tg dev build --no-cache` inside a temporary staging directory, emitting `tinkerglass-<version>.zip` and `bundle.json`.
2. **`:web`** takes that device bundle zip and builds the static SvelteKit web application into `tinkerglass-web.tar`.
3. **`:release_zip`** runs upstream's [`host/release/pack-release.mjs`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/host/release/pack-release.mjs) to pack the device bundle, built web `site/`, standalone `serve.mjs`, `README.txt`, `LICENSE`, `NOTICE`, and `THIRD-PARTY-NOTICES` into a reproducible release zip plus `.sha256` checksum.

Because `release_zip` is produced from a single deterministic pipeline target, [`//apps/embedded/tinkerglass:publish`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/BUILD) ships the same artifact layout as upstream (`tinkerglass-beta-latest` rolling prereleases for `main`, and tagged releases for production promotions).

---

## 3. Four Real Bugs CI Caught Before Merge

Getting the build green across macOS laptops, Linux CI workers, and Kubernetes pods surfaced four sharp edges that are easy to miss in local testing:

1. **Prettier choking on Nix `flake.lock`:** Our repo-wide `//:tidy` formatter expects JSON/JS/TS/Markdown formatting rules across modified subtrees, and failed with exit code `123` on upstream's Nix `flake.lock` because Prettier could not infer a parser. Rather than rewriting upstream files, we added `rules-lint-ignored=true` in [`.gitattributes`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/.gitattributes) specifically for upstream-owned paths (`contract/**`, `device/**`, `host/**`, `mods/**`, `flake.lock`, `pnpm-lock.yaml`, etc.) while keeping monorepo-owned `BUILD`, `version.bzl`, and `host_tools/**` strictly linted.
2. **A Bazel target name shadowing upstream `./tg`:** Originally, we named the interactive `sh_binary` wrapper `name = "tg"`. Under Bazel, that generated a `tg` binary inside runfiles at the exact path where upstream's `tg` script sat in `_UPSTREAM_CORE_SRCS`. When `//apps/embedded/tinkerglass:test` ran [`mods/network/test/network.test.ts`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/mods/network/test/network.test.ts), spawning `../../../tg` executed our `tg_bazel.sh` wrapper (which exited `2` because `BUILD_WORKSPACE_DIRECTORY` is unset inside tests) instead of upstream's `./tg` (which exits `1` on invalid flags). Renaming the Bazel target to `:cli` restored the real `./tg` entrypoint.
3. **pnpm 12 multi-document `pnpm-lock.yaml` vs. Bazel `@pnpm`:** Upstream uses a two-document YAML `pnpm-lock.yaml` starting with pnpm 12's `packageManagerDependencies` document, whereas `vitruvian-core` standardizes on `pnpm@10.20.0` in [`package.json`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/package.json). Patching `pnpm-lock.yaml` in git would break zero-drift upstream tracking. Instead, `prepare_lockfile` in `tg_bazel.sh` copies upstream into a clean staging directory and uses `awk '/^---$/{c++} c>=2{print}'` before running `pnpm install --frozen-lockfile --ignore-scripts` with Bazel `JS_BINARY_*` chdir overrides cleared.
4. **`nginx-unprivileged` entrypoint failing under a read-only rootfs:** Our homelab Kubernetes manifests run with `readOnlyRootFilesystem: true`, `runAsUser: 101`, and `ALL` capabilities dropped. Stock `nginxinc/nginx-unprivileged:alpine` uses a `/docker-entrypoint.sh` wrapper that attempts writes inside `/etc/nginx/conf.d` at boot. Overriding `ENTRYPOINT ["nginx", "-g", "daemon off;"]` in [`host_tools/deploy/Dockerfile`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/host_tools/deploy/Dockerfile) and mounting `emptyDir` volumes at `/tmp` and `/var/cache/nginx` eliminated boot-time filesystem writes, enforced on every PR by a `--read-only --user 101:101 --cap-drop ALL` container smoke test in [`.github/workflows/tinkerglass-image.yaml`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/.github/workflows/tinkerglass-image.yaml).

---

## 4. Self-Hosting the WebUSB Installer on Homelab k3s

Hosting TinkerGlass ourselves turns the installation workflow into a fast HTTPS visit (`https://tinkerglass.ipv1337.dev/app/`) backed by our GitOps cluster:

- **Hostname and Secure Context:** Per [`docs/engineering/domain-zone-conventions.md`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/docs/engineering/domain-zone-conventions.md), open-source applications belong under `ipv1337.dev` rather than `vitruviansoftware.dev`. Using a single-label subdomain (`tinkerglass.ipv1337.dev`) keeps the host covered by Cloudflare's `*.ipv1337.dev` universal TLS certificate, satisfying Chrome and Edge's strict HTTPS Secure Context requirement for `navigator.usb`.
- **Intentional WebUSB header policy:** [`host_tools/deploy/nginx.conf`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/apps/embedded/tinkerglass/host_tools/deploy/nginx.conf) deliberately omits `Cross-Origin-Embedder-Policy: require-corp` and `Permissions-Policy: usb=()` so browser WebUSB access and cross-origin requests to upstream's mod proxy (`api.tinkerglass.org`) behave identically to `https://tinkerglass.org/app/`. Immutable `/_app/immutable/` assets cache for one year, while `.html`, `.json`, and `/bundle/tinkerglass.zip` send `no-cache, must-revalidate` so new releases apply immediately.
- **Automated digest promotion:** On every change to `apps/embedded/tinkerglass/`, `.github/workflows/tinkerglass-image.yaml` builds `//apps/embedded/tinkerglass:web`, pushes a multi-arch (`linux/amd64`, `linux/arm64`) image to GHCR, and runs the hardened container smoke test. From there, `argocd-image-updater` opens digest-bump PRs (such as #6493 and #6500) against [`gitops/argocd/platform/tinkerglass/kustomization.yaml`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/gitops/argocd/platform/tinkerglass/kustomization.yaml), which ArgoCD reconciles onto control-plane nodes in [`deployment.yaml`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/gitops/argocd/platform/tinkerglass/deployment.yaml) behind a Cloudflare Tunnel [`DNSEndpoint`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/gitops/argocd/platform/tinkerglass/dnsendpoint.yaml) and Envoy Gateway [`HTTPRoute`](https://github.com/VitruvianSoftware/vitruvian-core/blob/main/gitops/argocd/platform/tinkerglass/httproute.yaml).

![Architecture diagram of WebUSB local USB-C connection between desktop browser and DJI Goggles 3 paired with Cloudflare Edge, Envoy Gateway, read-only k3s nginx pod, and automated GHCR digest promotion](/images/tinkerglass-homelab-webusb-path.svg)
*Figure 3: USB traffic never crosses the network; the browser talks directly to the goggles over USB-C while loading static app assets and bundles from our pinned k3s deployment.*

---

## 5. Final Step on Physical Hardware

Automated builds, hardened container checks, rolling `tinkerglass-beta-latest` GitHub releases, the one-way Copybara mirror (`VitruvianSoftware/tinkerglass`), and live HTTPS serving (`https://tinkerglass.ipv1337.dev/app/` and `/bundle/tinkerglass.zip`) are all verified and green.

The remaining verification step happens physically at the bench: connecting DJI Goggles 3 (firmware `01.00.1600`) over USB-C to a Chromium-based desktop browser pointed at `https://tinkerglass.ipv1337.dev/app/` and running the browser's WebUSB pairing flow directly against the hardware. You can follow upstream development at [tinkerglass.org](https://tinkerglass.org) or browse the Bazel and GitOps definitions in [`vitruvian-core`](https://github.com/VitruvianSoftware/vitruvian-core/tree/main/apps/embedded/tinkerglass).
