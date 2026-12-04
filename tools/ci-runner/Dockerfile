# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

# vitruvian-ci-runner: the image the homelab merge-queue runners run
# (gitops/argocd/platform/actions-runners, runner scale set "vitruvian-queue").
# Spec: docs/superpowers/specs/2026-10-19-queue-runners-on-homelab-design.md §3
#
# Ubuntu 26.04, like GitHub's hosted ubuntu-26.04 image the queue jobs were
# written for: .github/actions/setup-bazel runs `sudo dpkg -i` on 26.04
# packages, which the stock actions-runner image (an older Ubuntu) cannot.
# Plus the GitHub Actions runner, passwordless sudo for its user, and the tools
# the queue jobs take from the hosted image. Every input is pinned: the base
# by digest, the runner by version and SHA-256.
FROM ubuntu:26.04@sha256:c098726dd9b9733f3e885f8de0ef375206a311b0a317eadc40d347b1115fb944

ARG RUNNER_VERSION=2.338.0
ARG RUNNER_SHA256=af4b794c1bc41d73d40535e3fe092a39f9679cd8d965954c2aca25a05ca41d32

ENV DEBIAN_FRONTEND=noninteractive \
    RUNNER_MANUALLY_TRAP_SIG=1 \
    ACTIONS_RUNNER_PRINT_LOG_TO_STDOUT=1

