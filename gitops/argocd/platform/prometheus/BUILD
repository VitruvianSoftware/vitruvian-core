# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("//tools/gitops:defs.bzl", "gitops_manifest")

# gazelle:ignore

gitops_manifest(
    name = "prometheus",
    manifests = ["applicationset.yaml"],
)

exports_files(
    ["applicationset.yaml"],
    visibility = ["//tools/ci/prometheus-rule-tests:__pkg__"],
)

rust_library(
    name = "prometheus_values_lib",
    srcs = [
        "src/lib.rs",
    ],
    crate_name = "prometheus_values",
    edition = "2021",
    deps = [
        "//tools/gitops/values-yaml:values_yaml",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "prometheus_values_test",
    size = "small",
    crate = ":prometheus_values_lib",
    data = [
        "applicationset.yaml",
        # The modules each probe job's targets pick.
        "//gitops/argocd/platform/blackbox-exporter:applicationset.yaml",
        "//gitops/argocd/platform/blackbox-exporter:tailnet/configmap.yaml",
    ],
    edition = "2021",
)

# Every hostname of every HTTPRoute under gitops/ is probed by the
# blackbox-http or blackbox-tailnet job. It walks the real source tree rather
# than runfiles: the route files sit in a dozen packages (most in the root
# one) that do not export them, and a file list here would miss the next
# route someone adds, the very gap this test exists for. Because its true
# input is the whole gitops/ tree, which Bazel cannot see, it is never cached
# ("external") and needs the source tree on disk ("no-remote-exec").
rust_test(
    name = "http_route_coverage_test",
    size = "small",
    srcs = ["src/http_route_coverage_test.rs"],
    data = ["applicationset.yaml"],
    edition = "2021",
    tags = [
        "external",
        "no-remote-exec",
    ],
    deps = [
        ":prometheus_values_lib",
        "@crates//:serde_json",
    ],
)

# HeadscalePinnedNodeOffline's tailnet IPs are the fedora/nuc9i5/nuc9i9 hosts
# pinned in ../headscale/policy.hujson. That package does not export the file
# (and its BUILD is a protected path), so, like http_route_coverage_test, this
# reads it from the real source tree found through applicationset.yaml: never
# cached ("external"), and it needs the tree on disk ("no-remote-exec").
rust_test(
    name = "pinned_node_ips_test",
    size = "small",
    srcs = ["src/pinned_node_ips_test.rs"],
    data = ["applicationset.yaml"],
    edition = "2021",
    tags = [
        "external",
        "no-remote-exec",
    ],
    deps = [
        ":prometheus_values_lib",
        "@crates//:serde_json",
    ],
)
