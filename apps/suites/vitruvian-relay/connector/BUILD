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

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_clippy", "rust_library", "rust_test")
load("@rules_shell//shell:sh_binary.bzl", "sh_binary")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

# vrelay, the connector that runs on the Mac: sign-in, the device key, token
# refresh, the rules, the bridge to desktop-commander, and the WebSocket link
# (`vrelay run`). `bazel run
# //apps/suites/vitruvian-relay/connector:vrelay -- <command>`.
package(default_visibility = ["//apps/suites/vitruvian-relay:__subpackages__"])

_CRATES = [
    "//apps/suites/vitruvian-relay/protocol:vitruvian_relay_protocol",
    "//packages/log-cap:vitruvian_log_cap",
    "//packages/macos-permissions/rust:macos_permissions",
    "//packages/mcp-auth:vitruvian_mcp_auth",
    "@crates//:base64",
    "@crates//:futures-util",
    "@crates//:libc",
    "@crates//:ring",
    "@crates//:rustls",
    "@crates//:serde",
    "@crates//:serde_json",
    "@crates//:tokio",
    "@crates//:tokio-tungstenite",
    "@crates//:toml",
    "@crates//:ureq",
]

# The login Keychain (secrets.rs), on a Mac only; Linux CI keeps secrets in files.
_MACOS_CRATES = select({
    "@platforms//os:macos": ["@crates//:security-framework"],
    "//conditions:default": [],
})

rust_library(
    name = "vitruvian_relay_connector",
    srcs = [
        "src/agents.rs",
        "src/agents_tests.rs",
        "src/auth.rs",
        "src/awake.rs",
        "src/bridge.rs",
        "src/commands.rs",
        "src/commands_tests.rs",
        "src/config.rs",
        "src/control.rs",
        "src/courier.rs",
        "src/desktop.rs",
        "src/desktop_tests.rs",
        "src/diagnostics.rs",
        "src/diagnostics_tests.rs",
        "src/jobs.rs",
        "src/jobs_tests.rs",
        "src/jsonc.rs",
        "src/jsonc_tests.rs",
        "src/keys.rs",
        "src/lib.rs",
        "src/link.rs",
        "src/link_tests.rs",
        "src/mcp.rs",
        "src/mcp_tests.rs",
        "src/panel_tools.rs",
        "src/panel_tools_tests.rs",
        "src/permissions.rs",
        "src/permissions_tests.rs",
        "src/phone.rs",
        "src/phone_tests.rs",
        "src/privacy.rs",
        "src/privacy_tests.rs",
        "src/proc.rs",
        "src/prompt.rs",
        "src/redact.rs",
        "src/redact_tests.rs",
        "src/relaunch.rs",
        "src/relaunch_tests.rs",
        "src/rules.rs",
        "src/secrets.rs",
        "src/shutdown.rs",
        "src/shutdown_tests.rs",
        "src/state.rs",
        "src/status.rs",
        "src/stopping.rs",
        "src/tarcheck.rs",
        "src/tarcheck_tests.rs",
        "src/update.rs",
        "src/update_tests.rs",
        "src/version.rs",
    ],
    # The plugin folder is built into vrelay (agents.rs `EMBEDDED`), so
    # `vrelay agents install` writes what ships here.
    compile_data = [":plugin_files"],
    crate_name = "vitruvian_relay_connector",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = _CRATES + _MACOS_CRATES,
)

# Under `bazel run` the pinned desktop-commander comes from the runfiles
# (bridge.rs, `BridgeCommand::locate`); an installed vrelay reads bridge.json.
rust_binary(
    name = "vrelay",
    srcs = ["src/main.rs"],
    crate_root = "src/main.rs",
    data = ["//apps/suites/vitruvian-relay/connector/dc:desktop_commander"],
    edition = "2021",
    deps = [
        ":vitruvian_relay_connector",
        "@crates//:serde_json",
        "@crates//:tokio",
    ],
)

# connector/plugin/, the agent plugins: built into vrelay (`vrelay agents
# install`), and the release tarball holds the folder as it is
# (scripts:package), where it is hashed into the signed installer.
filegroup(
    name = "plugin_files",
    srcs = glob(["plugin/**"]),
    # //tools/sync-site-tools holds the site's listing of it to these files.
    visibility = [
        "//apps/suites/vitruvian-relay:__subpackages__",
        "//tools/sync-site-tools:__pkg__",
    ],
)

exports_files([
    "README.md",
    "release-please-config.json",
    "server.json",
    "src/version.rs",
])

