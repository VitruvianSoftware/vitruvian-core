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

"""Vitruvian Scribe extension (dev.vitruvian.scribe): offline macOS speech-to-text.

Hand-written: Gazelle has no Swift or Rust here. Swift/macOS targets are tagged
`manual` and constrained to Apple toolchains so Linux `bazel test //...` runs the
platform-independent manifest, catalog, version, and publisher checks while the
macOS pipeline unit (`xcode-27`) builds and tests Swift, conformance, and minos.
"""

# gazelle:ignore

load("@bazel_skylib//rules:build_test.bzl", "build_test")
load("@build_bazel_rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@build_bazel_rules_swift//swift:swift_interop_hint.bzl", "swift_interop_hint")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_cc//cc:cc_library.bzl", "cc_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//packages/upstream-track:defs.bzl", "upstream_tracking")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-linux:defs.bzl", "SWIFT_LINUX_ONLY", "swift_linux_c_module", "swift_linux_module")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")
load(":tool_folder.bzl", "vitruvian_scribe_folder")

package(default_visibility = ["//apps/extensions/atrium/vitruvian-scribe:__subpackages__"])

MACOS_ONLY = ["@platforms//os:macos"]

# Header-only C module exposing transcribe.cpp v0.6.0 ABI structs to Swift.
# libtranscribe.dylib itself is provisioned on first run and loaded via dlopen.
swift_interop_hint(
    name = "CTranscribe_interop",
    module_map = "third_party/transcribe-cpp/include/module.modulemap",
    module_name = "CTranscribe",
)

cc_library(
    name = "CTranscribe",
    hdrs = [
        "third_party/transcribe-cpp/include/transcribe.h",
        "third_party/transcribe-cpp/include/transcribe/diarize.h",
        "third_party/transcribe-cpp/include/transcribe/vad.h",
    ],
    aspect_hints = [":CTranscribe_interop"],
    includes = ["third_party/transcribe-cpp/include"],
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
)

# Core Audio process taps for meetings, made through Objective-C so bin/tool
# links no tap symbol that early macOS 14 lacks (see the header).
swift_interop_hint(
    name = "CScribeAudioTap_interop",
    module_map = "Sources/CScribeAudioTap/module.modulemap",
    module_name = "CScribeAudioTap",
)

cc_library(
    name = "CScribeAudioTap",
    hdrs = ["Sources/CScribeAudioTap/include/ScribeAudioTap.h"],
    aspect_hints = [":CScribeAudioTap_interop"],
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
)

# FoundationModels (Apple Intelligence meeting notes) exists from macOS 26 only:
# it is weak-linked and never autolinked, so bin/tool still starts on the oldest
# macOS Atrium supports. :minos_test checks the load is weak.
WEAK_FRAMEWORK_COPTS = [
    "-Xfrontend",
    "-disable-autolink-framework",
    "-Xfrontend",
    "FoundationModels",
]

WEAK_FRAMEWORK_LINKOPTS = [
    "-Wl,-weak_framework,FoundationModels",
]

