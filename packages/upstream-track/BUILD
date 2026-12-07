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
    srcs = ["src/lib.rs"],
    crate_name = "vitruvian_upstream_track",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
)

rust_test(
    name = "vitruvian_upstream_track_test",
    size = "small",
    crate = ":vitruvian_upstream_track",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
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
