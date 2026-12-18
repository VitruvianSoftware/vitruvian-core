# `bazel run //tools/worktree -- <branch> [base]` — create an isolated git
# worktree that gets its own Bazel server (issue #455); `-- --prune` removes the
# clean, landed, unlocked ones, and landed branches that have no worktree (dry
# run unless `--execute`).
#
# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("@rules_shell//shell:sh_binary.bzl", "sh_binary")
load("@rules_shell//shell:sh_test.bzl", "sh_test")

exports_files([
    "cleanup-worktree.sh",
    "init-worktree.sh",
])

sh_binary(
    name = "init-worktree",
    srcs = ["init-worktree.sh"],
    visibility = ["//visibility:public"],
)

sh_binary(
    name = "cleanup-worktree",
    srcs = ["cleanup-worktree.sh"],
    visibility = ["//visibility:public"],
)

rust_library(
    name = "worktree_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    crate_root = "src/lib.rs",
    edition = "2021",
)

rust_binary(
    name = "worktree",
    srcs = ["src/main.rs"],
    # --remove --delete-branch and --prune gate on `landed --branch`.
    data = [
        "//tools/landed",
        "//tools/landed:landed.sh",
    ],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [":worktree_lib"],
)

rust_test(
    name = "worktree_lib_test",
    size = "small",
    crate = ":worktree_lib",
    data = [
        "cleanup-worktree.sh",
        "init-worktree.sh",
        ":worktree",
    ],
    edition = "2021",
)

sh_test(
    name = "bazel_wrapper_test",
    size = "small",
    srcs = ["bazel_wrapper_test.sh"],
    data = ["//tools:bazel"],
)

test_suite(
    name = "worktree_test",
    tests = [
        ":bazel_wrapper_test",
        ":worktree_lib_test",
    ],
)
