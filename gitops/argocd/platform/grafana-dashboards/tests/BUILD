# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

_DASHBOARDS_DATA = [
    "//gitops/argocd/platform/grafana-dashboards:grafana-dashboards-files",
]

rust_library(
    name = "grafana_dashboards_tests_lib",
    srcs = [
        "src/ci_pipelines.rs",
        "src/lib.rs",
        "src/queue_targets.rs",
        "src/runner.rs",
        "src/tier1.rs",
        "src/tier2.rs",
        "src/tier3.rs",
        "src/tier4.rs",
    ],
    crate_name = "grafana_dashboards_tests",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "//tools/gitops/values-yaml:values_yaml",
        "@crates//:serde",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "grafana_dashboards_tests_lib_test",
    size = "small",
    crate = ":grafana_dashboards_tests_lib",
    # queue_targets.rs reads the targets doc and two workflows beside the
    # dashboards: the CI dashboard's "Queue targets" row has to stay true to them.
    data = _DASHBOARDS_DATA + ["//:queue_targets_sources"],
    edition = "2021",
)

rust_binary(
    name = "runner",
    srcs = ["src/bin/runner.rs"],
    data = _DASHBOARDS_DATA,
    edition = "2021",
    deps = [":grafana_dashboards_tests_lib"],
)

rust_test(
    name = "tier1_schema_test",
    size = "small",
    srcs = ["src/bin/tier1_schema_test.rs"],
    data = _DASHBOARDS_DATA,
    edition = "2021",
    use_libtest_harness = False,
    deps = [":grafana_dashboards_tests_lib"],
)

rust_test(
    name = "tier2_promql_test",
    size = "small",
    srcs = ["src/bin/tier2_promql_test.rs"],
    data = _DASHBOARDS_DATA,
    edition = "2021",
    use_libtest_harness = False,
    deps = [":grafana_dashboards_tests_lib"],
)

rust_test(
    name = "tier3_integration_test",
    size = "small",
    srcs = ["src/bin/tier3_integration_test.rs"],
    data = _DASHBOARDS_DATA,
    edition = "2021",
    use_libtest_harness = False,
    deps = [":grafana_dashboards_tests_lib"],
)

rust_test(
    name = "tier4_telemetry_test",
    size = "medium",
    srcs = ["src/bin/tier4_telemetry_test.rs"],
    data = _DASHBOARDS_DATA,
    edition = "2021",
    tags = ["manual"],
    use_libtest_harness = False,
    deps = [":grafana_dashboards_tests_lib"],
)

rust_test(
    name = "runner_test",
    size = "medium",
    srcs = ["src/bin/runner.rs"],
    data = _DASHBOARDS_DATA,
    edition = "2021",
    tags = ["manual"],
    use_libtest_harness = False,
    deps = [":grafana_dashboards_tests_lib"],
)

rust_test(
    name = "ci_pipelines_test",
    size = "small",
    srcs = ["src/bin/ci_pipelines_test.rs"],
    data = _DASHBOARDS_DATA,
    edition = "2021",
    use_libtest_harness = False,
    deps = [":grafana_dashboards_tests_lib"],
)
