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

"""Vitruvian Pilot extension (dev.vitruvian.pilot): a voice and screen agent built on Freefall.

Hand-written: Gazelle has no Swift or Rust here. Swift/macOS targets are tagged
`manual` and constrained to Apple toolchains so Linux `bazel test //...` runs the
platform-independent version, publisher and upstream checks while the macOS
pipeline unit (`xcode-27`) builds and tests Swift, conformance, and minos.

Upstream's macOS client (`upstream/app/Sources/Freefall{Core,Client}`) is
compiled as is, in Swift 5 mode as upstream builds it, and linked into bin/tool.
Its Python brain is not vendored: it is being replaced by Rust behind the
protocol in `upstream/protocol/` (see README.md).
"""

# gazelle:ignore

load("@build_bazel_rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//packages/upstream-track:defs.bzl", "upstream_tracking")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")
load(":tool_folder.bzl", "vitruvian_pilot_folder")

package(default_visibility = ["//apps/extensions/atrium/vitruvian-pilot:__subpackages__"])

MACOS_ONLY = ["@platforms//os:macos"]

# Upstream Freefall: protocol, parser, mapping, safety (pure Foundation).
swift_library(
    name = "FreefallCore",
    srcs = glob(["upstream/app/Sources/FreefallCore/**/*.swift"]),
    module_name = "FreefallCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
)

# Upstream Freefall: capture, accessibility, input, overlay (macOS frameworks).
swift_library(
    name = "FreefallClient",
    srcs = glob(["upstream/app/Sources/FreefallClient/**/*.swift"]),
    module_name = "FreefallClient",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":FreefallCore"],
)

swift_library(
    name = "PilotToolCore",
    srcs = glob(["Sources/PilotToolCore/*.swift"]),
    module_name = "PilotToolCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":FreefallClient",
        ":FreefallCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

swift_test(
    name = "PilotToolCoreTests",
    size = "small",
    srcs = glob(["Tests/PilotToolCoreTests/*.swift"]),
    data = ["vitruvian-tool.json"],
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":PilotToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

swift_binary(
    name = "pilot-tool",
    srcs = glob(["Sources/PilotTool/*.swift"]),
    module_name = "PilotTool",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":PilotToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# What ships beside bin/tool: upstream's license and the client-brain wire
# contract. Upstream's Swift sources are compiled in, not shipped.
filegroup(
    name = "upstream_runtime_files",
    srcs = ["upstream/LICENSE"] + glob(["upstream/protocol/**"]),
)

vitruvian_pilot_folder(
    name = "tool-folder",
    binary = ":pilot-tool",
    license_file = "LICENSE",
    manifest = "vitruvian-tool.json",
    notices_file = "THIRD_PARTY_NOTICES.md",
    out_name = "built/vitruvian-pilot",
    tags = ["manual"],
    target_compatible_with = MACOS_ONLY,
    upstream = [":upstream_runtime_files"],
    visibility = ["//visibility:public"],
)

# Atrium's size and item limits, `vitruvian-tool validate`, and the SDK's
# Protocol 2 conformance suite against the assembled folder, with
# VITRUVIAN_PILOT_DRY_RUN=1 so nothing touches the screen.
rust_test(
    name = "vitruvian_pilot_test",
    size = "small",
    srcs = ["scripts/src/vitruvian_pilot_test.rs"],
    data = [
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
        "//packages/vitruvian-sdk:vitruvian-tool",
    ],
    edition = "2021",
    env = {
        "TOOL_FOLDER": "$(rootpath :tool-folder)",
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "VALIDATE_BIN": "$(rootpath //packages/vitruvian-sdk:vitruvian-tool)",
    },
    tags = [
        "block-network",
        "manual",
    ],
    target_compatible_with = MACOS_ONLY,
)

# Holds bin/tool's LC_BUILD_VERSION minos <= Vitruvian Atrium's LSMinimumSystemVersion.
rust_test(
    name = "minos_test",
    size = "small",
    srcs = ["scripts/src/minos_test.rs"],
    data = [
        ":pilot-tool",
        "//catalog:app_info_plist",
    ],
    edition = "2021",
    env = {
        "TOOL_PATH": "$(rootpath :pilot-tool)",
        "APP_INFO_PATH": "$(rootpath //catalog:app_info_plist)",
    },
    tags = ["manual"],
    target_compatible_with = MACOS_ONLY,
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

# Linux-safe: checks vitruvian-tool.json release-please layout + lockstep with
# release-please-config.json, .release-please-manifest.json, and Version.swift.
rust_test(
    name = "version_test",
    size = "small",
    srcs = ["scripts/src/version_test.rs"],
    data = [
        ".release-please-manifest.json",
        "Sources/PilotToolCore/Version.swift",
        "release-please-config.json",
        "vitruvian-tool.json",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath vitruvian-tool.json)",
        "RP_CONFIG_PATH": "$(rootpath release-please-config.json)",
        "RP_MANIFEST_PATH": "$(rootpath .release-please-manifest.json)",
        "VERSION_SWIFT_PATH": "$(rootpath Sources/PilotToolCore/Version.swift)",
    },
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

# Presubmit runs this package's Mac tests in the batched mac-tools unit in
# packages/vitruvian-sdk/consumers/BUILD, which shares one scarce Mac runner.

filegroup(
    name = "release_please_manifest",
    srcs = [".release-please-manifest.json"],
    visibility = ["//catalog:__pkg__"],
)

upstream_tracking(
    required_paths = [
        "assets/",
        "app/Resources/",
        "src/",
    ],
    upstream_branch = "main",
    upstream_name = "Freefall",
    upstream_url = "https://github.com/walidboulanouar/freefall",
    watch_hints = {
        "app/Package.swift": "Upstream changed how its Swift client builds (frameworks, language mode, macOS floor): mirror it in BUILD's FreefallCore/FreefallClient targets and re-run :minos_test.",
        "clients/brain/": "Upstream moved more of its brain to Rust: compare with the Rust brain we are building and adopt or diverge on purpose.",
        "protocol/": "The client-brain wire contract changed: the Rust brain and PilotToolCore must speak the new version.",
        "src/freefall/": "Upstream's Python brain changed behaviour: port the change to the Rust brain or record why not.",
        "tests/": "Upstream's brain tests changed: they are the parity oracle for the Rust brain.",
    },
)
