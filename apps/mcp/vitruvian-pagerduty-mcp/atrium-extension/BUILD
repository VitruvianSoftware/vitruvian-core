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

# The PagerDuty extension for Vitruvian Atrium (`dev.vitruvian.pagerduty`),
# a Protocol 2 tool written in Rust on the SDK's kit. It holds no
# credentials: every read and write goes through `pdctl`.
#
# Hand-written: //:gazelle excludes apps/mcp.

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

rust_binary(
    name = "vitruvian-pagerduty-tool",
    srcs = [
        "src/extension.rs",
        "src/main.rs",
        "src/pd_bridge.rs",
    ],
    crate_root = "src/main.rs",
    edition = "2021",
    visibility = ["//apps/mcp/vitruvian-pagerduty-mcp:__subpackages__"],
    deps = [
        "//packages/vitruvian-sdk/kits/rust:vitruvian_tool_kit",
        "@crates//:serde",
        "@crates//:serde_json",
    ],
)

# Status words, action dispatch, the two-step resolve, the unconfigured
# page and a recorded `pdctl`: no process is started, so it runs offline.
rust_test(
    name = "atrium_extension_test",
    size = "small",
    crate = ":vitruvian-pagerduty-tool",
    edition = "2021",
    deps = [
        "//packages/vitruvian-sdk/kits/rust:vitruvian_tool_kit",
        "@crates//:serde",
        "@crates//:serde_json",
    ],
)

# Self-contained extension folder packaged by `:publish-tool` into the signed
# Atrium catalog release zip (`VitruvianPagerDuty-<version>-tool.zip`).
#
#   bazel build //apps/mcp/vitruvian-pagerduty-mcp/atrium-extension:tool-folder
genrule(
    name = "tool-folder",
    srcs = [
        "vitruvian-tool.json",
        ":vitruvian-pagerduty-tool",
    ],
    outs = [
        "built/vitruvian-pagerduty/vitruvian-tool.json",
        "built/vitruvian-pagerduty/bin/tool",
    ],
    cmd = " && ".join([
        "mkdir -p $(RULEDIR)/built/vitruvian-pagerduty/bin",
        "cp $(location vitruvian-tool.json) $(RULEDIR)/built/vitruvian-pagerduty/vitruvian-tool.json",
        "cp $(location :vitruvian-pagerduty-tool) $(RULEDIR)/built/vitruvian-pagerduty/bin/tool",
        "chmod 755 $(RULEDIR)/built/vitruvian-pagerduty/bin/tool",
    ]),
    visibility = ["//apps/mcp/vitruvian-pagerduty-mcp:__subpackages__"],
)

# The built folder against the SDK's conformance script: the handshake, a
# command, an unknown command, both panels opened and tapped, refusals and
# a clean exit. It starts the real program, with no `pdctl` for it to find.
rust_test(
    name = "conformance_test",
    size = "small",
    srcs = ["tests/conformance.rs"],
    data = [
        "built/vitruvian-pagerduty/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
    ],
    edition = "2021",
    env = {
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "MANIFEST_PATH": "$(rootpath built/vitruvian-pagerduty/vitruvian-tool.json)",
    },
    tags = ["block-network"],
)

# Keeps vitruvian-tool.json in release-please's JSON layout and in lockstep
# with release-please-config.json, .release-please-manifest.json, and src/main.rs.
rust_test(
    name = "version_test",
    size = "small",
    srcs = ["scripts/src/version_test.rs"],
    data = [
        "src/main.rs",
        "vitruvian-tool.json",
        "//apps/mcp/vitruvian-pagerduty-mcp:.release-please-manifest.json",
        "//apps/mcp/vitruvian-pagerduty-mcp:release-please-config.json",
    ],
    edition = "2021",
    env = {
        "MAIN_RS_PATH": "$(rootpath src/main.rs)",
        "MANIFEST_PATH": "$(rootpath vitruvian-tool.json)",
        "RP_CONFIG_PATH": "$(rootpath //apps/mcp/vitruvian-pagerduty-mcp:release-please-config.json)",
        "RP_MANIFEST_PATH": "$(rootpath //apps/mcp/vitruvian-pagerduty-mcp:.release-please-manifest.json)",
    },
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

# Holds bin/tool's LC_BUILD_VERSION minos <= Vitruvian Atrium's LSMinimumSystemVersion.
rust_test(
    name = "minos_test",
    size = "small",
    srcs = ["scripts/src/minos_test.rs"],
    data = [
        ":vitruvian-pagerduty-tool",
        "//catalog:app_info_plist",
    ],
    edition = "2021",
    env = {
        "TOOL_PATH": "$(rootpath :vitruvian-pagerduty-tool)",
        "APP_INFO_PATH": "$(rootpath //catalog:app_info_plist)",
    },
    target_compatible_with = ["@platforms//os:macos"],
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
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
