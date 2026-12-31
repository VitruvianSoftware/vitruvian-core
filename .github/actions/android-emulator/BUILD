# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

load("@rules_shell//shell:sh_test.bzl", "sh_test")
load("//tools/pytest:defs.bzl", "py_test")

# gazelle:ignore

py_test(
    name = "sdk_cache_test",
    size = "small",
    srcs = [
        "sdk_cache.py",
        "sdk_cache_test.py",
    ],
    # pytest skips directories whose name starts with a dot (.github), so name
    # the file, or it collects nothing and fails with exit code 5.
    args = ["$(rootpath sdk_cache_test.py)"],
    data = [
        "action.yml",
        "//.github/actions/setup-bazel:cache_capacity_guard.py",
        "//.github/workflows:android-emulator-cache.yaml",
    ],
    env = {
        "ANDROID_EMULATOR_ACTION_PATH": "$(rootpath action.yml)",
        "ANDROID_EMULATOR_WORKFLOW_PATH": "$(rootpath //.github/workflows:android-emulator-cache.yaml)",
    },
    deps = ["@pip//pyyaml"],
)

sh_test(
    name = "adb_serial_test",
    size = "small",
    srcs = ["adb_serial_test.sh"],
    data = [
        "action.yml",
        "adb_serial.sh",
    ],
    env = {
        "ADB_SERIAL_SCRIPT": "$(rootpath adb_serial.sh)",
        "ANDROID_EMULATOR_ACTION_PATH": "$(rootpath action.yml)",
    },
)
