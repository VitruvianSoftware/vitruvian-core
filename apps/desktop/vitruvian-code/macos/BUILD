load("@build_bazel_rules_apple//apple:apple.bzl", "apple_universal_binary")
load("@build_bazel_rules_apple//apple:macos.bzl", "macos_application")
load("@build_bazel_rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/pipeline:defs.bzl", "pipeline_unit")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

# The shared core: built into this app AND into the Vitruvian desktop app (#1851).
# Swift 6 mode because Vitruvian's Core module is. Nothing here may import a
# Vitruvian module: the dependency runs one way, MIT into GPL.
# It is a module of its own because the app target has `@main`: linking that
# into the XCTest target gives a duplicate `_main` symbol (#807), so any code
# the tests need lives here.
swift_library(
    name = "VitruvianCodeCore",
    srcs = [":shared_sources"],
    features = ["swift.enable_v6"],
    module_name = "VitruvianCodeCore",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = [
        "//apps/desktop/vitruvian-atrium:__pkg__",
        "//apps/desktop/vitruvian-code:__subpackages__",
    ],
)

# The one list of shared source files: it is both what VitruvianCodeCore compiles
# and what Vitruvian's pin hashes, so the two cannot drift apart.
filegroup(
    name = "shared_sources",
    srcs = glob(["Sources/VitruvianCodeCore/**/*.swift"]),
    visibility = ["//apps/desktop/vitruvian-atrium:__pkg__"],
)

# The shared chat view: the SwiftUI the Code extension shows its chat with,
# and this app its own (ChatWindowController.swift hosts it).
# It takes the engine, its text and what differs between the apps as inputs,
# so, like the core, it may import no Vitruvian module. A module of its own so
# that the core stays free of SwiftUI.
#
# `data` is what the library needs beside it at run time: both apps' bundles
# get these files in Contents/Resources, where VitruvianCodeMermaidPage looks.
swift_library(
    name = "VitruvianCodeUI",
    srcs = [":shared_ui_sources"],
    data = [":shared_ui_resources"],
    features = ["swift.enable_v6"],
    module_name = "VitruvianCodeUI",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = [
        "//apps/desktop/vitruvian-atrium:__pkg__",
        "//apps/desktop/vitruvian-code:__subpackages__",
    ],
    deps = [
        ":VitruvianCodeCore",
        # The code blocks' colours; Vitruvian Courier uses it too.
        "//packages/syntax-highlight:SyntaxHighlight",
    ],
)

# As `shared_sources`: what VitruvianCodeUI compiles and what Vitruvian's pin
# hashes are this one list.
filegroup(
    name = "shared_ui_sources",
    srcs = glob(["Sources/VitruvianCodeUI/**/*.swift"]),
    visibility = ["//apps/desktop/vitruvian-atrium:__pkg__"],
)

# What the chat view ships beside its code: the copy of Mermaid the diagram
# cards draw with, and Mermaid's licence (../THIRD_PARTY_NOTICES.md). Listed by
# name, as Package.swift lists them, so a file added to the folder is shipped
# by both builds or by neither. Vitruvian's pin hashes these too: a newer
# Mermaid is a change to that app.
filegroup(
    name = "shared_ui_resources",
    srcs = [
        "Sources/VitruvianCodeUI/Resources/mermaid.min.js",
        "Sources/VitruvianCodeUI/Resources/mermaid-LICENSE.txt",
    ],
    visibility = ["//apps/desktop/vitruvian-atrium:__pkg__"],
)

