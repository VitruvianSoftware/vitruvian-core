# gazelle:exclude defs.bzl
#
# Local + CI deploy tooling: the blue-green Cloud Run rollout as a bazel target.
#
# //tools/deploy:cloud-run runs the candidate -> smoke -> promote sequence for a
# Cloud Run app stack, reusing //tools/pulumi:pulumi-cmd for the apply (so
# auth, GCP identity, and the Pulumi backend resolve exactly as `bazel run
# //<app>:up`). It is the single source of truth the reusable deploy workflow
# calls, so the same rollout runs from a workstation when GitHub Actions is down.
#
# cloud_run_deploy (defs.bzl) bakes an app's fixed params into a per-app :deploy
# target, e.g. `bazel run //apps/suites/vitruvian-tabs/infra/app:deploy -- --env development
# --project <p> --image-digest <d>`. defs.bzl is gazelle:exclude'd (no
# bzl_library) to match //tools/pulumi:defs.bzl and //tools/oci.

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("@rules_shell//shell:sh_test.bzl", "sh_test")

# The sequencer, in Rust (src/).
rust_library(
    name = "deploy_lib",
    srcs = ["src/lib.rs"],
    crate_name = "deploy",
    crate_root = "src/lib.rs",
    edition = "2021",
    # vitruvian-tabs-deploy-preflight reuses serving_revision, so both agree on "live".
    visibility = ["//tools/ci:__pkg__"],
    deps = [
        "//packages/pycompat/vitruvian-pycompat:vitruvian_pycompat",
        "//tools/shell-compat:shell_compat",
    ],
)

# Generic sequencer: the operator passes every parameter as a flag.
rust_binary(
    name = "cloud-run",
    srcs = ["src/main.rs"],
    # It runs //tools/pulumi:pulumi-cmd, which inherits these and mints GCP
    # tokens with //tools/gcp-token, as the pulumi_project() targets do.
    # cloud_run_deploy (defs.bzl) passes the same two to its per-app targets.
    data = [
        "//tools/gcp-token",
        "//tools/pulumi:pulumi-cmd",
    ],
    edition = "2021",
    env = {
        "VITRUVIAN_GCP_TOKEN_BIN": "$(rootpath //tools/gcp-token)",
        "VITRUVIAN_PULUMI_CMD_BIN": "$(rootpath //tools/pulumi:pulumi-cmd)",
    },
    visibility = ["//visibility:public"],
    deps = [
        ":deploy_lib",
        "//tools/shell-compat:shell_compat",
    ],
)

# What every cloud_run_deploy() `<name>_launcher_test` runs: the app's real
# :deploy target, against a stub pulumi-cmd and gcloud (src/launcher_check.rs).
rust_binary(
    name = "launcher-check",
    srcs = ["src/launcher_check.rs"],
    edition = "2021",
    visibility = ["//visibility:public"],
)

# The #[cfg(test)] unit tests in src/.
rust_test(
    name = "deploy_lib_test",
    size = "small",
    crate = ":deploy_lib",
    edition = "2021",
)

test_suite(
    name = "cloud-run_test",
    tests = [":deploy_lib_test"],
)

sh_test(
    name = "rustc_build_deploy_test",
    size = "medium",
    srcs = ["rustc_build_deploy_test.sh"],
    data = glob(["src/**/*.rs"]) + [
        "rustc-build-deploy.sh",
        "//packages/pycompat/vitruvian-pycompat:srcs",
        "//tools/ci:vitruvian_tabs_deploy_preflight_srcs",
        "//tools/gcp-token:rust_sources",
        "//tools/pulumi:rust_sources",
        "//tools/shell-compat:src/lib.rs",
        "@rules_rust//rust/toolchain:current_rust_stdlib_files",
        "@rules_rust//rust/toolchain:current_rust_toolchain",
        "@rules_rust//rust/toolchain:current_rustc_files",
        "@rules_rust//rust/toolchain:current_rustc_lib_files",
    ],
    env = {"REAL_RUSTC": "$(rootpath @rules_rust//rust/toolchain:current_rustc_files)"},
)
