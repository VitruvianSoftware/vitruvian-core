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

# //apps/mobile/vitruvian-remote/macagent: the Mac half of Vitruvian Remote.
#
# A read-only Rust daemon serving the machine's metrics over HTTP. Lives under
# the app it serves so it inherits the app's CODEOWNERS and the inter-app
# boundary (#82): nothing outside //apps/mobile/vitruvian-remote may depend on it.
#
# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

# The parsers are pure and pinned by fixtures, so this runs on Linux. What
# the Linux runner cannot check is the macOS commands themselves; that needs
# `bazel run` on a Mac and a curl, and the README says so.
pipeline_unit(
    name = "remote-mac-agent",
    persona = "backend",
    runner = "ubuntu-26.04",
    test_targets = ["//apps/mobile/vitruvian-remote/macagent/..."],
    tier = "L1",
    timeout_minutes = 10,
)

rust_library(
    name = "macagent_scripts_lib",
    srcs = ["scripts/src/lib.rs"],
    # The bundle's Info.plist, built into the installer, and the agent's
    # VERSION it fills in.
    compile_data = [
        "Resources/AgentInfo.plist",
        "rs/src/server.rs",
    ],
    crate_name = "macagent_scripts_lib",
    edition = "2021",
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
)

# `bazel run //apps/mobile/vitruvian-remote/macagent:install` -- install the agent
# the repo just built as a login item for the current user. No sudo; it is a
# user LaunchAgent because nothing it reads needs root. It wraps the binary in
# "Vitruvian Remote Agent.app" under ~/Library/Application Support, links
# ~/.local/bin/vitruvian-remote-agent to it, and proves the agent answers
# before it reports success.
rust_binary(
    name = "install",
    srcs = ["scripts/src/install_main.rs"],
    data = [
        "com.vitruvian.remote-agent.plist",
        ":macagent",
        # Remote's icon, for the agent's app bundle.
        "//apps/mobile/vitruvian-remote/macmenu:Resources/AppIcon.icns",
    ],
    edition = "2021",
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
    deps = [":macagent_scripts_lib"],
)

# `bazel run //apps/mobile/vitruvian-remote/macagent:pair -- 482917` -- open a
# five-minute pairing window for the phone showing that code. Writes only to
# ~/.config/vitruvian-remote-agent; the installed agent picks it up with no
# restart, because it re-reads that directory on every request.
rust_binary(
    name = "pair",
    srcs = ["scripts/src/pair_main.rs"],
    data = [":macagent"],
    edition = "2021",
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
    deps = [":macagent_scripts_lib"],
)

rust_test(
    name = "macagent_scripts_lib_test",
    size = "small",
    compile_data = ["com.vitruvian.remote-agent.plist"],
    crate = ":macagent_scripts_lib",
    edition = "2021",
)

exports_files(
    [
        # The menu app's tests check its usage strings against the agent app's.
        "Resources/AgentInfo.plist",
        "rs/src/server.rs",
    ],
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
)

rust_library(
    name = "macagent_lib",
    srcs = [
        "rs/src/a2ui.rs",
        "rs/src/antigravity.rs",
        "rs/src/comms.rs",
        "rs/src/continuity.rs",
        "rs/src/exec.rs",
        "rs/src/finder_service.rs",
        "rs/src/hook.rs",
        "rs/src/http_util.rs",
        "rs/src/hub.rs",
        "rs/src/hubpair.rs",
        "rs/src/input_commands.rs",
        "rs/src/kdeconnect_lan.rs",
        "rs/src/lib.rs",
        "rs/src/mcp.rs",
        "rs/src/media.rs",
        "rs/src/notify.rs",
        "rs/src/pair.rs",
        "rs/src/pairpage.rs",
        "rs/src/permission.rs",
        "rs/src/permissions.rs",
        "rs/src/phone.rs",
        "rs/src/phone_files.rs",
        "rs/src/presenter.rs",
        "rs/src/questions.rs",
        "rs/src/rules_alerts.rs",
        "rs/src/sampler.rs",
        "rs/src/server.rs",
        "rs/src/speaker.rs",
        "rs/src/stream.rs",
        "rs/src/tailnet.rs",
        "rs/src/tv.rs",
    ],
    compile_data = ["//apps/mobile/vitruvian-remote/macmenu:atrium-extension/vitruvian-tool.json"],
    crate_name = "vitruvian_remote_macagent",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
    deps = [
        "//apps/mobile/vitruvian-remote/macagent/metrics",
        "//packages/kdeconnect-protocol:kdeconnect_protocol",
        "//packages/log-cap:vitruvian_log_cap",
        "//packages/macos-permissions/rust:macos_permissions",
        "//packages/mcp-server:vitruvian_mcp_server",
        "@crates//:rustls",
    ],
)