# The Code tool for the Vitruvian app (docs/superpowers/plans/2026-10-12-vitruvian-tools-for-everyone-stage-f.md):
# what it knows, apart from the link to the app. The settings host over
# settings.json, the two pages, the words in fifteen languages, and the
# state machine behind a link protocol, so the tests drive it without a
# process. Swift 6 mode, as the core. It links the MIT kit and protocol
# (packages/vitruvian-sdk) and the shared libraries, and nothing of the
# Vitruvian app.
swift_library(
    name = "VitruvianCodeToolCore",
    srcs = glob(["Sources/VitruvianCodeToolCore/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VitruvianCodeToolCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianCodeCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# Against an engine over files held in memory, a link that records and a
# window that records. Nothing here starts a process or reaches the home
# folder.
swift_test(
    name = "VitruvianCodeToolTests",
    size = "small",
    srcs = glob(["Tests/VitruvianCodeToolTests/**/*.swift"]),
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianCodeCore",
        ":VitruvianCodeToolCore",
        "//packages/macos-test-support:MacTestSupport",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# The tool's program: AppKit on the main thread for the Quick Prompt's
# window, the kit's loop on a thread of its own, and VitruvianCodeToolCore
# between them; nothing else.
swift_binary(
    name = "vitruvian-code-tool",
    srcs = glob(["Sources/VitruvianCodeTool/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VitruvianCodeToolProgram",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianCodeCore",
        ":VitruvianCodeToolCore",
        ":VitruvianCodeUI",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# The tool as a folder the app can add: the manifest, bin/tool, bundled Node,
# the bundled Claude ACP helper, and the copy of Mermaid the chat's diagram
# cards draw with beside the program, where VitruvianCodeMermaidPage /
# BundledNode look for an executable that is no bundle.
# The mirror's release zips the same files.
#
#   bazel build --config=macos-app //apps/desktop/vitruvian-code/macos:tool-folder
#
# leaves bazel-bin/apps/desktop/vitruvian-code/macos/built/vitruvian-code/.
genrule(
    name = "tool-folder",
    srcs = [
        "atrium-extension/vitruvian-tool.json",
        "Sources/VitruvianCodeUI/Resources/mermaid.min.js",
        ":vitruvian-code-tool",
        ":node_helper",
        "//apps/desktop/vitruvian-code/macos/claude-helper:bundle_files",
    ],
    outs = [
        "built/vitruvian-code/vitruvian-tool.json",
        "built/vitruvian-code/bin/tool",
        "built/vitruvian-code/bin/mermaid.min.js",
        "built/vitruvian-code/bin/node",
        "built/vitruvian-code/bin/claude-helper/claude-helper.mjs",
    ],
    cmd = "mkdir -p $(RULEDIR)/built/vitruvian-code/bin/claude-helper && cp $(location atrium-extension/vitruvian-tool.json) $(RULEDIR)/built/vitruvian-code/vitruvian-tool.json && cp $(location :vitruvian-code-tool) $(RULEDIR)/built/vitruvian-code/bin/tool && cp $(location Sources/VitruvianCodeUI/Resources/mermaid.min.js) $(RULEDIR)/built/vitruvian-code/bin/mermaid.min.js && cp $(location :node_helper) $(RULEDIR)/built/vitruvian-code/bin/node && chmod 755 $(RULEDIR)/built/vitruvian-code/bin/node && cp $(location //apps/desktop/vitruvian-code/macos/claude-helper:bundle_files) $(RULEDIR)/built/vitruvian-code/bin/claude-helper/claude-helper.mjs",
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
)

# The built folder through `vitruvian-tool validate` and the conformance
# script, under a home of its own: the handshake, a command, an unknown
# command, the island panel opened and tapped, refusals, and a clean exit.
# It starts the real program.
#
# Exclusive: the script holds the tool to the app's time limits (two seconds
# to answer, two to exit after shutdown), which are a person's machine's.
# Beside VitruvianCodeTests and Swift compiles on a 3-vCPU CI runner the
# whole script ran in 6-7 s instead of 1, and the exit missed its two
# seconds; alone it measures the tool, not the runner. conformance_alone_test
# keeps the tag. Running alone only keeps other tests of the same Bazel run
# away, not builds and tests beside it on the machine, so the limits are also
# stretched five times, as Remote's and Speaker's are (#6735): a tool that
# never answers still fails. See packages/vitruvian-sdk/README.md.
rust_test(
    name = "tool_conformance_test",
    size = "medium",
    srcs = ["atrium-extension/src/conformance_test.rs"],
    data = [
        "built/vitruvian-code/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
        "//packages/vitruvian-sdk:vitruvian-tool",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath built/vitruvian-code/vitruvian-tool.json)",
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "VALIDATE_BIN": "$(rootpath //packages/vitruvian-sdk:vitruvian-tool)",
        "VITRUVIAN_CONFORMANCE_TIME_SCALE": "5",
    },
    tags = [
        "block-network",
        "exclusive",
        "manual",
    ],
    target_compatible_with = ["@platforms//os:macos"],
)

# tool_conformance_test runs alone: see its comment. Not tied to macOS.
rust_test(
    name = "conformance_alone_test",
    size = "small",
    srcs = ["atrium-extension/src/conformance_alone_test.rs"],
    data = ["BUILD"],
    edition = "2021",
    env = {"BUILD_FILE": "$(rootpath BUILD)"},
)

# The tool's version is the app's, in the manifest, the tool's Version.swift
# and the app's; and release-please writes all three. Not tied to macOS.
rust_test(
    name = "tool_version_test",
    size = "small",
    srcs = ["atrium-extension/src/version_test.rs"],
    data = [
        "Package.swift",
        "Sources/VitruvianCode/Version.swift",
        "Sources/VitruvianCodeToolCore/Version.swift",
        "atrium-extension/vitruvian-tool.json",
        "//apps/desktop/vitruvian-code:release_please_config",
    ],
    edition = "2021",
    deps = ["@crates//:serde_json"],
)

# The permissions the app shows up front and in Settings → Permissions: what
# Code and the AI agents it starts may touch. A module of its own, not part of
# the core, so the core and the Atrium tool built on it stay free of the
# permissions package (the tool runs under Atrium's permissions). Swift 6
# mode, as the package.
swift_library(
    name = "VitruvianCodePermissions",
    srcs = glob(["Sources/VitruvianCodePermissions/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VitruvianCodePermissions",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = ["//packages/macos-permissions:MacPermissions"],
)

# Vitruvian Code is a dependency-free SwiftUI/AppKit menu-bar agent (LSUIElement).
# Swift has no Gazelle, so this BUILD file is hand-written. The library is
# constrained to macOS so a Linux `bazel build //...` skips it instead of
# failing to find an Apple toolchain.
swift_library(
    name = "VitruvianCodeLib",
    srcs = glob(["Sources/VitruvianCode/**/*.swift"]),
    module_name = "VitruvianCode",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianCodeCore",
        ":VitruvianCodePermissions",
        ":VitruvianCodeUI",
        "//packages/macos-permissions:MacPermissions",
        "//packages/sentry-lite:SentryLite",
    ],
)

# Unit tests for the pure-logic pieces. Depends on the two shared libraries only
# (NOT the app lib), so no `@main` is linked in. macOS-only + `manual` like the app bundle,
# so a Linux `bazel build/test //...` skips it; the macOS CI leg runs it by
# explicit label (#807).
swift_test(
    name = "VitruvianCodeTests",
    # The tool's tests are a target of their own, below: they link the
    # tool's core, which this target does not.
    srcs = glob(
        ["Tests/**/*.swift"],
        exclude = ["Tests/VitruvianCodeToolTests/**"],
    ),
    # EngineHostTests reads the shared sources to prove they name no app's
    # saved-settings key and only run tools that exist. SharedCasesTests reads
    # the examples it shares with the bot's tests. ChatSymbolsTests reads the
    # chat view's sources to prove every SF Symbol it draws exists.
    # MermaidPageTests draws a diagram with the shipped copy of Mermaid.
    # TimelineTests reads the standalone host and its Settings to prove the
    # timeline's edge is kept under one key.
    # ClaudeSDKConnectionTests runs the bundled helper on the bundled Node against a fake
    # `claude` (testdata/claude-sdk), so it needs Node and the helper as data; the contract
    # tests read the helper's protocol examples. The Node is the one for the machine's own
    # architecture, from the same repositories `node_helper` joins. Only the tests read the
    # two variables: the app's own lookup (BundledNode.locate) is unchanged.
    # CodePermissionsTests reads the app's Info.plist and entitlements.
    data = [
        "Resources/Info.plist",
        "Resources/VitruvianCode.entitlements",
        "Sources/VitruvianCode/ConfigManager.swift",
        "Sources/VitruvianCode/SettingsView.swift",
        "Sources/VitruvianCode/StandaloneHost.swift",
        ":shared_sources",
        ":shared_ui_resources",
        ":shared_ui_sources",
        "//apps/desktop/vitruvian-code:testdata_files",
        "//apps/desktop/vitruvian-code/macos/claude-helper:bundle_files",
        "//apps/desktop/vitruvian-code/macos/claude-helper:protocol_files",
    ] + select({
        "@platforms//cpu:arm64": ["@nodejs_darwin_arm64//:node_bin"],
        "//conditions:default": ["@nodejs_darwin_amd64//:node_bin"],
    }),
    env = select({
        "@platforms//cpu:arm64": {
            "CLAUDE_SDK_TEST_HELPER": "$(rlocationpath //apps/desktop/vitruvian-code/macos/claude-helper:bundle_files)",
            "CLAUDE_SDK_TEST_NODE": "$(rlocationpath @nodejs_darwin_arm64//:node_bin)",
        },
        "//conditions:default": {
            "CLAUDE_SDK_TEST_HELPER": "$(rlocationpath //apps/desktop/vitruvian-code/macos/claude-helper:bundle_files)",
            "CLAUDE_SDK_TEST_NODE": "$(rlocationpath @nodejs_darwin_amd64//:node_bin)",
        },
    }),
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianCodeCore",
        ":VitruvianCodePermissions",
        ":VitruvianCodeUI",
        "//packages/macos-permissions:MacPermissions",
        "//packages/macos-test-support:MacTestSupport",
    ],
)

# Produces bazel-bin/apps/desktop/vitruvian-code/macos/VitruvianCode.zip
# containing "Vitruvian Code.app" (its program is VitruvianCode, inside).
#
# `tags = ["manual"]` keeps this out of wildcard builds (`//...`, `//apps/desktop/vitruvian-code/...`)
# so a Linux `bazel build //...` skips it. `target_compatible_with` does NOT work
# here: macos_application applies an incoming transition to an apple `darwin_*`
# platform, and target_compatible_with is evaluated AFTER that transition, so the
# macOS constraint is always satisfied and the target is never skipped on Linux --
# it instead fails toolchain resolution ("No matching toolchains found"). The macOS
# CI leg builds this by explicit label, which ignores `manual`.
#
# AppIcon.icns is passed as a loose `resources` file (NOT `app_icons`): the
# Info.plist references the icon via `CFBundleIconFile=AppIcon`, and `app_icons`
# would require an `*.xcassets/*.appiconset` asset catalog compiled by `actool`,
# which is only available with a full Xcode install. A loose .icns avoids that.
#
# No `provisioning_profile` or signing identity is configured, so rules_apple
# ad-hoc signs the bundle by default ("codesign --identity -").
# The Rust bot engine as a universal macOS Mach-O, which only exists to be
# split. XProtect refuses a universal app that holds a fat helper ("Internal
# Xprotect Error" from syspolicy_check), so the app ships a thin copy per
# architecture, `bot-engine-arm64` and `bot-engine-x86_64`, and the program picks
# the one for its own architecture at run time (VitruvianCodeSupport and
# BundledNode). Same for Node below.
apple_universal_binary(
    name = "bot_engine_universal",
    binary = "//apps/desktop/vitruvian-code/src:bot-engine",
    forced_cpus = [
        "x86_64",
        "arm64",
    ],
    minimum_os_version = "14.0",
    platform_type = "macos",
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
)

# `bot-engine-arm64` and `bot-engine-x86_64`: each the thin slice for its
# architecture, signed ad hoc.
[genrule(
    name = "bot_engine_helper_" + arch,
    srcs = [":bot_engine_universal"],
    outs = ["bot-engine-" + arch],
    cmd = "/usr/bin/lipo -thin " + arch + " $(location :bot_engine_universal) -output $@ && chmod 755 $@ && /usr/bin/codesign --force --sign - --identifier com.vitruviansoftware.code.bot-engine $@",
    executable = True,
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
) for arch in [
    "arm64",
    "x86_64",
]]

# The tool folder's `bin/node` (Gatekeeper does not assess the tool folder as an
# app) and the mirror build keep the one fat Node; the app does not hold it.
genrule(
    name = "node_helper",
    srcs = [
        "Resources/node.entitlements",
        "@nodejs_darwin_amd64//:node_bin",
        "@nodejs_darwin_arm64//:node_bin",
    ],
    outs = ["node"],
    cmd = "/usr/bin/lipo -create $(location @nodejs_darwin_arm64//:node_bin) $(location @nodejs_darwin_amd64//:node_bin) -output $@ && chmod 755 $@ && /usr/bin/strip -x $@ && /usr/bin/codesign --force --sign - --identifier com.vitruviansoftware.code.node --entitlements $(location Resources/node.entitlements) $@",
    executable = True,
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
)

# `node-arm64` and `node-x86_64` for the app: each Node release is already thin,
# so each is copied, stripped of local/debug symbols, and signed with the JIT entitlements.
[genrule(
    name = "node_helper_" + arch,
    srcs = [
        "Resources/node.entitlements",
        "@nodejs_darwin_" + ("amd64" if arch == "x86_64" else "arm64") + "//:node_bin",
    ],
    outs = ["node-" + arch],
    cmd = "cp $(location @nodejs_darwin_" + ("amd64" if arch == "x86_64" else "arm64") + "//:node_bin) $@ && chmod 755 $@ && /usr/bin/strip -x $@ && /usr/bin/codesign --force --sign - --identifier com.vitruviansoftware.code.node --entitlements $(location Resources/node.entitlements) $@",
    executable = True,
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
) for arch in [
    "arm64",
    "x86_64",
]]

genrule(
    name = "claude_helper_bundle",
    srcs = ["//apps/desktop/vitruvian-code/macos/claude-helper:bundle_files"],
    outs = ["claude-helper.mjs"],
    cmd = "cp $(location //apps/desktop/vitruvian-code/macos/claude-helper:bundle_files) $@",
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
)

macos_application(
    name = "VitruvianCode",
    additional_contents = {
        ":bot_engine_helper_arm64": "Helpers",
        ":bot_engine_helper_x86_64": "Helpers",
        ":claude_helper_bundle": "Resources/claude-helper",
        ":node_helper_arm64": "Helpers",
        ":node_helper_x86_64": "Helpers",
    },
    bundle_id = "com.vitruviansoftware.code",
    bundle_name = "Vitruvian Code",
    executable_name = "VitruvianCode",
    infoplists = ["Resources/Info.plist"],
    minimum_os_version = "14.0",
    resources = ["Resources/AppIcon.icns"],
    tags = ["manual"],
    # App-internal (#82): CI builds this by explicit label, which ignores
    # visibility; nothing outside //apps/desktop/vitruvian-code may dep the bundle.
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":VitruvianCodeLib"],
)

rust_test(
    name = "mirror_build_test",
    size = "large",
    srcs = ["scripts/src/mirror_build_test.rs"],
    # The tests and the examples they share with the bot as well: the test
    # also runs `swift test`. The release bundler and what it copies, because
    # the test also packages the build the way a release does.
    data = [
        "Package.swift",
        ":bundle-app",
        "//packages/macos-permissions:mirror_files",
        "//packages/macos-test-support:mirror_files",
        "//packages/syntax-highlight:mirror_files",
        ":node_helper",
        "//apps/desktop/vitruvian-code/macos/claude-helper:bundle_files",
        # The contract tests read the helper's protocol examples.
        "//apps/desktop/vitruvian-code/macos/claude-helper:protocol_files",
        "//apps/desktop/vitruvian-code/src:bot-engine",
    ] + glob([
        "Resources/**",
        "Sources/**",
        "Tests/**",
    ]) + ["//apps/desktop/vitruvian-code:testdata_files"],
    edition = "2021",
    env = {
        "BOT_BIN": "$(rootpath //apps/desktop/vitruvian-code/src:bot-engine)",
        "BUNDLE_BIN": "$(rootpath :bundle-app)",
        "HELPER_BUNDLE": "$(rootpath //apps/desktop/vitruvian-code/macos/claude-helper:bundle_files)",
        "NODE_BIN": "$(rootpath :node_helper)",
    },
    env_inherit = ["DEVELOPER_DIR"],
    # SwiftPM wants the real toolchain and its own sandbox: run outside Bazel's.
    # Marked exclusive so its multi-core SwiftPM build does not starve
    # tool_conformance_test's 2-second IPC timeout on 3-vCPU macOS CI runners.
    tags = [
        "exclusive",
        # uncached: Package.swift takes the newest vitruvian-sdk release from
        # GitHub, which no input here names. A stored pass would hide a release
        # that breaks the mirror's build.
        "local",
        "manual",
    ],
    target_compatible_with = ["@platforms//os:macos"],
)

# The app Bazel built holds the copy of Mermaid the chat view ships.
# It reads the archive `:VitruvianCode` already produced, so it costs no build
# where the app is built: the macos-build job of .github/workflows/ci.yaml,
# which runs it by label. It is deliberately not in the unit below, which does
# not build the app and would have to.
rust_test(
    name = "app_holds_mermaid_test",
    size = "small",
    srcs = ["scripts/src/app_holds_mermaid_test.rs"],
    data = [
        ":VitruvianCode",
        ":shared_ui_resources",
    ],
    edition = "2021",
    env = {
        "APP_NAME": "Vitruvian Code",
        "ARCHIVE_PATHS": "$(rootpaths :VitruvianCode)",
        "RESOURCE_PATHS": "$(rootpaths :shared_ui_resources)",
    },
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
    deps = [":vitruvian_code_scripts_lib"],
)

# The app Bazel built holds the release's universal layout: a thin
# Contents/Helpers/bot-engine-arm64 and bot-engine-x86_64 and no fat bot-engine,
# verifies the code signature, and confirms `--dry-run` works in an isolated empty
# environment for each one this Mac can run.
rust_test(
    name = "app_holds_bot_test",
    size = "small",
    srcs = ["scripts/src/app_holds_bot_test.rs"],
    data = [
        ":VitruvianCode",
    ],
    edition = "2021",
    env = {
        "APP_NAME": "Vitruvian Code",
        "ARCHIVE_PATHS": "$(rootpaths :VitruvianCode)",
    },
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
    deps = [":vitruvian_code_scripts_lib"],
)

# The built app answers a permissions probe and exits (see app_probe_test.rs).
rust_test(
    name = "app_probe_test",
    size = "small",
    srcs = ["scripts/src/app_probe_test.rs"],
    data = [":VitruvianCode"],
    edition = "2021",
    env = {"ARCHIVE_PATHS": "$(rootpaths :VitruvianCode)"},
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
)

rust_test(
    name = "app_holds_node_test",
    size = "small",
    srcs = ["scripts/src/app_holds_node_test.rs"],
    data = [
        ":VitruvianCode",
        "//:.nvmrc",
        "//apps/desktop/vitruvian-code/macos/claude-helper:bundle_files",
    ],
    edition = "2021",
    env = {
        "APP_NAME": "Vitruvian Code",
        "ARCHIVE_PATHS": "$(rootpaths :VitruvianCode)",
        "HELPER_BUNDLE_PATH": "$(rootpath //apps/desktop/vitruvian-code/macos/claude-helper:bundle_files)",
        "NVMRC_PATH": "$(rootpath //:.nvmrc)",
    },
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
    deps = [":vitruvian_code_scripts_lib"],
)

rust_binary(
    name = "bazel-app-holds-node",
    srcs = ["scripts/src/bin/bazel_app_holds_node.rs"],
    edition = "2021",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":vitruvian_code_scripts_lib"],
)

alias(
    name = "bazel_app_holds_node",
    actual = ":bazel-app-holds-node",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
)

# --- Rust ports of vitruvian-code scripts -------------------------------------

rust_library(
    name = "vitruvian_code_scripts_lib",
    srcs = glob(
        ["scripts/src/**/*.rs"],
        exclude = [
            "scripts/src/*_test.rs",
            "scripts/src/bin/*.rs",
        ],
    ),
    crate_name = "vitruvian_code_scripts_lib",
    edition = "2021",
    deps = ["//packages/script-env:script_env"],
)

rust_test(
    name = "vitruvian_code_scripts_lib_test",
    size = "small",
    crate = ":vitruvian_code_scripts_lib",
    # bundle.rs reads Resources/node.entitlements and Resources/Info.plist next
    # to the program.
    data = [
        "Resources/Info.plist",
        "Resources/node.entitlements",
    ],
    edition = "2021",
)

rust_test(
    name = "sign_and_notarize_test",
    size = "small",
    srcs = ["scripts/src/sign_and_notarize_test.rs"],
    data = [
        "Resources/VitruvianCode.entitlements",
        "Resources/node.entitlements",
        "//apps/desktop/vitruvian-code:sign_and_notarize_script",
    ],
    edition = "2021",
    env = {
        "ENTITLEMENTS_PATH": "$(rootpath Resources/VitruvianCode.entitlements)",
        "NODE_ENTITLEMENTS_PATH": "$(rootpath Resources/node.entitlements)",
        "SIGN_SCRIPT": "$(rootpath //apps/desktop/vitruvian-code:sign_and_notarize_script)",
    },
)

rust_binary(
    name = "bazel-app-holds-mermaid",
    srcs = ["scripts/src/bin/bazel_app_holds_mermaid.rs"],
    edition = "2021",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":vitruvian_code_scripts_lib"],
)

[alias(
    name = n,
    actual = ":bazel-app-holds-mermaid",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
) for n in [
    "bazel_app_holds_mermaid",
]]

rust_binary(
    name = "bazel-app-holds-bot",
    srcs = ["scripts/src/bin/bazel_app_holds_bot.rs"],
    edition = "2021",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":vitruvian_code_scripts_lib"],
)

[alias(
    name = n,
    actual = ":bazel-app-holds-bot",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
) for n in [
    "bazel_app_holds_bot",
]]

rust_binary(
    name = "bundle-app",
    srcs = ["scripts/src/bin/bundle.rs"],
    edition = "2021",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":vitruvian_code_scripts_lib"],
)

[alias(
    name = n,
    actual = ":bundle-app",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
) for n in [
    "bundle_app",
]]

rust_binary(
    name = "check-packaged-app",
    srcs = ["scripts/src/bin/check_packaged_app.rs"],
    edition = "2021",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":vitruvian_code_scripts_lib"],
)