# What the queue jobs use from the hosted image. build-essential and python3
# for Bazel's toolchains and the repo's scripts; shellcheck (ci.yaml's actionlint job
# relies on it being preinstalled), node and npm (migration-safety runs npx)
# and gh; the rest for checkout, setup-* actions and the archives they unpack.
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl gh git git-lfs gnupg jq lsb-release \
      nodejs npm python3 python3-pip python3-venv shellcheck sudo tzdata \
      unzip xz-utils zip zstd \
 && rm -rf /var/lib/apt/lists/*

# libxml2.so.2: LLVM 19.1.7's prebuilt ld.lld links against libxml2.so.2, which
# Ubuntu 26.04 replaced with libxml2.so.16. Pre-installing noble's libxml2
# 2.9.14 and its libicu74 dependency here makes .github/actions/setup-bazel's
# runtime check a 0s no-op on homelab queue runners. Pinned by SHA-256 with the
# same snapshot.ubuntu.com fallback as setup-bazel.
ARG LIBICU74_DEB=libicu74_74.2-1ubuntu3.2_amd64.deb
ARG LIBICU74_SHA256=1a4465788cd7b4dc9ebb48d1111794c00d3404c3a25c4b899c909258f95e1f8b
ARG LIBXML2_DEB=libxml2_2.9.14+dfsg-1.3ubuntu3.10_amd64.deb
ARG LIBXML2_SHA256=c5a065f85c1e6f605741e365e40cad71c3ceb0e85e2791400bd35b8896e12ad1
RUN set -eux; \
    mkdir /tmp/libxml2; \
    fetch() { \
      curl -fsSL --retry 4 --retry-all-errors -o "/tmp/libxml2/$1" "$2" \
        || curl -fsSL --retry 4 --retry-all-errors -o "/tmp/libxml2/$1" "$3"; \
      echo "$4  /tmp/libxml2/$1" | sha256sum -c -; \
    }; \
    fetch "$LIBICU74_DEB" \
      "http://archive.ubuntu.com/ubuntu/pool/main/i/icu/$LIBICU74_DEB" \
      "https://snapshot.ubuntu.com/ubuntu/20261202T000000Z/pool/main/i/icu/$LIBICU74_DEB" \
      "$LIBICU74_SHA256"; \
    fetch "$LIBXML2_DEB" \
      "http://archive.ubuntu.com/ubuntu/pool/main/libx/libxml2/$LIBXML2_DEB" \
      "https://snapshot.ubuntu.com/ubuntu/20261025T000000Z/pool/main/libx/libxml2/$LIBXML2_DEB" \
      "$LIBXML2_SHA256"; \
    dpkg -i "/tmp/libxml2/$LIBICU74_DEB" "/tmp/libxml2/$LIBXML2_DEB"; \
    ldconfig; \
    rm -rf /tmp/libxml2

# bazel: GitHub's hosted image ships bazelisk as `bazel`; setup-bazel only
# caches it. The queue jobs run `bazel` directly, so it must be on the PATH
# (bazelisk picks the version from .bazelversion). Pinned by SHA-256.
ARG BAZELISK_VERSION=1.27.0
ARG BAZELISK_SHA256=e1508323f347ad1465a887bc5d2bfb91cffc232d11e8e997b623227c6b32fb76
RUN curl -fsSL -o /usr/local/bin/bazelisk \
      "https://github.com/bazelbuild/bazelisk/releases/download/v${BAZELISK_VERSION}/bazelisk-linux-amd64" \
 && echo "${BAZELISK_SHA256}  /usr/local/bin/bazelisk" | sha256sum -c - \
 && chmod 0755 /usr/local/bin/bazelisk \
 && ln -s bazelisk /usr/local/bin/bazel

# rustc: .github/actions/build-ci-tool compiles tools/ci with the runner's
# rustc. Without one it falls back to an unpinned `apt-get install rustc`
# (#4183), so install it here, pinned by SHA-256 like everything above. The
# version is the Bazel Rust toolchain's (rust.toolchain in MODULE.bazel), the
# one //tools/ci:build_ci_tool_test proves every tool builds with. Only the
# compiler and its x86_64 std, from the official standalone installer.
ARG RUST_VERSION=1.75.0
ARG RUST_SHA256=6bf166ddcad545aa26aa2d12a186454d7697133b52b7fbbd271ce3ee1ecfedc6
RUN curl -fsSL -o /tmp/rust.tar.xz \
      "https://static.rust-lang.org/dist/rust-${RUST_VERSION}-x86_64-unknown-linux-gnu.tar.xz" \
 && echo "${RUST_SHA256}  /tmp/rust.tar.xz" | sha256sum -c - \
 && mkdir /tmp/rust \
 && tar -xJf /tmp/rust.tar.xz -C /tmp/rust --strip-components=1 \
 && /tmp/rust/install.sh --prefix=/usr/local --disable-ldconfig \
      --components=rustc,rust-std-x86_64-unknown-linux-gnu \
 && rm -rf /tmp/rust /tmp/rust.tar.xz \
 && rustc --version

# Android SDK: MODULE.bazel resolves @androidsdk from $ANDROID_HOME at analysis
# time (Google does not allow vendoring it), and the `//...` sweep analyses the
# Android packages, so without it every sweep fails on this runner:
# `no such target '@@rules_android++android_sdk_repository_extension+androidsdk//:fail'`.
# GitHub's hosted image has it at /usr/local/lib/android/sdk; same path here.
# Only what the Android targets need, each zip pinned by SHA-256 rather than
# fetched through sdkmanager, which would resolve "latest" at build time:
# - platform 37.2 and build-tools 37.0.0: the compile SDK MODULE.bazel pins
#   (android_sdk_repository_extension.configure). Bump them together with it.
# - platform 35: JVM unit tests put platforms/android-35/android.jar on their
#   classpath by name (apps/mobile/vitruvian-remote, apps/mobile/vitruvian-watch,
#   apps/suites/vitruvian-wand/android).
# Keep the parity check (src/lib.rs) in step with this list.
# Pin platform-tools to a channel-0 (stable, android-sdk-license) release in
# https://dl.google.com/android/repository/repository2-3.xml — never channel-2
# (preview/canary, android-sdk-preview-license, e.g. r37.0.2 / r37.0.3), which
# Google deletes from dl.google.com as soon as the next preview ships.
ARG ANDROID_PLATFORM_ZIP=platform-37.2_r02.zip
ARG ANDROID_PLATFORM_DIR=android-37.2
ARG ANDROID_PLATFORM_SHA256=17af98ec1427a1fed9ea278184aba71e53b87eca103655602f9fc64ef11ea4d3
ARG ANDROID_TEST_PLATFORM_ZIP=platform-35_r02.zip
ARG ANDROID_TEST_PLATFORM_DIR=android-35
ARG ANDROID_TEST_PLATFORM_SHA256=0988cacad01b38a18a47bac14a0695f246bc76c1b06c0eeb8eb0dc825ab0c8e0
ARG ANDROID_BUILD_TOOLS_VERSION=37.0.0
ARG ANDROID_BUILD_TOOLS_ZIP=build-tools_r37_linux.zip
ARG ANDROID_BUILD_TOOLS_SHA256=01af179347cbcd9c208b7f8171f7b21f6dd1d2f85bcd15e88caa51d5d7b86060
ARG ANDROID_PLATFORM_TOOLS_ZIP=platform-tools_r37.0.1-linux.zip
ARG ANDROID_PLATFORM_TOOLS_SHA256=d230f13842f60f782a8645f9c813f8f845bf36089ea7289f28c48f17979313f1
ENV ANDROID_HOME=/usr/local/lib/android/sdk \
    ANDROID_SDK_ROOT=/usr/local/lib/android/sdk
RUN set -eux; \
    base=https://dl.google.com/android/repository; \
    mkdir -p "$ANDROID_HOME/platforms" "$ANDROID_HOME/build-tools" /tmp/android; \
    for z in "$ANDROID_PLATFORM_ZIP:$ANDROID_PLATFORM_SHA256" \
             "$ANDROID_TEST_PLATFORM_ZIP:$ANDROID_TEST_PLATFORM_SHA256" \
             "$ANDROID_BUILD_TOOLS_ZIP:$ANDROID_BUILD_TOOLS_SHA256" \
             "$ANDROID_PLATFORM_TOOLS_ZIP:$ANDROID_PLATFORM_TOOLS_SHA256"; do \
      curl -fsSL -o "/tmp/android/${z%%:*}" "$base/${z%%:*}"; \
      echo "${z##*:}  /tmp/android/${z%%:*}" | sha256sum -c -; \
    done; \
    for p in "$ANDROID_PLATFORM_ZIP:$ANDROID_PLATFORM_DIR" \
             "$ANDROID_TEST_PLATFORM_ZIP:$ANDROID_TEST_PLATFORM_DIR"; do \
      unzip -q "/tmp/android/${p%%:*}" -d /tmp/android/platform; \
      mv "/tmp/android/platform/${p##*:}" "$ANDROID_HOME/platforms/${p##*:}"; \
    done; \
    unzip -q "/tmp/android/$ANDROID_BUILD_TOOLS_ZIP" -d /tmp/android/build-tools; \
    mv /tmp/android/build-tools/* "$ANDROID_HOME/build-tools/$ANDROID_BUILD_TOOLS_VERSION"; \
    unzip -q "/tmp/android/$ANDROID_PLATFORM_TOOLS_ZIP" -d "$ANDROID_HOME"; \
    rm -rf /tmp/android

# The runner user, uid 1001 as ARC's pods run it, with passwordless sudo.
RUN useradd --create-home --uid 1001 --shell /bin/bash runner \
 && echo 'runner ALL=(ALL) NOPASSWD:ALL' >/etc/sudoers.d/runner \
 && chmod 0440 /etc/sudoers.d/runner

WORKDIR /home/runner
# ~/.cache is made here, owned by runner, because the scale set mounts the
# cache PVC beneath it (~/.cache/bazel-repo, ~/.cache/bazelisk): left out, the
# container runtime creates it root-owned and Bazel cannot write ~/.cache/bazel.
RUN curl -fsSL -o runner.tar.gz \
      "https://github.com/actions/runner/releases/download/v${RUNNER_VERSION}/actions-runner-linux-x64-${RUNNER_VERSION}.tar.gz" \
 && echo "${RUNNER_SHA256}  runner.tar.gz" | sha256sum -c - \
 && tar -xzf runner.tar.gz \
 && rm runner.tar.gz \
 && ./bin/installdependencies.sh \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /home/runner/.cache \
 && chown -R runner:runner /home/runner

USER runner
# ARC starts /home/runner/run.sh itself (the scale set's container command).
