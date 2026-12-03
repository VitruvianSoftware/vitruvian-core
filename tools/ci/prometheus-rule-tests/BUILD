# Copyright (c) 2026 VitruvianSoftware
#
# SPDX-License-Identifier: MIT
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

# gazelle:ignore
# gazelle:exclude src

load("@aspect_rules_py//py:defs.bzl", "py_binary")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

exports_files([
    "alertmanager.test.yml",
    "argocd.test.yml",
    "vitruvian-slack-mcp.test.yml",
    "oom.test.yml",
    "cnpg.test.yml",
    "headscale.test.yml",
    "mini-party.test.yml",
    "public-urls.test.yml",
    "vitruvian-relay.test.yml",
])

py_binary(
    name = "pyyaml_python",
    srcs = ["src/pyyaml_exec.py"],
    main = "src/pyyaml_exec.py",
    deps = ["@pip//pyyaml"],
)

RULE_TEST_DATA = [
    ":pyyaml_python",
    "//gitops/argocd/platform/prometheus:applicationset.yaml",
    "@multitool//tools/promtool",
] + glob(["*.test.yml"])

RULE_TEST_ENV = {
    "PROMTOOL": "$(rootpath @multitool//tools/promtool)",
    "PYYAML_PYTHON": "$(rootpath :pyyaml_python)",
}

rust_library(
    name = "prometheus_rule_tests_lib",
    srcs = ["src/lib.rs"],
    crate_name = "prometheus_rule_tests",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    deps = ["//tools/shell-compat:shell_compat"],
)

rust_binary(
    name = "run",
    srcs = ["src/main.rs"],
    data = RULE_TEST_DATA,
    edition = "2021",
    env = RULE_TEST_ENV,
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
    deps = [
        ":prometheus_rule_tests_lib",
        "//tools/shell-compat:shell_compat",
    ],
)

# medium, not small: committed_prometheus_rule_suites_pass runs the real
# promtool over every committed *.test.yml (11 suites), which takes ~47s locally
# against small's 60s limit and timed out on a CI runner (PR #5766, 2026-12-03).
# It grows with each new suite.
rust_test(
    name = "prometheus_rule_tests_lib_test",
    size = "medium",
    crate = ":prometheus_rule_tests_lib",
    data = RULE_TEST_DATA,
    edition = "2021",
    env = RULE_TEST_ENV,
    rustc_flags = ["-Copt-level=3"],
)

test_suite(
    name = "run_test",
    tests = [":prometheus_rule_tests_lib_test"],
)
