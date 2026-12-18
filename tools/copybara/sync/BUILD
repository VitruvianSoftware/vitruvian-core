# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

rust_library(
    name = "copybara_sync_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    crate_name = "copybara_sync",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "//packages/gocompat:vitruvian_gocompat",
        "//packages/pycompat/vitruvian-pycompat:vitruvian_pycompat",
    ],
)

# `bazel run //tools/copybara/sync -- <export|import> <component>` and
# `... -- import_pr <component> <pr-number>`: what the Copybara workflows run.
rust_binary(
    name = "sync",
    srcs = ["src/main.rs"],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [":copybara_sync_lib"],
)

rust_test(
    name = "sync_test",
    size = "small",
    crate = ":copybara_sync_lib",
    data = ["//tools/copybara:copy.bara.sky"],
    edition = "2021",
    # mirror_url is checked against every component in the real config.
    env = {"COPY_BARA_SKY": "$(rootpath //tools/copybara:copy.bara.sky)"},
)

test_suite(
    name = "copybara_sync_lib_test",
    tests = [":sync_test"],
)

# The sources, for //packages/pycompat/vitruvian-pycompat:rustc_build_test:
# _copybara-export.yaml builds this tool with plain rustc, no Bazel.
filegroup(
    name = "rust_sources",
    srcs = glob(["src/**/*.rs"]),
    visibility = ["//packages/pycompat/vitruvian-pycompat:__pkg__"],
)