# Stand-ins for `claude`, `codex`, `gemini` (only to remove an extension an
# earlier vrelay installed), `opencode` and `launchctl` (the agents tests link
# it under each name in a scratch folder; it acts as the name it is run by).
# Nothing real is ever reached by those tests.
rust_binary(
    name = "fake_agent",
    testonly = True,
    srcs = ["testdata/fake_agent.rs"],
    crate_root = "testdata/fake_agent.rs",
    edition = "2021",
    deps = ["@crates//:serde_json"],
)

# A stand-in for Vitruvian Courier's `mcp-stdio`, for courier.rs's tests.
sh_binary(
    name = "fake_courier",
    testonly = True,
    srcs = ["testdata/fake_courier.sh"],
)

# A tiny stand-in MCP server for the bridge tests.
sh_binary(
    name = "fake_mcp",
    testonly = True,
    srcs = ["testdata/fake_mcp.sh"],
)

rust_test(
    name = "vitruvian_relay_connector_test",
    # The bridge tests start real processes; medium leaves room on a slow
    # one-CPU executor.
    size = "medium",
    crate = ":vitruvian_relay_connector",
    data = [
        "release-please-config.json",
        "testdata/dc-0.3.6-tools.json",
        ":fake_agent",
        ":fake_courier",
        ":fake_mcp",
        ":plugin_files",
        "//apps/suites/vitruvian-relay/connector/dc:package.json",
        "//apps/suites/vitruvian-relay/connector/dc:pnpm-lock.yaml",
        "//apps/suites/vitruvian-relay/connector/setup:ask-keys.list",
        "//apps/suites/vitruvian-relay/relay:deploy/chart/values.yaml",
        "//gitops/argocd/platform/relay:values.yaml",
        "//tools/ci:chart-render/vitruvian-relay.values.yaml",
    ],
)

# The real `vrelay run` binary told to stop, with a stand-in desktop-commander
# (tests/stop.rs): the stop budget as main.rs wires it, and no orphan left.
rust_test(
    name = "vrelay_stop_test",
    size = "medium",
    srcs = ["tests/stop.rs"],
    data = [
        ":fake_mcp",
        ":vrelay",
    ],
    edition = "2021",
    deps = ["@crates//:libc"],
)

# The real `vrelay permissions --probe` (tests/probe.rs): the hidden mode the
# agent reads the macOS permissions through, one child per read.
rust_test(
    name = "vrelay_probe_test",
    srcs = ["tests/probe.rs"],
    data = [":vrelay"],
    edition = "2021",
    deps = [":vitruvian_relay_connector"],
)

# The Keychain store against the real login Keychain, by hand on a Mac
# (`bazel test //apps/suites/vitruvian-relay/connector:keychain_test`): CI's
# Linux runners have none, so it is `manual`. It runs outside the sandbox,
# which cannot reach the Keychain, under its own service names. It needs the
# real HOME and USER: without them the Keychain finds no default keychain and
# waits on a "Keychain Not Found" dialog until the test times out.
rust_test(
    name = "keychain_test",
    srcs = ["tests/keychain.rs"],
    edition = "2021",
    env_inherit = [
        "HOME",
        "USER",
    ],
    tags = [
        "local",
        "manual",
        "no-sandbox",
    ],
    target_compatible_with = ["@platforms//os:macos"],
    deps = [":vitruvian_relay_connector"],
)

# The lock's pin and checksum are checked offline in the Rust tests. Building
# the package from its lock (a ~600-package fetch) is dc/'s own unit, so it
# runs only when dc/ changes.
# Clippy over the code and its tests; a lint error fails the unit.
rust_clippy(
    name = "vrelay_clippy",
    testonly = True,
    deps = [
        ":fake_agent",
        ":vitruvian_relay_connector",
        ":vitruvian_relay_connector_test",
        ":vrelay",
        ":vrelay_probe_test",
        ":vrelay_stop_test",
        "//packages/log-cap:vitruvian_log_cap",
        "//packages/log-cap:vitruvian_log_cap_test",
        "//packages/macos-permissions/rust:macos_permissions",
        "//packages/macos-permissions/rust:macos_permissions_test",
    ] + select({
        # keychain_test builds on a Mac only (a manual target).
        "@platforms//os:macos": [":keychain_test"],
        "//conditions:default": [],
    }),
)

test_suite(
    name = "unit_tests",
    tests = [
        ":vitruvian_relay_connector_test",
        ":vrelay_probe_test",
        ":vrelay_stop_test",
        "//packages/log-cap:vitruvian_log_cap_test",
        # The shared macOS permissions crate has no CI unit of its own: its
        # tests run here, in the Linux unit and on a Mac.
        "//packages/macos-permissions/rust:macos_permissions_test",
    ],
)

pipeline_unit(
    name = "vrelay",
    persona = "backend",
    runner = "ubuntu-26.04",
    test_targets = [
        ":unit_tests",
        ":vrelay_clippy",
    ],
    tier = "L1",
    timeout_minutes = 15,
)
