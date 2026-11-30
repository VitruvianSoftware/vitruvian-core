# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 VitruvianSoftware
#
# The GitHub tool for the Vitruvian app: a program of protocol 2 that draws
# the person's pull requests in the island and signs in from a Settings
# panel. Swift has no Gazelle, so this file is written by hand.
#
# Everything here is GPL-3.0-or-later and private: the tool carries code from
# the app's GitHub feature, and nothing MIT may link it. It links the MIT kit,
# which is the one direction allowed. The targets are macOS-only and
# `manual`, like the app's: a Linux `bazel build //...` never names them.
#
# gazelle:ignore

load("@build_bazel_rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/pipeline:defs.bzl", "pipeline_unit")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

package(default_visibility = ["//apps/extensions/atrium/vitruvian-github:__subpackages__"])

MACOS_ONLY = ["@platforms//os:macos"]

# What the tool knows, apart from the link to the app: the repositories and
# their colours, the sign-in, the mouse, the REST client, the words and the
# pages. Pure where it can be, so the tests reach it without a process.
swift_library(
    name = "GitHubToolCore",
    srcs = glob(["Sources/GitHubToolCore/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "GitHubToolCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        "//packages/sentry-lite:SentryLite",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# Against a transport that answers itself, a mouse that records what it was
# told, and files in the temporary folder. Nothing here reaches the network.
# The manifest is read to hold the mouse settings' options to the mouse.
swift_test(
    name = "GitHubToolCoreTests",
    size = "small",
    srcs = glob(["Tests/GitHubToolCoreTests/*.swift"]),
    data = ["vitruvian-tool.json"],
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":GitHubToolCore",
        "//packages/sentry-lite:SentryLite",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# The program: the kit's loop around GitHubToolCore, and nothing else.
swift_binary(
    name = "github-tool",
    srcs = glob(["Sources/github-tool/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "GitHubToolProgram",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":GitHubToolCore",
        "//packages/sentry-lite:SentryLite",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# The tool as a folder the app can add: the manifest and bin/tool, as the
# mirror's release zips them.
#
#   bazel build --config=macos-app //apps/extensions/atrium/vitruvian-github:tool-folder
#
# leaves bazel-bin/apps/extensions/atrium/vitruvian-github/built/github/.
genrule(
    name = "tool-folder",
    srcs = [
        "vitruvian-tool.json",
        ":github-tool",
    ],
    outs = [
        "built/github/vitruvian-tool.json",
        "built/github/bin/tool",
    ],
    cmd = "cp $(location vitruvian-tool.json) $(RULEDIR)/built/github/vitruvian-tool.json && cp $(location :github-tool) $(RULEDIR)/built/github/bin/tool",
    tags = ["manual"],
    target_compatible_with = MACOS_ONLY,
)

rust_library(
    name = "tests_lib",
    srcs = [
        "tests_rs/src/conformance.rs",
        "tests_rs/src/lib.rs",
        "tests_rs/src/mirror_workflows.rs",
        "tests_rs/src/version.rs",
    ],
    crate_name = "tests_rs_lib",
    crate_root = "tests_rs/src/lib.rs",
    edition = "2021",
    deps = [
        "//packages/vitruvian-sdk:conformance_lib",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "tests_lib_test",
    size = "small",
    crate = ":tests_lib",
)

# The built folder through `vitruvian-tool validate` and the conformance
# validator: the handshake, a command, an unknown command, the island panel
# opened and tapped, refusals, and a clean exit. It starts the real program.
rust_test(
    name = "conformance_test",
    size = "small",
    srcs = ["tests_rs/src/conformance_test.rs"],
    data = [
        "built/github/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
        "//packages/vitruvian-sdk:vitruvian-tool",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath built/github/vitruvian-tool.json)",
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "VALIDATE_BIN": "$(rootpath //packages/vitruvian-sdk:vitruvian-tool)",
    },
    tags = [
        "block-network",
        "manual",
    ],
    target_compatible_with = MACOS_ONLY,
    deps = [":tests_lib"],
)

# The version is one number in three files, and the kit it builds against
# is new enough. Not tied to macOS: the Linux lane runs it too.
rust_test(
    name = "version_test",
    size = "small",
    srcs = ["tests_rs/src/version_test.rs"],
    data = [
        ".release-please-manifest.json",
        "Package.swift",
        "Sources/GitHubToolCore/Version.swift",
        "release-please-config.json",
        "vitruvian-tool.json",
    ],
    edition = "2021",
    deps = [
        ":tests_lib",
        "@crates//:serde_json",
    ],
)

# The mirror's own workflows (.github/workflows/, which run only in
# VitruvianSoftware/vitruvian-github): release.yml's `detect` and notes
# steps, run as written with bash and git, and what each workflow may write.
# Not tied to macOS. It runs bash and git on the machine, and the remote
# execution image has no jq.
rust_test(
    name = "mirror_workflows_test",
    size = "small",
    srcs = ["tests_rs/src/mirror_workflows_test.rs"],
    data = [
        ".github/workflows/ci.yml",
        ".github/workflows/release.yml",
    ],
    edition = "2021",
    tags = ["no-remote-exec"],
    deps = [":tests_lib"],
)

# Mac runners are scarce (5 at a time on GitHub's free plan), so this unit
# lists only what needs a Mac: Swift, app bundles, and tests whose code differs
# on macOS. Tests that pass on Linux run in ci.yaml's build-test whenever they
# are affected, so listing them here only spent Mac time running them twice.
pipeline_unit(
    name = "vitruvian-github",
    persona = "platform",
    runner = "xcode-27",
    test_targets = [
        ":GitHubToolCoreTests",
        ":conformance_test",
        ":github-tool",
    ],
    tier = "L1",
    timeout_minutes = 30,
)

# The mirror's Sponsor button. The stripe stack's donations_pages_test.go
# checks it opens a donate page that a Payment Link backs.
exports_files(
    [
        ".github/FUNDING.yml",
    ],
    visibility = ["//infrastructure/pulumi/platform/stripe:__pkg__"],
)

filegroup(
    name = "release_please_manifest",
    srcs = [".release-please-manifest.json"],
    visibility = ["//catalog:__pkg__"],
)