rust_binary(
    name = "macagent",
    srcs = ["rs/src/main.rs"],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
    deps = [
        ":macagent_lib",
        "//apps/mobile/vitruvian-remote/macagent/metrics",
    ],
)

rust_test(
    name = "macagent_test",
    size = "small",
    compile_data = [
        "//apps/mobile/vitruvian-remote:src/main/kotlin/dev/vitruvian/remote/state/AgentClient.kt",
        "testdata/questions/choice.a2ui.json",
        "testdata/questions/choice.input.json",
        "testdata/questions/form.a2ui.json",
        "testdata/questions/form.input.json",
        "testdata/questions/link.a2ui.json",
        "testdata/questions/link.input.json",
        "testdata/questions/pair.a2ui.json",
        "testdata/questions/permission.a2ui.json",
        "testdata/questions/permission.input.json",
        "testdata/questions/plan.a2ui.json",
        "testdata/questions/plan.input.json",
    ],
    crate = ":macagent_lib",
    data = [
        "//apps/desktop/vitruvian-speaker:testdata/controls.json",
        "//apps/desktop/vitruvian-speaker:testdata/state_v1.json",
    ],
    edition = "2021",
    deps = [
        "//apps/mobile/vitruvian-remote/macagent/metrics",
        "//packages/kdeconnect-protocol:kdeconnect_protocol",
        "//packages/log-cap:vitruvian_log_cap",
        "//packages/macos-permissions/rust:macos_permissions",
        "//packages/mcp-server:vitruvian_mcp_server",
        "@crates//:rustls",
    ],
)

# The real agent's hidden `--permissions-probe` (tests/probe.rs): the mode
# /v1/permissions reads macOS through, one short-lived child per request.
rust_test(
    name = "macagent_probe_test",
    size = "small",
    srcs = ["tests/probe.rs"],
    data = [":macagent"],
    edition = "2021",
    deps = [":macagent_lib"],
)

rust_binary(
    name = "dump_golden_speaker",
    srcs = ["rs/src/dump_golden.rs"],
    edition = "2021",
    deps = [":macagent_lib"],
)

genrule(
    name = "golden_speaker_v1",
    testonly = True,
    srcs = ["//apps/desktop/vitruvian-speaker:testdata/state_v1.json"],
    outs = ["golden_speaker_v1.json"],
    cmd = "$(location :dump_golden_speaker) $(location //apps/desktop/vitruvian-speaker:testdata/state_v1.json) > $@",
    tools = [":dump_golden_speaker"],
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
)

rust_binary(
    name = "dump_golden_metrics",
    srcs = ["rs/src/dump_golden_metrics.rs"],
    edition = "2021",
    deps = [
        ":macagent_lib",
        "//apps/mobile/vitruvian-remote/macagent/metrics",
    ],
)

# A GET /v1/metrics reply built by the helper's own parsers, read by the phone's
# tests to prove it reads every figure the helper sends under the names it sends.
genrule(
    name = "golden_metrics",
    testonly = True,
    outs = ["golden_metrics.json"],
    cmd = "$(location :dump_golden_metrics) > $@",
    tools = [":dump_golden_metrics"],
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
)

# The A2UI screens the helper sends for each kind of Claude question, read by the
# phone's tests to prove its renderer accepts exactly what the helper writes.
filegroup(
    name = "golden_questions",
    testonly = True,
    srcs = glob(["testdata/questions/*.a2ui.json"]),
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
)
