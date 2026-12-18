# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Ephemeral PR preview tooling: Neon database branches, the preview deploy,
and the sticky PR comment.

  bazel run //tools/preview:neon-branch -- create --project-id <p> --branch-name <b>
  bazel run //tools/preview:provision-preview -- --app <app> --pr <n> --dry-run
  bazel run //tools/preview:pr-comment -- --pr <n> --app <app> --status ready --dry-run
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("@rules_shell//shell:sh_test.bzl", "sh_test")

package(default_visibility = ["//visibility:public"])

# The three tools' logic, over vitruvian_jq and shell_compat.
rust_library(
    name = "preview_lib",
    srcs = [
        "src/common.rs",
        "src/lib.rs",
        "src/neon_branch.rs",
        "src/pr_comment.rs",
        "src/provision_preview.rs",
    ],
    crate_name = "preview",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "//packages/jq:vitruvian_jq",
        "//tools/shell-compat:shell_compat",
    ],
)

rust_binary(
    name = "neon-branch",
    srcs = ["src/bin/neon_branch.rs"],
    edition = "2021",
    deps = [
        ":preview_lib",
        "//tools/shell-compat:shell_compat",
    ],
)

rust_binary(
    name = "provision-preview",
    srcs = ["src/bin/provision_preview.rs"],
    data = [
        ":neon-branch",
        ":pr-comment",
    ],
    edition = "2021",
    deps = [
        ":preview_lib",
        "//tools/shell-compat:shell_compat",
    ],
)

rust_binary(
    name = "pr-comment",
    srcs = ["src/bin/pr_comment.rs"],
    edition = "2021",
    deps = [
        ":preview_lib",
        "//tools/shell-compat:shell_compat",
    ],
)

rust_test(
    name = "preview_lib_test",
    size = "small",
    crate = ":preview_lib",
    edition = "2021",
)

test_suite(
    name = "neon-branch_test",
    tests = [":preview_lib_test"],
)

test_suite(
    name = "provision-preview_test",
    tests = [":preview_lib_test"],
)

test_suite(
    name = "pr-comment_test",
    tests = [
        ":preview_lib_test",
        ":rustc_build_pr_comment_test",
    ],
)

# preview-teardown.yaml's reap job sets up no Bazel and builds pr-comment with
# plain rustc through rustc-build-pr-comment.sh. This runs that script with
# Bazel's rustc on every PR, so plain-rustc drift fails presubmit, not the
# teardown.
sh_test(
    name = "rustc_build_pr_comment_test",
    size = "medium",
    srcs = ["rustc_build_pr_comment_test.sh"],
    data = glob(["src/**/*.rs"]) + [
        "rustc-build-pr-comment.sh",
        "//packages/jq:srcs",
        "//packages/pycompat/vitruvian-pycompat:srcs",
        "//tools/shell-compat:src/lib.rs",
        "@rules_rust//rust/toolchain:current_rust_stdlib_files",
        "@rules_rust//rust/toolchain:current_rust_toolchain",
        "@rules_rust//rust/toolchain:current_rustc_files",
        "@rules_rust//rust/toolchain:current_rustc_lib_files",
    ],
    env = {"REAL_RUSTC": "$(rootpath @rules_rust//rust/toolchain:current_rustc_files)"},
)
