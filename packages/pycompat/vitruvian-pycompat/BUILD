# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Python's string, error, json and argparse behaviour for the Rust ports of Python tools.

No third-party crates, so any tool can link it whatever crate hub it uses.
"""

# Hand-written: gazelle cannot resolve the generator's test importing its
# script from this dash-named directory.
# gazelle:ignore

load("@aspect_rules_py//py:defs.bzl", "py_binary", "py_library")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("@rules_shell//shell:sh_test.bzl", "sh_test")
load("//tools/pytest:defs.bzl", "py_test")

rust_library(
    name = "vitruvian_pycompat",
    srcs = glob(["src/**/*.rs"]),
    crate_name = "vitruvian_pycompat",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
)

rust_test(
    name = "vitruvian_pycompat_test",
    size = "small",
    crate = ":vitruvian_pycompat",
    data = ["testdata/json_golden.jsonl"],
)

# Sources and plain-rustc build helper, for //tools/ci:build_ci_tool_test.
filegroup(
    name = "srcs",
    srcs = glob(["src/**/*.rs"]) + ["rustc-build.sh"],
    visibility = [
        "//packages/upstream-track:__pkg__",
        "//tools/ci:__pkg__",
        "//tools/deploy:__pkg__",
        "//tools/preview:__pkg__",
    ],
)

# rustc-build.sh is the out-of-Bazel build the scheduled workflows,
# package-desktop and build-ci-tool use; this test runs it the way they do.
sh_test(
    name = "rustc_build_test",
    size = "medium",
    srcs = ["rustc_build_test.sh"],
    data = glob(["src/**/*.rs"]) + [
        "rustc-build.sh",
        "//apps/desktop/vitruvian-atrium:upstream_rust_sources",
        "//apps/web/gods-eye-view:upstream_rust_sources",
        "//catalog:srcs",
        "//packages/gocompat:srcs",
        "//packages/jq:srcs",
        "//packages/upstream-track:rust_sources",
        "//tools/agent-app:rust_sources",
        "//tools/agent-roster:rust_sources",
        "//tools/agent-roster:rust_test_data",
        "//tools/claude-cli-pin:rust_sources",
        "//tools/copybara:copy.bara.sky",
        "//tools/copybara/conflict-precheck:rust_sources",
        "//tools/copybara/sync:rust_sources",
        "//tools/dupcheck:rust_sources",
        "//tools/gitops/appset-render:srcs",
        "//tools/license:rust_sources",
        "//tools/lint-naming:rust_sources",
        "//tools/model-prices:rust_sources",
        "//tools/osv-scan:rust_sources",
        "//tools/pipeline-status:rust_sources",
        "//tools/registry-trust:rust_sources",
        "//tools/release-scope:rust_sources",
        "//tools/sync-downloads:rust_sources",
        "@rules_rust//rust/toolchain:current_rust_stdlib_files",
        "@rules_rust//rust/toolchain:current_rust_toolchain",
        "@rules_rust//rust/toolchain:current_rustc_files",
        "@rules_rust//rust/toolchain:current_rustc_lib_files",
    ],
    env = {"REAL_RUSTC": "$(rootpath @rules_rust//rust/toolchain:current_rustc_files)"},
)

# src/unicode_tables.rs, from the pinned Python 3.12 (Unicode 15.0.0):
#   bazel run //packages/pycompat/vitruvian-pycompat:gen_unicode_tables
py_library(
    name = "gen_unicode_tables_lib",
    srcs = ["gen_unicode_tables.py"],
    data = ["src/unicode_tables.rs"],
    imports = ["."],
)

py_binary(
    name = "gen_unicode_tables",
    srcs = ["gen_unicode_tables.py"],
    main = "gen_unicode_tables.py",
)

py_test(
    name = "unicode_tables_current_test",
    size = "small",
    srcs = ["gen_unicode_tables_test.py"],
    deps = [":gen_unicode_tables_lib"],
)
