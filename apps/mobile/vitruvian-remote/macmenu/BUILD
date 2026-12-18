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

# //apps/mobile/vitruvian-remote/macmenu: the Vitruvian Remote menu bar app and
# the self-contained Vitruvian extension (dev.vitruvian.remote).
#
# Both doors share RemoteMenuCore, which supervises the bundled
# vitruvian-remote-agent binary (../macagent), manages settings and pairing,
# and detects when both the standalone app and the Vitruvian extension are
# installed on the same Mac so only the chosen one runs the agent or registers
# the Claude Code permission hook.
#
# Swift has no Gazelle, so this file is hand-written.

load("@build_bazel_rules_apple//apple:macos.bzl", "macos_application")
load("@build_bazel_rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

swift_library(
    name = "RemoteMenuCore",
    srcs = glob(["Sources/RemoteMenuCore/**/*.swift"]),
    module_name = "RemoteMenuCore",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = ["//packages/macos-permissions:MacPermissions"],
)

# Phone mirroring's protocol and input logic, free of AppKit so the tests pin
# it byte for byte (docs/phone-mirror.md).
swift_library(
    name = "MirrorKit",
    srcs = glob(["Sources/MirrorKit/**/*.swift"]),
    module_name = "MirrorKit",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
)

# Remote's phone mirror window, started by PhoneMirror from the menu app and
# the extension. It ships beside the pinned scrcpy-server jar.
swift_binary(
    name = "vitruvian-phone-mirror",
    srcs = glob(["Sources/PhoneMirrorWindow/*.swift"]),
    module_name = "PhoneMirrorWindow",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":MirrorKit",
        ":RemoteMenuCore",
    ],
)

swift_library(
    name = "RemoteMenuLib",
    srcs = glob(["Sources/RemoteMenu/**/*.swift"]),
    module_name = "RemoteMenu",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":RemoteMenuCore",
        "//packages/macos-permissions:MacPermissions",
    ],
)

# macOS-only + manual, like the other Mac apps: the macOS CI leg runs it by
# explicit label, where XCTest is available.
swift_test(
    name = "RemoteMenuTests",
    srcs = glob(
        ["Tests/**/*.swift"],
        exclude = ["Tests/RemoteToolTests/**"],
    ),
    # PhoneAppUpdateTests checks the built-in feed key against this file;
    # RemotePermissionsTests checks the two Info.plists' usage strings.
    data = [
        "Resources/Info.plist",
        "//apps/mobile/vitruvian-remote/macagent:Resources/AgentInfo.plist",
        # PhoneMirrorTests checks the Mac starts the Android grid by its real name.
        "//apps/mobile/vitruvian-remote:src/main/kotlin/dev/vitruvian/remote/mirror/MirrorHomeActivity.kt",
        "//catalog:public-key.txt",
        # MirrorKitTests checks the jar shipped is the one the client speaks to.
        "@scrcpy_server//file",
    ],
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":MirrorKit",
        ":RemoteMenuCore",
        "//packages/macos-permissions:MacPermissions",
        "//packages/macos-test-support:MacTestSupport",
    ],
)

