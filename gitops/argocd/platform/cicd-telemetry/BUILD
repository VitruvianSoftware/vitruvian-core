# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

# gazelle:ignore

filegroup(
    name = "manifests",
    srcs = glob(["*.yaml"]),
    visibility = ["//visibility:public"],
)

DATA_FILES = [
    "collector.yaml",
    "network-policy.yaml",
    "//gitops/argocd/applications:cicd-telemetry.yaml",
]

rust_library(
    name = "collector_config_lib",
    srcs = [
        "src/lib.rs",
    ],
    crate_name = "collector_config",
    edition = "2021",
    deps = [
        "//tools/gitops/values-yaml:values_yaml",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "collector_config_test",
    size = "small",
    crate = ":collector_config_lib",
    data = DATA_FILES,
    edition = "2021",
    # The collector's runner types are checked against the pool rule of the
    # `merge-queue-stats --runners` report.
    deps = ["//tools/merge-queue-stats:merge_queue_stats_lib"],
)