swift_library(
    name = "ScribeToolCore",
    srcs = glob(["Sources/ScribeToolCore/*.swift"]),
    copts = WEAK_FRAMEWORK_COPTS,
    features = ["swift.enable_v6"],
    linkopts = ["-lsqlite3"] + WEAK_FRAMEWORK_LINKOPTS,
    module_name = "ScribeToolCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    # Vitruvian Pilot reuses its offline dictation (capture, worker, models)
    # for push-to-talk.
    visibility = [
        "//apps/extensions/atrium/vitruvian-pilot:__pkg__",
        "//apps/extensions/atrium/vitruvian-scribe:__subpackages__",
    ],
    deps = [
        ":CScribeAudioTap",
        ":CTranscribe",
        "//packages/agent-telemetry:AgentTelemetry",
        "//packages/colab-gpu:ColabGPU",
        "//packages/mcp-server:MCPServerKit",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# What Scribe's model resolver needs beside a tool that reuses its dictation:
# the model catalog, the Silero VAD weights and Handy's license.
filegroup(
    name = "voice_assets",
    srcs = [
        "upstream/LICENSE",
        "upstream/src-tauri/resources/models/silero-vad-v6.2-F32.gguf",
        "upstream/src-tauri/src/catalog/catalog.json",
    ],
    visibility = ["//apps/extensions/atrium/vitruvian-pilot:__pkg__"],
)

swift_test(
    name = "ScribeToolCoreTests",
    size = "small",
    srcs = glob(["Tests/ScribeToolCoreTests/*.swift"]),
    data = [
        "upstream/src-tauri/src/catalog/catalog.json",
        "vitruvian-tool.json",
    ],
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":ScribeToolCore",
        "//packages/colab-gpu:ColabGPU",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

swift_binary(
    name = "scribe-tool",
    srcs = glob(["Sources/ScribeTool/*.swift"]),
    features = ["swift.enable_v6"],
    linkopts = ["-lsqlite3"] + WEAK_FRAMEWORK_LINKOPTS,
    module_name = "ScribeTool",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":ScribeToolCore",
        "//packages/colab-gpu:ColabGPU",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# Scribe's Swift, compiled with Linux's Swift so a compile error shows up
# without a Mac: the targets above are Apple-only and skipped on Linux.
#
#   bazel test //apps/extensions/atrium/vitruvian-scribe:linux_typecheck
#
# Code that needs an Apple framework (Core Audio, AVFoundation) stays behind
# `#if canImport(...)`; see //tools/swift-linux. Run it before pushing a Swift
# change from a Linux machine; the macOS lane still builds and tests for real.
swift_linux_c_module(
    name = "CTranscribe_linux",
    hdrs = glob(["third_party/transcribe-cpp/include/**"]),
    include_dir = "third_party/transcribe-cpp/include",
)

swift_linux_module(
    name = "ScribeToolCore_linux",
    srcs = glob(["Sources/ScribeToolCore/*.swift"]),
    module_name = "ScribeToolCore",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    testable = True,
    deps = [
        ":CTranscribe_linux",
        "//packages/agent-telemetry:AgentTelemetry_linux",
        "//packages/colab-gpu:ColabGPU_linux",
        "//packages/mcp-server:MCPServerKit_linux",
        "//packages/vitruvian-sdk:VitruvianToolKit_linux",
        "//packages/vitruvian-sdk:VitruvianToolProtocol_linux",
        "//tools/swift-linux:CryptoKit",
        "//tools/swift-linux:SQLite3",
    ],
)

swift_linux_module(
    name = "ScribeTool_linux",
    srcs = glob(["Sources/ScribeTool/*.swift"]),
    executable = True,
    module_name = "ScribeTool",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    deps = [
        ":ScribeToolCore_linux",
        "//packages/colab-gpu:ColabGPU_linux",
        "//packages/vitruvian-sdk:VitruvianToolKit_linux",
        "//packages/vitruvian-sdk:VitruvianToolProtocol_linux",
    ],
)

swift_linux_module(
    name = "ScribeToolCoreTests_linux",
    srcs = glob(["Tests/ScribeToolCoreTests/*.swift"]),
    module_name = "ScribeToolCoreTests",
    swift_version = "5",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    deps = [
        ":ScribeToolCore_linux",
        "//packages/colab-gpu:ColabGPU_linux",
        "//packages/vitruvian-sdk:VitruvianToolKit_linux",
        "//packages/vitruvian-sdk:VitruvianToolProtocol_linux",
    ],
)

build_test(
    name = "linux_typecheck",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    targets = [
        ":ScribeToolCoreTests_linux",
        ":ScribeTool_linux",
    ],
)

filegroup(
    name = "upstream_files",
    srcs = glob(["upstream/**"]),
)

vitruvian_scribe_folder(
    name = "tool-folder",
    binary = ":scribe-tool",
    license_file = "LICENSE",
    manifest = "vitruvian-tool.json",
    notices_file = "THIRD_PARTY_NOTICES.md",
    out_name = "built/vitruvian-scribe",
    tags = ["manual"],
    target_compatible_with = MACOS_ONLY,
    upstream = [":upstream_files"],
    visibility = ["//visibility:public"],
)

# Runs `vitruvian-tool validate` and the full SDK Protocol 2 conformance suite
# against the assembled folder with VITRUVIAN_SCRIBE_DRY_RUN=1.
rust_test(
    name = "conformance_test",
    size = "small",
    srcs = ["scripts/src/conformance_test.rs"],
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
        ":scribe-tool",
    ],
    edition = "2021",
    env = {
        "TOOL_PATH": "$(rootpath :scribe-tool)",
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
        "Sources/ScribeToolCore/Version.swift",
        "release-please-config.json",
        "vitruvian-tool.json",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath vitruvian-tool.json)",
        "RP_CONFIG_PATH": "$(rootpath release-please-config.json)",
        "RP_MANIFEST_PATH": "$(rootpath .release-please-manifest.json)",
        "VERSION_SWIFT_PATH": "$(rootpath Sources/ScribeToolCore/Version.swift)",
    },
    deps = ["//packages/atrium-extension-scripts:atrium_extension_scripts"],
)

# Linux-safe: checks vendored Handy catalog.json integrity, Silero VAD GGUF header,
# manifest-to-catalog option parity, and guarantees zero Handy brand assets exist.
rust_test(
    name = "catalog_test",
    size = "small",
    srcs = ["scripts/src/catalog_test.rs"],
    data = [
        "upstream/LICENSE",
        "upstream/src-tauri/resources/models/silero-vad-v6.2-F32.gguf",
        "upstream/src-tauri/src/catalog/catalog.json",
        "vitruvian-tool.json",
        ":upstream_files",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath vitruvian-tool.json)",
        "CATALOG_PATH": "$(rootpath upstream/src-tauri/src/catalog/catalog.json)",
        "VAD_PATH": "$(rootpath upstream/src-tauri/resources/models/silero-vad-v6.2-F32.gguf)",
        "UPSTREAM_LICENSE_PATH": "$(rootpath upstream/LICENSE)",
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

# Presubmit runs this package's Mac tests in the batched mac-tools unit in
# packages/vitruvian-sdk/BUILD, which shares one scarce Mac runner.

filegroup(
    name = "release_please_manifest",
    srcs = [".release-please-manifest.json"],
    visibility = ["//catalog:__pkg__"],
)

upstream_tracking(
    required_paths = [
        "sponsor-images/",
        "src-tauri/icons/",
        "src-tauri/resources/handy.png",
    ],
    upstream_branch = "main",
    upstream_name = "Handy",
    upstream_url = "https://github.com/cjpais/handy",
    watch_hints = {
        "src-tauri/Cargo.toml": "Upstream transcribe-cpp version may have bumped: check third_party/transcribe-cpp/ headers and RuntimeProvisioner.swift SHA-256 pins.",
        "src-tauri/resources/models/": "Upstream VAD model weights changed: verify TranscribeBridge.swift and catalog_test.rs.",
        "src-tauri/src/catalog/catalog.json": "Upstream model catalog changed: verify vitruvian-tool.json selectedModel options and ModelCatalog.swift featuredIDs.",
    },
)
