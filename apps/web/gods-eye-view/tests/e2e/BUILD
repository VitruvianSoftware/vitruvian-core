# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//apps/web/gods-eye-view:__subpackages__"])

exports_files(glob(["src/**/*.rs"]))

# What the tests read. They read the source tree (tags = ["local"]): the checks
# span the app, its gitops manifests and root files, too many to sandbox. So
# only what is declared here is visible to Bazel and to the planner, and a test
# that reads a workflow it does not declare would never be selected by a change
# to it. runner.rs refuses to read an undeclared .github/workflows file under
# Bazel, so that fails loudly instead (#6449).
_DATA = [
    "//apps/web/gods-eye-view:BUILD.bazel",
    "//.github/workflows:_node-image-build.yaml",
    "//.github/workflows:gods-eye-view-image.yaml",
]

rust_library(
    name = "e2e_lib",
    srcs = glob(["src/*.rs"]),
    crate_name = "gods_eye_view_e2e",
    crate_root = "src/lib.rs",
    edition = "2021",
)

rust_binary(
    name = "runner",
    srcs = ["src/bin/run_e2e_tests.rs"],
    edition = "2021",
    deps = [":e2e_lib"],
)

rust_binary(
    name = "tier1_feature_test_rs",
    srcs = ["src/bin/tier1_feature_test.rs"],
    edition = "2021",
    deps = [":e2e_lib"],
)

rust_binary(
    name = "tier2_boundary_test_rs",
    srcs = ["src/bin/tier2_boundary_test.rs"],
    edition = "2021",
    deps = [":e2e_lib"],
)

rust_binary(
    name = "tier3_combination_test_rs",
    srcs = ["src/bin/tier3_combination_test.rs"],
    edition = "2021",
    deps = [":e2e_lib"],
)

rust_binary(
    name = "tier4_scenario_test_rs",
    srcs = ["src/bin/tier4_scenario_test.rs"],
    edition = "2021",
    deps = [":e2e_lib"],
)

rust_binary(
    name = "tier5_adversarial_test_rs",
    srcs = ["src/bin/tier5_adversarial_test.rs"],
    edition = "2021",
    deps = [":e2e_lib"],
)

rust_test(
    name = "run_e2e_tests",
    size = "small",
    crate = ":e2e_lib",
    data = _DATA,
    edition = "2021",
    tags = ["local"],
)

rust_test(
    name = "tier1_feature_test",
    size = "small",
    srcs = ["src/bin/tier1_feature_test.rs"],
    data = _DATA,
    edition = "2021",
    tags = ["local"],
    deps = [":e2e_lib"],
)

rust_test(
    name = "tier2_boundary_test",
    size = "small",
    srcs = ["src/bin/tier2_boundary_test.rs"],
    data = _DATA,
    edition = "2021",
    tags = ["local"],
    deps = [":e2e_lib"],
)

rust_test(
    name = "tier3_combination_test",
    size = "small",
    srcs = ["src/bin/tier3_combination_test.rs"],
    data = _DATA,
    edition = "2021",
    tags = ["local"],
    deps = [":e2e_lib"],
)

rust_test(
    name = "tier4_scenario_test",
    size = "small",
    srcs = ["src/bin/tier4_scenario_test.rs"],
    data = _DATA,
    edition = "2021",
    tags = ["local"],
    deps = [":e2e_lib"],
)

rust_test(
    name = "tier5_adversarial_test",
    size = "small",
    srcs = ["src/bin/tier5_adversarial_test.rs"],
    data = _DATA,
    edition = "2021",
    tags = ["local"],
    deps = [":e2e_lib"],
)