# The Vitruvian Remote extension (dev.vitruvian.remote) for the Vitruvian
# desktop app: island panel, settings panel (every section on one page for an
# app with ui.sections, 4 tabs for one without), 6 commands, supervised
# vitruvian-remote-agent daemon, and standalone/extension coexistence.
swift_library(
    name = "RemoteToolCore",
    srcs = glob(["Sources/RemoteToolCore/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "RemoteToolCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":RemoteMenuCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

swift_test(
    name = "RemoteToolTests",
    size = "small",
    srcs = glob(["Tests/RemoteToolTests/**/*.swift"]),
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":RemoteMenuCore",
        ":RemoteToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# One live phone-mirroring session from the command line, to check PhoneMirror
# against a real phone without installing the app or the extension:
# bazel run --config=macos-app //apps/mobile/vitruvian-remote/macmenu:mirror-probe -- [seconds] [model]
swift_binary(
    name = "mirror-probe",
    srcs = glob(["Sources/MirrorProbe/*.swift"]),
    data = [
        ":vitruvian-phone-mirror",
        "@scrcpy_server//file",
    ],
    module_name = "MirrorProbe",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":RemoteMenuCore"],
)

swift_binary(
    name = "remote-tool",
    srcs = glob(["Sources/RemoteTool/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "RemoteToolProgram",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":RemoteMenuCore",
        ":RemoteToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# The extension as a self-contained folder the Vitruvian app can install:
# vitruvian-tool.json, bin/tool, and bin/vitruvian-remote-agent.
#
#   bazel build --config=macos-app //apps/mobile/vitruvian-remote/macmenu:tool-folder
#
# leaves bazel-bin/apps/mobile/vitruvian-remote/macmenu/built/remote/.
genrule(
    name = "tool-folder",
    srcs = [
        "atrium-extension/vitruvian-tool.json",
        "ThirdParty/scrcpy-LICENSE",
        ":remote-tool",
        ":vitruvian-phone-mirror",
        "@scrcpy_server//file",
        "//apps/mobile/vitruvian-remote/macagent",
    ],
    outs = [
        "built/remote/vitruvian-tool.json",
        "built/remote/bin/tool",
        "built/remote/bin/vitruvian-remote-agent",
        "built/remote/bin/vitruvian-phone-mirror",
        "built/remote/share/scrcpy-server",
        "built/remote/share/scrcpy-LICENSE",
    ],
    cmd = " && ".join([
        "mkdir -p $(RULEDIR)/built/remote/bin $(RULEDIR)/built/remote/share",
        "cp $(location atrium-extension/vitruvian-tool.json) $(RULEDIR)/built/remote/vitruvian-tool.json",
        "cp $(location :remote-tool) $(RULEDIR)/built/remote/bin/tool",
        "cp $(location //apps/mobile/vitruvian-remote/macagent:macagent) $(RULEDIR)/built/remote/bin/vitruvian-remote-agent",
        "cp $(location :vitruvian-phone-mirror) $(RULEDIR)/built/remote/bin/vitruvian-phone-mirror",
        "cp $(location @scrcpy_server//file) $(RULEDIR)/built/remote/share/scrcpy-server",
        "cp $(location ThirdParty/scrcpy-LICENSE) $(RULEDIR)/built/remote/share/scrcpy-LICENSE",
        "chmod +x $(RULEDIR)/built/remote/bin/tool $(RULEDIR)/built/remote/bin/vitruvian-remote-agent $(RULEDIR)/built/remote/bin/vitruvian-phone-mirror",
    ]),
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
)

rust_test(
    name = "tool_conformance_test",
    size = "medium",
    srcs = ["scripts/src/tool_conformance_test.rs"],
    data = [
        "built/remote/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:vitruvian-tool",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath built/remote/vitruvian-tool.json)",
        "VALIDATE_BIN": "$(rootpath //packages/vitruvian-sdk:vitruvian-tool)",
        # The app's time limits, five times over: beside builds and other
        # tests one answer took past two seconds in 16 runs of 20. A tool
        # that never answers still fails. See packages/vitruvian-sdk/README.md.
        "VITRUVIAN_CONFORMANCE_TIME_SCALE": "5",
    },
    tags = [
        "block-network",
        "manual",
    ],
    target_compatible_with = ["@platforms//os:macos"],
    deps = [":tool_conformance_lib"],
)

exports_files(
    [
        # The agent's app bundle (../macagent:install) wears Remote's icon too.
        "Resources/AppIcon.icns",
        "atrium-extension/vitruvian-tool.json",
    ],
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
)

# Verifies that the tool's version matches Version.swift, Info.plist, and
# vitruvian-remote's BUILD version, and that release-please-config.json updates
# all of them.
rust_test(
    name = "tool_version_test",
    size = "small",
    srcs = ["scripts/src/tool_version_test.rs"],
    data = [
        "Resources/Info.plist",
        "Sources/RemoteMenuCore/Version.swift",
        "atrium-extension/vitruvian-tool.json",
        "//apps/mobile/vitruvian-remote:BUILD",
        "//apps/mobile/vitruvian-remote:app_version_code",
        "//apps/mobile/vitruvian-remote:release-please-config.json",
        "//apps/mobile/vitruvian-remote/macagent:rs/src/server.rs",
    ],
    edition = "2021",
    deps = ["//packages/vitruvian-sdk:conformance_lib"],
)

# The menu finds the agent by the paths the installer writes; fail when they drift.
rust_test(
    name = "paths_match_installer_test",
    size = "small",
    srcs = ["scripts/src/paths_match_installer_test.rs"],
    data = [
        "Sources/RemoteMenuCore/AgentStatus.swift",
    ],
    edition = "2021",
    deps = ["//apps/mobile/vitruvian-remote/macagent:macagent_scripts_lib"],
)

# The release's zip of the extension (scripts/src/zip_tool), against stand-in
# programs and a stand-in lipo: what it holds, what it is called, the version
# it refuses, and the half-universal build it refuses.
rust_test(
    name = "zip_tool_test",
    size = "small",
    crate = ":zip_tool_lib",
    edition = "2021",
)

# bazel-bin/apps/mobile/vitruvian-remote/macmenu/VitruvianRemote.zip. `manual`
# for the same reason as VitruvianCode: macos_application transitions to a darwin
# platform, so target_compatible_with cannot keep it out of a Linux `//...`.
# MenuIcon.png/@2x are template images (black + alpha); macOS tints them for
# light and dark menu bars. Ad-hoc signed.
macos_application(
    name = "VitruvianRemote",
    # The phone mirror window and its server jar (docs/phone-mirror.md).
    additional_contents = {
        ":vitruvian-phone-mirror": "Helpers",
        "@scrcpy_server//file": "Resources",
        "ThirdParty/scrcpy-LICENSE": "Resources",
    },
    bundle_id = "com.vitruviansoftware.remote",
    bundle_name = "VitruvianRemote",
    infoplists = ["Resources/Info.plist"],
    minimum_os_version = "14.0",
    resources = [
        "Resources/AppIcon.icns",
        "Resources/MenuIcon.png",
        "Resources/MenuIcon@2x.png",
    ],
    tags = ["manual"],
    visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"],
    deps = [":RemoteMenuLib"],
)

# Presubmit runs this package's Mac tests in the batched mac-tools unit in
# packages/vitruvian-sdk/BUILD, which shares one scarce Mac runner.

# --- Rust ports ---------------------------------------------------------------

rust_library(
    name = "zip_tool_lib",
    srcs = ["scripts/src/zip_tool/lib.rs"],
    crate_name = "zip_tool_lib",
    edition = "2021",
)

rust_binary(
    name = "zip-tool",
    srcs = ["scripts/src/zip_tool/main.rs"],
    edition = "2021",
    deps = [":zip_tool_lib"],
)

test_suite(
    name = "zip_tool_lib_test",
    tests = [":zip_tool_test"],
)

rust_library(
    name = "install_lib",
    srcs = ["scripts/src/install/lib.rs"],
    crate_name = "install_lib",
    edition = "2021",
)

# `bazel run --config=macos-app //apps/mobile/vitruvian-remote/macmenu:install`
rust_binary(
    name = "install",
    srcs = ["scripts/src/install/main.rs"],
    data = [
        ":VitruvianRemote",
        "//apps/mobile/vitruvian-remote/macagent",
    ],
    edition = "2021",
    tags = ["manual"],
    deps = [":install_lib"],
)

rust_test(
    name = "install_lib_test",
    size = "small",
    crate = ":install_lib",
    edition = "2021",
)

rust_library(
    name = "publish_tool_lib",
    srcs = ["scripts/src/publish_tool/lib.rs"],
    crate_name = "publish_tool_lib",
    edition = "2021",
    deps = [":zip_tool_lib"],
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
    edition = "2021",
)

rust_library(
    name = "tool_conformance_lib",
    srcs = ["scripts/src/tool_conformance/lib.rs"],
    crate_name = "tool_conformance_lib",
    edition = "2021",
    deps = ["//packages/vitruvian-sdk:conformance_lib"],
)

rust_binary(
    name = "tool-conformance",
    srcs = ["scripts/src/tool_conformance/main.rs"],
    edition = "2021",
    deps = [":tool_conformance_lib"],
)

rust_test(
    name = "tool_conformance_lib_test",
    size = "small",
    crate = ":tool_conformance_lib",
    edition = "2021",
)
