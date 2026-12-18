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

"""Vitruvian Telemetry extension (dev.vitruvian.telemetry) for AI agent OTLP export.

A native Rust program (src/main.rs) on the SDK's Rust kit embedding
//tools/antigravity-telemetry:antigravity_telemetry_lib. Hand-written: Gazelle
has no Rust here. It adds no external crate, so Cargo.lock and MODULE.bazel
stay as they are.
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//apps/extensions/atrium/vitruvian-telemetry:__subpackages__"])

rust_binary(
    name = "vitruvian_telemetry",
    srcs = ["src/main.rs"],
    edition = "2021",
    deps = [
        "//packages/vitruvian-sdk/kits/rust:vitruvian_tool_kit",
        "//tools/antigravity-telemetry:antigravity_telemetry_lib",
        "@crates//:serde_json",
    ],
)

# Unit tests in src/main.rs (protocol handlers, worker state, formatting).
rust_test(
    name = "vitruvian_telemetry_unit_test",
    size = "small",
    crate = ":vitruvian_telemetry",
)

# The extension as a self-contained folder the Vitruvian app can install:
# vitruvian-tool.json and bin/tool, the program its runtime.exec names.
#
#   bazel build //apps/extensions/atrium/vitruvian-telemetry:tool-folder
#
# leaves bazel-bin/apps/extensions/atrium/vitruvian-telemetry/built/vitruvian-telemetry/.
genrule(
    name = "tool-folder",
    srcs = [
        "vitruvian-tool.json",
        ":vitruvian_telemetry",
    ],
    outs = [
        "built/vitruvian-telemetry/vitruvian-tool.json",
        "built/vitruvian-telemetry/bin/tool",
    ],
    cmd = " && ".join([
        "cp $(location vitruvian-tool.json) $(RULEDIR)/built/vitruvian-telemetry/vitruvian-tool.json",
        "cp $(location :vitruvian_telemetry) $(RULEDIR)/built/vitruvian-telemetry/bin/tool",
        "chmod 755 $(RULEDIR)/built/vitruvian-telemetry/bin/tool",
    ]),
    visibility = ["//visibility:public"],
)

# The SDK's conformance binary against the built folder: the Rust program
# plays the app's side of the protocol end to end.
rust_test(
    name = "vitruvian_telemetry_test",
    size = "small",
    srcs = ["scripts/src/vitruvian_telemetry_test.rs"],
    data = [
        "built/vitruvian-telemetry/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath built/vitruvian-telemetry/vitruvian-tool.json)",
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
    },
)

rust_library(
    name = "publish_tool_lib",
    srcs = ["scripts/src/publish_tool/lib.rs"],
    crate_name = "publish_tool_lib",
    edition = "2021",
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

rust_binary(
    name = "publish-tool",
    srcs = ["scripts/src/publish_tool/main.rs"],
    edition = "2021",
    deps = [":publish_tool_lib"],
)

rust_test(
    name = "publish_tool_lib_test",
    size = "small",
    crate = ":publish_tool_lib",
    data = ["vitruvian-tool.json"],
)

# Holds vitruvian-tool.json to release-please's JSON layout (every non-empty
# array one item a line) and checks its version matches release-please.
rust_test(
    name = "version_test",
    size = "small",
    srcs = ["scripts/src/version_test.rs"],
    data = [
        ".release-please-manifest.json",
        "release-please-config.json",
        "vitruvian-tool.json",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath vitruvian-tool.json)",
        "RP_CONFIG_PATH": "$(rootpath release-please-config.json)",
        "RP_MANIFEST_PATH": "$(rootpath .release-please-manifest.json)",
    },
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

# bin/tool's oldest macOS (LC_BUILD_VERSION minos) is no newer than the app's
# LSMinimumSystemVersion. Mac only: elsewhere bin/tool is not a Mach-O.
rust_test(
    name = "minos_test",
    size = "small",
    srcs = ["scripts/src/minos_test.rs"],
    data = [
        "built/vitruvian-telemetry/bin/tool",
    ],
    edition = "2021",
    env = {
        "TOOL_PATH": "$(rootpath built/vitruvian-telemetry/bin/tool)",
    },
    target_compatible_with = ["@platforms//os:macos"],
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)
