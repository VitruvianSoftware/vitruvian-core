# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

load("@rules_shell//shell:sh_test.bzl", "sh_test")

sh_test(
    name = "fetch_history_test",
    size = "small",
    srcs = ["fetch_history_test.sh"],
    data = ["fetch_history.sh"],
    env = {"FETCH_HISTORY_SCRIPT": "$(rootpath fetch_history.sh)"},
)
