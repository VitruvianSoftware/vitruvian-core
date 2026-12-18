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

"""Shared upstream-tracking library, CLI entrypoints, and Bazel macro.

Consumers use the `upstream_tracking` macro in defs.bzl to wire `:track_upstream`
and `:upstream_test` with zero duplicated Rust code.
"""

# gazelle:ignore

load("@bazel_skylib//:bzl_library.bzl", "bzl_library")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("@rules_shell//shell:sh_test.bzl", "sh_test")
load(":defs.bzl", "upstream_tracking")

exports_files(
    [
        "src/main.rs",
        "src/test_main.rs",
    ],
    visibility = ["//visibility:public"],
)

rust_library(
    name = "vitruvian_upstream_track",
    srcs = [
        "src/build_config.rs",
        "src/lib.rs",
    ],
    crate_name = "vitruvian_upstream_track",
    crate_root = "src/lib.rs",
    edition = "2021",
    visibility = ["//visibility:public"],
)

rust_test(
    name = "vitruvian_upstream_track_test",
    size = "small",
    crate = ":vitruvian_upstream_track",
    # build_config's tests read this package's own upstream_tracking call.
    data = ["BUILD"],
    edition = "2021",
)

# The tracker's sources and this BUILD file (its tests read it), for the
# plain-rustc builds: run-target.sh and
# //packages/pycompat/vitruvian-pycompat:rustc_build_test.
filegroup(
    name = "rust_sources",
    srcs = glob(["src/*.rs"]) + ["BUILD"],
    visibility = ["//packages/pycompat/vitruvian-pycompat:__pkg__"],
)

# run-target.sh is how the daily upstream watch runs a tracker without Bazel
# (.github/workflows/_upstream-watch.yaml). This builds every tracker a
# *-upstream-watch.yaml names that way, outside Bazel's environment, and runs
# its --help and its offline check. A new watch workflow fails here until its
# tracker's files are listed below.
sh_test(
    name = "run_target_test",
    size = "medium",
    srcs = ["run_target_test.sh"],
    data = [
        "run-target.sh",
        ":rust_sources",
        "//:workflow_files",
        "//apps/desktop/vitruvian-atrium:upstream_rust_sources",
        "//apps/embedded/tinkerglass:track_upstream_build_config",
        "//apps/extensions/atrium/vitruvian-hub:track_upstream_build_config",
        "//apps/extensions/atrium/vitruvian-pilot:track_upstream_build_config",
        "//apps/extensions/atrium/vitruvian-scribe:track_upstream_build_config",
        "//apps/extensions/chrome/vitruvian-userkit:track_stylus_build_config",
        "//apps/extensions/chrome/vitruvian-userkit:track_violentmonkey_build_config",
        "//apps/web/gods-eye-view:upstream_rust_sources",
        "//packages/pycompat/vitruvian-pycompat:srcs",
        "@rules_rust//rust/toolchain:current_rust_stdlib_files",
        "@rules_rust//rust/toolchain:current_rust_toolchain",
        "@rules_rust//rust/toolchain:current_rustc_files",
        "@rules_rust//rust/toolchain:current_rustc_lib_files",
    ],
    env = {"RUSTC": "$(RUSTC)"},
    toolchains = ["@rules_rust//rust/toolchain:current_rust_toolchain"],
)

bzl_library(
    name = "defs",
    srcs = ["defs.bzl"],
    visibility = ["//visibility:public"],
    deps = ["@rules_rust//rust:bzl_lib"],
)

# Smoke-tests the Starlark macro, src/main.rs, and src/test_main.rs end to end.
upstream_tracking(
    name = "sample_track_upstream",
    changes = "testdata/sample-local-changes.tsv",
    local_subdir = "testdata/sample-upstream",
    required_paths = [
        "promo/video.bin",
        "web/dist/index.html",
        "server/paths.py",
    ],
    test_name = "sample_upstream_test",
    upstream_name = "SampleUpstream",
    upstream_url = "https://example.invalid/sample/upstream",
    watch_hints = {
        "web/": "Rebuild upstream/web/dist/",
    },
)
