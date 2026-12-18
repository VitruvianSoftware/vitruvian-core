# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

rust_library(
    name = "conflict_precheck_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    crate_name = "conflict_precheck",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = ["//packages/gocompat:vitruvian_gocompat"],
)

# `bazel run //tools/copybara/conflict-precheck`. _copybara-export.yaml builds
# the same sources with plain rustc (see :rust_sources) and runs that.
rust_binary(
    name = "conflict-precheck",
    srcs = ["src/main.rs"],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [":conflict_precheck_lib"],
)

alias(
    name = "conflict_precheck",
    actual = ":conflict-precheck",
    visibility = ["//visibility:public"],
)

rust_test(
    name = "conflict-precheck_test",
    size = "small",
    crate = ":conflict_precheck_lib",
    edition = "2021",
)

test_suite(
    name = "conflict_precheck_test",
    tests = [":conflict-precheck_test"],
)

test_suite(
    name = "conflict_precheck_lib_test",
    tests = [":conflict-precheck_test"],
)

# The sources, for //packages/pycompat/vitruvian-pycompat:rustc_build_test:
# _copybara-export.yaml builds this tool with plain rustc, no Bazel.
filegroup(
    name = "rust_sources",
    srcs = glob(["src/**/*.rs"]),
    visibility = ["//packages/pycompat/vitruvian-pycompat:__pkg__"],
)
