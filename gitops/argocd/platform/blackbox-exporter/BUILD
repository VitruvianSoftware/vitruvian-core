# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

load("//tools/gitops:defs.bzl", "gitops_manifest")

# gazelle:ignore

gitops_manifest(
    name = "blackbox-exporter",
    manifests = [
        "applicationset.yaml",
        "applicationset-tailnet.yaml",
        "tailnet/configmap.yaml",
        "tailnet/deployment.yaml",
        "tailnet/service.yaml",
    ],
)

# The probe modules each Prometheus blackbox job picks from, checked by
# prometheus_values_test against the jobs' targets.
exports_files(
    [
        "applicationset.yaml",
        "tailnet/configmap.yaml",
    ],
    visibility = ["//gitops/argocd/platform/prometheus:__pkg__"],
)