[alias(
    name = n,
    actual = ":check-packaged-app",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
) for n in [
    "check_packaged_app",
]]

rust_binary(
    name = "record-acp-fixture",
    srcs = ["scripts/src/bin/record_acp_fixture.rs"],
    edition = "2021",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
    deps = [":vitruvian_code_scripts_lib"],
)

[alias(
    name = n,
    actual = ":record-acp-fixture",
    visibility = ["//apps/desktop/vitruvian-code:__subpackages__"],
) for n in [
    "record_acp_fixture",
]]

# Mac runners are scarce (5 at a time on GitHub's free plan), so this unit
# lists only what needs a Mac: Swift, app bundles, and tests whose code differs
# on macOS. Tests that pass on Linux run in ci.yaml's build-test whenever they
# are affected, so listing them here only spent Mac time running them twice.
pipeline_unit(
    name = "vitruvian-code-macos",
    depends_on = ["vitruvian-code-src"],
    persona = "frontend",
    runner = "xcode-27",
    test_targets = [
        ":VitruvianCodeTests",
        ":VitruvianCodeToolTests",
        ":app_probe_test",
        ":mirror_build_test",
        ":tool_conformance_test",
        ":vitruvian-code-tool",
        "//apps/desktop/vitruvian-code/macos/claude-helper:bundle_isolated_load_test",
        "//apps/desktop/vitruvian-code/macos/claude-helper:helper_test",
        "//apps/desktop/vitruvian-code/macos/claude-helper:node_lock_test",
        "//apps/desktop/vitruvian-code/macos/claude-helper:third_party_notices_test",
        "//apps/desktop/vitruvian-code/macos/claude-helper:update_bundle_0_test",
        "//apps/desktop/vitruvian-code/macos/claude-helper:update_bundle_1_test",
    ],
    tier = "L1",
    timeout_minutes = 30,
)

filegroup(
    name = "docs_files",
    srcs = [
        "README.md",
        "Resources/VitruvianCode.entitlements",
        "Resources/node.entitlements",
        # The top-level README links the atrium-extension folder.
        "atrium-extension/vitruvian-tool.json",
    ],
    visibility = ["//apps/desktop/vitruvian-code:__pkg__"],
)
