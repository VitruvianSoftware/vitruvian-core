# Copyright (c) 2026 VitruvianSoftware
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

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/doctor:defs.bzl", "doctor")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

package(default_visibility = ["//apps/mobile/vitruvian-watch:__subpackages__"])

exports_files([
    "CHANGELOG.md",
    "release-please-config.json",
])

rust_library(
    name = "vitruvian_watch_apps_scripts_lib",
    srcs = [
        "scripts/src/install_all.rs",
        "scripts/src/lib.rs",
        "scripts/src/publish.rs",
    ],
    crate_name = "vitruvian_watch_apps_scripts_lib",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
)

rust_binary(
    name = "install_all",
    srcs = ["scripts/src/install_all_main.rs"],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    deps = [":vitruvian_watch_apps_scripts_lib"],
)

rust_binary(
    name = "publish",
    srcs = ["scripts/src/publish_main.rs"],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    deps = [":vitruvian_watch_apps_scripts_lib"],
)

rust_test(
    name = "vitruvian_watch_apps_scripts_lib_test",
    size = "small",
    crate = ":vitruvian_watch_apps_scripts_lib",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
)

doctor(
    name = "doctor",
    label = "vitruvian-watch (Vitruvian Watch)",
    required = [
        "bazel",
        "git",
    ],
)

# Launches each watch app on a Wear OS emulator and fails on a crash. Nothing
# else in CI builds these apps, so this lane is also what proves they package.
#
# A Wear OS image, not the phone default: these are watch apps, and starting
# on a phone would not prove they start on a watch. The image is the newest
# stable Wear OS (7.1); android-emulator-cache.yaml warms its SDK cache so a
# run does not download it.
#
# The four tests share one emulator; android_launch_test makes them exclusive,
# so Bazel runs them one at a time.
pipeline_unit(
    name = "vitruvian-watch-launch",
    emulator_system_image = "system-images;android-37.2;android-wear-signed;x86_64",
    needs_emulator = True,
    persona = "frontend",
    runner = "ubuntu-26.04",
    test_targets = [
        "//apps/mobile/vitruvian-watch/apps/code:launch_test",
        "//apps/mobile/vitruvian-watch/apps/home-control:launch_test",
        "//apps/mobile/vitruvian-watch/apps/remote:launch_test",
        "//apps/mobile/vitruvian-watch/apps/vitruvian-pulse:launch_test",
    ],
    tier = "L1",
    timeout_minutes = 45,
)
