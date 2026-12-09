# Copyright (c) 2026 VitruvianSoftware
#
# SPDX-License-Identifier: MIT

"""Autonomous, robust PR check monitoring, merge queue, and post-merge pipeline verification.

  bazel run //tools/watch-pr -- <pr-number|branch|sha> [options]

Exit codes:
  0: Success (all checks passed, landed on main, post-merge pipeline green).
  1: Check or workflow failure (diagnostic logs printed).
  2: Timeout reached.
  3: Invalid argument or configuration error.
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

rust_library(
    name = "watch_pr_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = [
            "src/main.rs",
            "src/probe.rs",
        ],
    ),
    crate_name = "watch_pr",
    crate_root = "src/lib.rs",
    edition = "2021",
    # Keeps opt-level=3: the arith evaluator recurses deeply and overflows the
    # thread stack at opt-level=0, so dev builds of the tool would crash too.
    rustc_flags = ["-Copt-level=3"],
    deps = [
        "//packages/pycompat/vitruvian-pyjson:vitruvian_pyjson",
        "@crates//:serde_json",
    ],
)

rust_binary(
    name = "watch-pr",
    srcs = ["src/main.rs"],
    edition = "2021",
    # Keeps opt-level=3 to match watch_pr_lib (stack overflow at opt-level=0).
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
    deps = [":watch_pr_lib"],
)

rust_binary(
    name = "watch-pr-probe",
    testonly = True,
    srcs = ["src/probe.rs"],
    edition = "2021",
    deps = [":watch_pr_lib"],
)

rust_test(
    name = "watch_pr_lib_test",
    size = "small",
    crate = ":watch_pr_lib",
    edition = "2021",
    # Keeps opt-level=3: arith::tests::bash_messages overflows the thread stack at opt-level=0.
    rustc_flags = ["-Copt-level=3"],
)

# Runs the built binary against a fake gh/git, so the merge-queue phase is
# tested end to end (tests/queue_test.rs).
rust_test(
    name = "queue_test",
    size = "small",
    srcs = ["tests/queue_test.rs"],
    data = [":watch-pr"],
    edition = "2021",
    env = {"WATCH_PR_BIN": "$(rootpath :watch-pr)"},
)

# The post-merge phase end to end: token refresh and the batched-push verdict
# (tests/post_merge_test.rs).
rust_test(
    name = "post_merge_test",
    size = "small",
    srcs = ["tests/post_merge_test.rs"],
    data = [":watch-pr"],
    edition = "2021",
    env = {"WATCH_PR_BIN": "$(rootpath :watch-pr)"},
)

test_suite(
    name = "watch-pr_test",
    tests = [
        ":post_merge_test",
        ":queue_test",
        ":watch_pr_lib_test",
    ],
)
