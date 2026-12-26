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

# //packages/vitruvian-sdk/consumers: who may use the SDK's targets.
#
# ADD A NEW TOOL HERE, and nowhere else in packages/vitruvian-sdk: put its
# package in `tools` below. The SDK's own BUILD names these groups and never a
# product's folder (release_version_test holds it to that).
#
# Why a folder of its own: release-please proposes an SDK release whenever a
# `feat` or `fix` commit changes a file under packages/vitruvian-sdk, and it can
# leave out whole folders only (exclude-paths in ../release-please-config.json),
# never one file. While these lists were in ../BUILD, the pull request that
# added a tool changed the SDK's BUILD and so cut an SDK release with nothing in
# it: 1.1.0 from the GitHub tool (#3193), then 1.2.0 from the Vitruvian Speaker tool
# (#3211). This folder is in exclude-paths, so letting a tool in releases
# nothing.
#
# Keep it to this one BUILD file. Copybara leaves every BUILD file behind
# (tools/copybara/copy.bara.sky, _monorepo_only), so the public mirror never
# sees this folder; any other file put here would be exported to it.
#
# Hand-written; there is nothing here for Gazelle to write.
# gazelle:ignore

load("//tools/pipeline:defs.bzl", "pipeline_unit")

# Vitruvian Atrium. It links the protocol and reads the protocol's
# examples. It is NOT in `tools`: the app must never come to depend on the kit
# tools are written with (MIT flows into GPL, one way).
package_group(
    name = "app",
    packages = ["//apps/desktop/vitruvian-atrium"],
)

# Tools built in this repository against the SDK: the protocol, the kit, the
# `vitruvian-tool` command and the conformance script their folder tests run.
package_group(
    name = "tools",
    packages = [
        "//apps/desktop/vitruvian-code/macos",
        "//apps/desktop/vitruvian-courier/atrium-extension",
        "//apps/desktop/vitruvian-speaker",
        "//apps/extensions/atrium/vitruvian-github",
        "//apps/extensions/atrium/vitruvian-hub",
        "//apps/extensions/atrium/vitruvian-pilot",
        "//apps/extensions/atrium/vitruvian-scribe",
        "//apps/extensions/atrium/vitruvian-telemetry",
        "//apps/extensions/atrium/vitruvian-tv",
        "//apps/mcp/vitruvian-pagerduty-mcp/atrium-extension",
        "//apps/mcp/vitruvian-tesla-mcp/atrium-extension",
        "//apps/mobile/vitruvian-remote/macmenu",
    ],
)

# Batched Mac presubmit unit for the SDK and the small tools built on it
# (GitHub, Scribe, Remote menu-bar), plus the vrelay setup window and its tests, too
# small for a Mac runner of their own. Kept in consumers/BUILD because
# packages/vitruvian-sdk:release_version_test forbids naming //apps/... in
# packages/vitruvian-sdk/BUILD and consumers/ is excluded from SDK releases.
pipeline_unit(
    name = "mac-tools",
    persona = "platform",
    runner = "xcode-27",
    test_targets = [
        "//packages/vitruvian-sdk:VitruvianToolCLITests",
        "//packages/vitruvian-sdk:VitruvianToolKitTests",
        "//packages/vitruvian-sdk:VitruvianToolProtocolTests",
        "//packages/vitruvian-sdk:go_template_test",
        "//packages/vitruvian-sdk:init_test",
        "//packages/vitruvian-sdk:python_kit_apple_python_test",
        "//packages/vitruvian-sdk:swift_samples_test",
        "//packages/vitruvian-sdk:swift_template_test",
        "//apps/extensions/atrium/vitruvian-github:GitHubToolCoreTests",
        "//apps/extensions/atrium/vitruvian-github:conformance_test",
        "//apps/extensions/atrium/vitruvian-github:github-tool",
        "//apps/extensions/atrium/vitruvian-pilot:PilotToolCoreTests",
        "//apps/extensions/atrium/vitruvian-pilot:minos_test",
        "//apps/extensions/atrium/vitruvian-pilot:pilot-tool",
        "//apps/extensions/atrium/vitruvian-pilot:vitruvian_pilot_test",
        "//apps/extensions/atrium/vitruvian-scribe:ScribeToolCoreTests",
        "//apps/extensions/atrium/vitruvian-scribe:conformance_test",
        "//apps/extensions/atrium/vitruvian-scribe:minos_test",
        "//apps/extensions/atrium/vitruvian-scribe:scribe-tool",
        "//apps/mobile/vitruvian-remote/macmenu:RemoteMenuTests",
        "//apps/mobile/vitruvian-remote/macmenu:RemoteToolTests",
        "//apps/mobile/vitruvian-remote/macmenu:tool_conformance_test",
        "//apps/suites/vitruvian-relay/connector/setup:VitruvianDesktopRelaySetup",
        "//apps/suites/vitruvian-relay/connector/setup:VrelaySetupTests",
    ],
    tier = "L1",
    timeout_minutes = 45,
)
