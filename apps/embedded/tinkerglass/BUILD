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

"""TinkerGlass — open-source mod platform for DJI Goggles 3 (AGPL-3.0-or-later).

Hand-written: Gazelle does not manage upstream's isolated pnpm/NDK layout.
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("@rules_shell//shell:sh_binary.bzl", "sh_binary")
load("@rules_shell//shell:sh_test.bzl", "sh_test")
load("//packages/upstream-track:defs.bzl", "upstream_tracking")
load("//tools/delivery:defs.bzl", "delivery")
load(":version.bzl", "TINKERGLASS_VERSION")

package(default_visibility = ["//apps/embedded/tinkerglass:__subpackages__"])

_NDK_FILES = select({
    "@platforms//os:macos": ["@androidndk//toolchains/llvm/prebuilt/darwin-x86_64:all_files"],
    "@platforms//os:linux": ["@androidndk//toolchains/llvm/prebuilt/linux-x86_64:all_files"],
})

_UPSTREAM_CORE_SRCS = glob(
    [
        "contract/**",
        "device/**",
        "mods/**",
        "host/cli/**",
        "host/core/**",
        "host/release/**",
    ],
    exclude = [
        "host/web/**",
        "**/node_modules/**",
    ],
) + [
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "bin/tg.js",
    "tsconfig.json",
]

_UPSTREAM_WEB_SRCS = glob(
    [
        "host/web/**",
    ],
    exclude = [
        "host/web/build/**",
        "host/web/.svelte-kit/**",
        "host/web/static/bundle/**",
        "**/node_modules/**",
    ],
)

_UPSTREAM_ALL_SRCS = _UPSTREAM_CORE_SRCS + _UPSTREAM_WEB_SRCS + [
    "LICENSE",
    "NOTICE",
    "THIRD-PARTY-NOTICES",
    "host/leftovers.ts",
    "host/leftovers.test.ts",
    "host/testing.ts",
] + glob(["host/proxy/**"])

# mod-release-workflow.test.ts reads .github/workflows/mod-release.yml, which
# local-changes.tsv excludes alongside the rest of upstream .github/.
filegroup(
    name = "upstream_test_srcs",
    srcs = [
        s
        for s in _UPSTREAM_ALL_SRCS
        if s != "host/cli/test/mod-release-workflow.test.ts"
    ],
)

# Device bundle (tinkerglass-<version>.zip + bundle.json) built hermetically
# against @androidndk + Bazel Node + isolated pnpm-lock.yaml.
genrule(
    name = "bundle",
    srcs = _UPSTREAM_CORE_SRCS + _NDK_FILES,
    outs = [
        "bundle/tinkerglass-" + TINKERGLASS_VERSION + ".zip",
        "bundle/bundle.json",
    ],
    cmd = "TG_NODE='$(NODE_PATH)' TG_PNPM='$(location @pnpm//:pnpm)' $(location host_tools/scripts/tg_bazel.sh) bundle apps/embedded/tinkerglass $(location bundle/tinkerglass-" + TINKERGLASS_VERSION + ".zip) $(location bundle/bundle.json)",
    tags = [
        "local",
        "manual",
        "no-remote-exec",
        "requires-network",
    ],
    toolchains = ["@nodejs_toolchains//:resolved_toolchain"],
    tools = [
        "host_tools/scripts/tg_bazel.sh",
        "@nodejs_toolchains//:resolved_toolchain",
        "@pnpm",
    ],
)

# Static SvelteKit site built against :bundle (tarred directory output).
genrule(
    name = "web",
    srcs = _UPSTREAM_CORE_SRCS + _UPSTREAM_WEB_SRCS + [
        "bundle/tinkerglass-" + TINKERGLASS_VERSION + ".zip",
    ],
    outs = ["web/tinkerglass-web.tar"],
    cmd = "TG_NODE='$(NODE_PATH)' TG_PNPM='$(location @pnpm//:pnpm)' $(location host_tools/scripts/tg_bazel.sh) web apps/embedded/tinkerglass $(location bundle/tinkerglass-" + TINKERGLASS_VERSION + ".zip) $@",
    tags = [
        "local",
        "manual",
        "no-remote-exec",
        "requires-network",
    ],
    toolchains = ["@nodejs_toolchains//:resolved_toolchain"],
    tools = [
        "host_tools/scripts/tg_bazel.sh",
        "@nodejs_toolchains//:resolved_toolchain",
        "@pnpm",
    ],
)

# Full release zip (device bundle + static site + serve.mjs + LICENSE/NOTICE/README.txt)
# matching upstream .github/workflows/release.yml, plus .sha256.
genrule(
    name = "release_zip",
    srcs = _UPSTREAM_CORE_SRCS + [
        "LICENSE",
        "NOTICE",
        "THIRD-PARTY-NOTICES",
        "bundle/tinkerglass-" + TINKERGLASS_VERSION + ".zip",
        "web/tinkerglass-web.tar",
    ],
    outs = [
        "tinkerglass-" + TINKERGLASS_VERSION + ".zip",
        "tinkerglass-" + TINKERGLASS_VERSION + ".zip.sha256",
    ],
    cmd = "TG_NODE='$(NODE_PATH)' TG_PNPM='$(location @pnpm//:pnpm)' $(location host_tools/scripts/tg_bazel.sh) release_zip apps/embedded/tinkerglass $(location bundle/tinkerglass-" + TINKERGLASS_VERSION + ".zip) $(location web/tinkerglass-web.tar) $(location tinkerglass-" + TINKERGLASS_VERSION + ".zip) $(location tinkerglass-" + TINKERGLASS_VERSION + ".zip.sha256)",
    tags = [
        "local",
        "manual",
        "no-remote-exec",
        "requires-network",
    ],
    toolchains = ["@nodejs_toolchains//:resolved_toolchain"],
    tools = [
        "host_tools/scripts/tg_bazel.sh",
        "@nodejs_toolchains//:resolved_toolchain",
        "@pnpm",
    ],
)

# Interactive `./tg` launcher wired with Bazel's hermetic @androidndk and Node 26.
# Named `:cli` so it does not shadow the upstream `tg` file in _UPSTREAM_CORE_SRCS.
sh_binary(
    name = "cli",
    srcs = ["host_tools/scripts/tg_bazel.sh"],
    args = ["tg"],
    data = _NDK_FILES + [
        "@nodejs_toolchains//:resolved_toolchain",
        "@pnpm",
    ],
    env = {
        "TG_NODE": "$(NODE_PATH)",
        "TG_PNPM": "$(rootpath @pnpm//:pnpm)",
    },
    tags = [
        "local",
        "manual",
    ],
    toolchains = ["@nodejs_toolchains//:resolved_toolchain"],
)

# Upstream host TypeScript tests (plus Linux/gcc C bridge tests on Linux).
sh_test(
    name = "test",
    size = "small",
    timeout = "moderate",
    srcs = ["host_tools/scripts/tg_bazel.sh"],
    args = [
        "test",
        "apps/embedded/tinkerglass",
    ],
    data = [
        ":upstream_test_srcs",
        "@nodejs_toolchains//:resolved_toolchain",
        "@pnpm",
    ],
    env = {
        "TG_NODE": "$(NODE_PATH)",
        "TG_PNPM": "$(rootpath @pnpm//:pnpm)",
    },
    tags = [
        "local",
        "manual",
        "no-remote-exec",
        "requires-network",
    ],
    toolchains = ["@nodejs_toolchains//:resolved_toolchain"],
)

# ---------------------------------------------------------------------------
# Upstream tracking, version lockstep, and release publishing
# ---------------------------------------------------------------------------

upstream_tracking(
    changes = "local-changes.tsv",
    local_subdir = "",
    strip_mit_header = False,
    sync_doc = "SYNC.md",
    upstream_branch = "main",
    upstream_name = "tinkerglass",
    upstream_url = "https://github.com/tinkerglass-org/tinkerglass",
    watch_hints = {
        "contract/": "Upstream contract schemas or protos changed: verify generated device/host code and release packaging.",
        "device/": "Upstream device C code or SDK changed: rebuild :bundle and :release_zip with @androidndk.",
        "mods/": "Upstream mods changed: rebuild :bundle/:release_zip and re-run bridge/mod tests.",
        "package.json": "Upstream JS dependencies or version changed: keep isolated pnpm-lock.yaml and release-please manifest in sync.",
        "pnpm-lock.yaml": "Upstream isolated pnpm-lock.yaml changed: verify bazel build //apps/embedded/tinkerglass:release_zip.",
    },
)

rust_library(
    name = "publish_lib",
    srcs = ["host_tools/src/publish/lib.rs"],
    crate_name = "publish",
    edition = "2021",
)

rust_binary(
    name = "publish",
    srcs = ["host_tools/src/publish/main.rs"],
    crate_name = "publish_main",
    edition = "2021",
    tags = ["manual"],
    deps = [":publish_lib"],
)

rust_test(
    name = "publish_test",
    size = "small",
    crate = ":publish_lib",
    edition = "2021",
)

rust_test(
    name = "version_test",
    size = "small",
    srcs = ["host_tools/src/version_test.rs"],
    data = [
        ".release-please-manifest.json",
        "package.json",
        "release-please-config.json",
        "version.bzl",
    ],
    edition = "2021",
    env = {
        "PACKAGE_JSON": "$(rootpath package.json)",
        "RP_CONFIG": "$(rootpath release-please-config.json)",
        "RP_MANIFEST": "$(rootpath .release-please-manifest.json)",
        "VERSION_BZL": "$(rootpath version.bzl)",
    },
)

delivery(
    name = "tinkerglass",
    app = "tinkerglass",
    environments = [
        "beta",
        "production",
    ],
    exclude_paths = [
        "apps/embedded/tinkerglass/catalog-info\\.yaml",
        "apps/embedded/tinkerglass/docs/",
        "apps/embedded/tinkerglass/OWNERS",
        "apps/embedded/tinkerglass/CHANGELOG\\.md",
        "apps/embedded/tinkerglass/AGENTS\\.md",
        "apps/embedded/tinkerglass/UPSTREAM\\.md",
        "apps/embedded/tinkerglass/SYNC\\.md",
        "apps/embedded/tinkerglass/local-changes\\.tsv",
        "apps/embedded/tinkerglass/(.*/)?README\\.md$",
    ],
    extra_paths = ["apps/embedded/tinkerglass/"],
    github_environment = "",
    kind = "publish",
    promotion = "release:tinkerglass-v",
    render = "transcribed",
    run = "//apps/embedded/tinkerglass:publish",
)
