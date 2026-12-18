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

"""Vitruvian Hub extension (dev.vitruvian.hub) powered by DashHub (MIT).

Hand-written: Gazelle has no Rust here. Uses the repository's existing crate
universe (@crates) with no new Cargo dependencies.
"""

# gazelle:ignore

load("@aspect_rules_js//js:defs.bzl", "js_test")
load("@aspect_rules_py//py:defs.bzl", "py_test")
load("@bazel_lib//lib:write_source_files.bzl", "write_source_files")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//packages/upstream-track:defs.bzl", "upstream_tracking")
load(":tool_folder.bzl", "vitruvian_hub_folder")

package(default_visibility = ["//apps/extensions/atrium/vitruvian-hub:__subpackages__"])

rust_binary(
    name = "vitruvian_hub",
    srcs = [
        "src/http_local.rs",
        "src/main.rs",
        "src/runtime.rs",
        "src/sha256.rs",
        "src/supervisor.rs",
    ],
    compile_data = [
        "python/requirements-arm64.lock",
        "python/requirements-x86_64.lock",
    ],
    edition = "2021",
    deps = [
        "//packages/vitruvian-sdk/kits/rust:vitruvian_tool_kit",
        "@crates//:sentry",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "vitruvian_hub_unit_test",
    size = "small",
    crate = ":vitruvian_hub",
)

filegroup(
    name = "upstream_files",
    srcs = glob(["upstream/**"]),
)

vitruvian_hub_folder(
    name = "tool-folder",
    binary = ":vitruvian_hub",
    helpers = select({
        "//tools/apple:apple_cc_toolchain": ["//packages/agent-telemetry:vitruvian-telemetry"],
        "//conditions:default": [],
    }),
    license_file = "LICENSE",
    manifest = "vitruvian-tool.json",
    notices_file = "THIRD_PARTY_NOTICES.md",
    out_name = "built/vitruvian-hub",
    upstream = [":upstream_files"],
    visibility = ["//visibility:public"],
)

rust_test(
    name = "vitruvian_hub_test",
    size = "small",
    srcs = ["scripts/src/vitruvian_hub_test.rs"],
    compile_data = [
        "python/requirements-arm64.lock",
        "python/requirements-x86_64.lock",
    ],
    data = [
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
    ],
    edition = "2021",
    env = {
        "TOOL_FOLDER": "$(rootpath :tool-folder)",
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
    },
    deps = ["@crates//:serde_json"],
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

rust_test(
    name = "minos_test",
    size = "small",
    srcs = ["scripts/src/minos_test.rs"],
    data = [
        ":vitruvian_hub",
    ],
    edition = "2021",
    env = {
        "TOOL_PATH": "$(rootpath :vitruvian_hub)",
    },
    target_compatible_with = ["@platforms//os:macos"],
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

py_test(
    name = "agents_approval_hook_test",
    size = "small",
    srcs = ["scripts/agents_approval_hook_test.py"],
    data = [":upstream_files"],
    main = "scripts/agents_approval_hook_test.py",
)

py_test(
    name = "power_test",
    size = "small",
    srcs = ["scripts/power_test.py"],
    data = [":upstream_files"],
    main = "scripts/power_test.py",
)

py_test(
    name = "ssl_net_test",
    size = "small",
    srcs = ["scripts/ssl_net_test.py"],
    data = [":upstream_files"],
    main = "scripts/ssl_net_test.py",
)

py_test(
    name = "macos_volume_test",
    size = "small",
    srcs = ["scripts/macos_volume_test.py"],
    data = [":upstream_files"],
    main = "scripts/macos_volume_test.py",
)

py_test(
    name = "claude_questions_test",
    size = "small",
    srcs = ["scripts/claude_questions_test.py"],
    data = [":upstream_files"],
    main = "scripts/claude_questions_test.py",
)

js_test(
    name = "claude_questions_widget_test",
    size = "small",
    data = [
        "upstream/plugins/claude_questions/a2ui-core.js",
        "upstream/plugins/claude_questions/widget.css",
        "upstream/plugins/claude_questions/widget.js",
    ],
    entry_point = "scripts/claude_questions_widget_test.mjs",
)

js_test(
    name = "opencode_bridge_test",
    size = "small",
    data = [
        "upstream/plugins/agents/bridges/opencode.js",
    ],
    entry_point = "scripts/opencode_bridge_test.mjs",
)

py_test(
    name = "security_test",
    size = "small",
    srcs = ["scripts/security_test.py"],
    data = [":upstream_files"],
    main = "scripts/security_test.py",
)

py_test(
    name = "vitruvian_cluster_test",
    size = "small",
    srcs = ["scripts/vitruvian_cluster_test.py"],
    data = [":upstream_files"],
    main = "scripts/vitruvian_cluster_test.py",
)

py_test(
    name = "vitruvian_dev_focus_test",
    size = "small",
    srcs = ["scripts/vitruvian_dev_focus_test.py"],
    data = [":upstream_files"],
    main = "scripts/vitruvian_dev_focus_test.py",
)

py_test(
    name = "vitruvian_github_test",
    size = "small",
    srcs = ["scripts/vitruvian_github_test.py"],
    data = [":upstream_files"],
    main = "scripts/vitruvian_github_test.py",
)

py_test(
    name = "vitruvian_pagerduty_test",
    size = "small",
    srcs = ["scripts/vitruvian_pagerduty_test.py"],
    data = [":upstream_files"],
    main = "scripts/vitruvian_pagerduty_test.py",
)

py_test(
    name = "vitruvian_telemetry_test",
    size = "small",
    srcs = ["scripts/vitruvian_telemetry_test.py"],
    data = [":upstream_files"],
    main = "scripts/vitruvian_telemetry_test.py",
)

upstream_tracking(
    required_paths = [
        "plugins/agents/plugin.py",
        "server/dashhub/paths.py",
        "server/dashhub/power.py",
        "server/dashhub/routes/base.py",
        "server/dashhub/routes/extensions.py",
        "web/dist/index.html",
    ],
    upstream_branch = "main",
    upstream_name = "DashHub",
    upstream_url = "https://github.com/alexistb2904/DashHub",
    watch_hints = {
        "server/requirements.txt": "Upstream Python dependencies changed: refresh `python/requirements-{arm64,x86_64}.lock`.",
        "web/": "Frontend source changed upstream: rebuild `upstream/web/dist/` from the pinned commit.",
    },
)

# The A2UI core the Claude questions widget imports on a Cast display, bundled by
# //apps/extensions/atrium/vitruvian-hub/a2ui:bundle and checked in under upstream/
# so the tool folder ships it. The diff test fails when the copy drifts from the
# build (a bump of @a2ui/web_core, say); run this target to refresh it.
write_source_files(
    name = "update_a2ui_bundle",
    diff_test = True,
    files = {
        "upstream/plugins/claude_questions/a2ui-core.js": "//apps/extensions/atrium/vitruvian-hub/a2ui:bundle",
    },
    suggested_update_target = "//apps/extensions/atrium/vitruvian-hub:update_a2ui_bundle",
)
