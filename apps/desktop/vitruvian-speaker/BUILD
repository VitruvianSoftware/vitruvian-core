load("@build_bazel_rules_apple//apple:macos.bzl", "macos_application")
load("@build_bazel_rules_swift//swift:swift_binary.bzl", "swift_binary")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

# Inter-app boundary (#82): default targets to vitruvian-speaker-internal
# visibility so other apps cannot depend on its internals.
package(default_visibility = ["//apps/desktop/vitruvian-speaker:__subpackages__"])

swift_library(
    name = "VitruvianSpeakerCore",
    srcs = glob(["Sources/VitruvianSpeakerCore/**/*.swift"]),
    module_name = "VitruvianSpeakerCore",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        "//packages/colab-gpu:ColabGPU",
        "//packages/macos-permissions:MacPermissions",
    ],
)

swift_library(
    name = "VitruvianSpeakerLib",
    srcs = glob(["Sources/VitruvianSpeaker/**/*.swift"]),
    module_name = "VitruvianSpeaker",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianSpeakerCore",
        "//packages/macos-permissions:MacPermissions",
        "//packages/sentry-lite:SentryLite",
    ],
)

swift_test(
    name = "VitruvianSpeakerTests",
    # The tool's tests and the view snapshots are targets of their own,
    # below: they link the tool's core and the app's views, which this
    # target does not.
    srcs = glob(
        ["Tests/**/*.swift"],
        exclude = [
            "Tests/VitruvianSpeakerTestSupport/**",
            "Tests/VitruvianSpeakerToolTests/**",
            "Tests/VitruvianSpeakerViewTests/**",
        ],
    ),
    # ProductionReadinessTests reads Sources/Info.plist; SharedRulebookCasesTests
    # reads every JSON case under testdata/; AIVoiceTests compares the AI
    # voice's lock with its copy in AIVoiceLock.swift.
    data = glob([
        "Sources/**/*.swift",
        "testdata/**",
    ]) + [
        "Resources/Info.plist",
        "Resources/VitruvianSpeaker.entitlements",
        "Resources/ai-voice/requirements.lock",
    ],
    # Never the real Beeper Desktop (23373) or Courier (23390).
    env = {
        "VITRUVIAN_SPEAKER_BEEPER_URL": "http://localhost:9",
        "VITRUVIAN_SPEAKER_COURIER_URL": "http://localhost:9",
    },
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianSpeakerCore",
        ":VitruvianSpeakerTestSupport",
        "//packages/colab-gpu:ColabGPU",
        "//packages/macos-permissions:MacPermissions",
        "//packages/macos-test-support:MacTestSupport",
    ],
)

# What both test targets wait with: one hang guard per test, shared by all
# its waits (WaitBudget), so they give up under the 300 s target timeout.
swift_library(
    name = "VitruvianSpeakerTestSupport",
    testonly = True,
    srcs = glob(["Tests/VitruvianSpeakerTestSupport/**/*.swift"]),
    module_name = "VitruvianSpeakerTestSupport",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
)

# The app's views without Entry.swift (whose @main no test can link), as the
# module VitruvianSpeaker, compiled for @testable import: VitruvianSpeakerViewTests
# renders them. Test-only; the app itself is VitruvianSpeakerLib.
swift_library(
    name = "VitruvianSpeakerViews",
    testonly = True,
    srcs = glob(
        ["Sources/VitruvianSpeaker/**/*.swift"],
        exclude = ["Sources/VitruvianSpeaker/Entry.swift"],
    ),
    features = ["swift.enable_testing"],
    module_name = "VitruvianSpeaker",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    # App.swift imports SentryLite, as VitruvianSpeakerLib does.
    deps = [
        ":VitruvianSpeakerCore",
        "//packages/macos-permissions:MacPermissions",
        "//packages/sentry-lite:SentryLite",
    ],
)

# A render harness, not a test of how anything looks: it draws Settings ›
# Chats' Beeper and Courier sections, light and dark, to PNGs in the test's
# undeclared outputs (bazel-testlogs/.../VitruvianSpeakerViewTests/test.outputs),
# and asserts only that each drew at a sensible size. A person reads the
# PNGs before a view change ships: green tests have shipped a broken layout
# before. Nothing here reads or writes this Mac's settings or secrets.
swift_test(
    name = "VitruvianSpeakerViewTests",
    size = "small",
    srcs = glob(["Tests/VitruvianSpeakerViewTests/**/*.swift"]),
    env = {
        "VITRUVIAN_SPEAKER_BEEPER_URL": "http://localhost:9",
        "VITRUVIAN_SPEAKER_COURIER_URL": "http://localhost:9",
    },
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianSpeakerCore",
        ":VitruvianSpeakerViews",
        "//packages/macos-test-support:MacTestSupport",
    ],
)

# The Speaker tool for the Vitruvian app (docs/superpowers/plans/2026-10-12-vitruvian-tools-for-everyone-stage-f.md):
# a second door to this app. What it knows, apart from the link to the
# app: the settings file both share, Vitruvian Speaker's program and its flags,
# the two pages, and the state machine behind a link protocol, so the tests
# drive it without a process. It links the MIT kit and protocol
# (packages/vitruvian-sdk) and VitruvianSpeakerCore, for the settings' shape.
swift_library(
    name = "VitruvianSpeakerToolCore",
    srcs = glob(["Sources/VitruvianSpeakerToolCore/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VitruvianSpeakerToolCore",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianSpeakerCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# Against a settings file in the temporary folder, a driver that answers
# itself and a link that records. Nothing here starts Vitruvian Speaker.
swift_test(
    name = "VitruvianSpeakerToolTests",
    # Medium (300 s), so every wait's 240 s hang guard (Waiting.swift) fails
    # the test at its own line before the whole target times out.
    size = "medium",
    srcs = glob(["Tests/VitruvianSpeakerToolTests/**/*.swift"]),
    # Never the real Beeper Desktop (23373) or Courier (23390).
    env = {
        "VITRUVIAN_SPEAKER_BEEPER_URL": "http://localhost:9",
        "VITRUVIAN_SPEAKER_COURIER_URL": "http://localhost:9",
    },
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianSpeakerCore",
        ":VitruvianSpeakerTestSupport",
        ":VitruvianSpeakerToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# The tool's program: the kit's loop around VitruvianSpeakerToolCore, and
# nothing else.
swift_binary(
    name = "vitruvian-speaker-tool",
    srcs = glob(["Sources/VitruvianSpeakerTool/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VitruvianSpeakerToolProgram",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":VitruvianSpeakerCore",
        ":VitruvianSpeakerToolCore",
        "//packages/vitruvian-sdk:VitruvianToolKit",
        "//packages/vitruvian-sdk:VitruvianToolProtocol",
    ],
)

# The style lab: rewrites real replies "for listening" with the shipped
# instruction, models and fidelity check, and times each (lab/style-lab).
# A developer's measuring tool: never shipped, never speaks.
#
#   bazel run --config=macos-app //apps/desktop/vitruvian-speaker:style-lab -- --data "<data folder>"
swift_binary(
    name = "style-lab",
    srcs = glob(["lab/style-lab/*.swift"]),
    module_name = "VitruvianSpeakerStyleLab",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":VitruvianSpeakerCore"],
)

# The tool as a folder the app can add: the manifest and bin/tool, as the
# release zips them (scripts/publish.sh). Without google-oauth-client.json,
# which only the release's zip holds (scripts/zip-tool.sh): CI has no
# secrets, and the tests need no sign-in client.
#
#   bazel build --config=macos-app //apps/desktop/vitruvian-speaker:tool-folder
#
# leaves bazel-bin/apps/desktop/vitruvian-speaker/built/vitruvian-speaker/.
genrule(
    name = "tool-folder",
    srcs = [
        "atrium-extension/vitruvian-tool.json",
        ":vitruvian-speaker-tool",
    ],
    outs = [
        "built/vitruvian-speaker/vitruvian-tool.json",
        "built/vitruvian-speaker/bin/tool",
    ],
    cmd = "cp $(location atrium-extension/vitruvian-tool.json) $(RULEDIR)/built/vitruvian-speaker/vitruvian-tool.json && cp $(location :vitruvian-speaker-tool) $(RULEDIR)/built/vitruvian-speaker/bin/tool",
    tags = ["manual"],
    target_compatible_with = ["@platforms//os:macos"],
)

# The built folder through `vitruvian-tool validate` and the conformance
# script, in a scratch folder of its own: its home, its data folder
# (VITRUVIAN_SPEAKER_DATA_FOLDER), no Vitruvian Speaker app (VITRUVIAN_SPEAKER_PROGRAM empty)
# and messages under a prefix of its own. The program's `--where` must name
# that data folder first. Then the handshake, a command refused as not set
# up, an unknown command, the island panel opened and tapped, refusals, a
# status, and a clean exit. Then end to end over the same JSON-RPC: the
# island and all five settings sections drawn within the protocol's limits,
# changes read back from the settings and secrets files in the data folder,
# and the island's More settings button answered with `open` (a caption, and
# no `open`, for an app without ui.open.settings). Then none of the app's files in the scratch home's .gemini. Last,
# in a second scratch home, the chat monitor started from settings with
# Slack on and the extension chosen: the program must still answer seconds
# later (1.19.0 crashed there), and `bin/tool --claude-stop-hook` must answer
# `{}` and exit 0. It starts the real program (bin/tool, from :tool-folder
# below).
rust_test(
    name = "tool_conformance_test",
    size = "medium",
    srcs = ["atrium-extension/src/conformance_test.rs"],
    data = [
        "built/vitruvian-speaker/vitruvian-tool.json",
        ":tool-folder",
        "//packages/vitruvian-sdk:conformance",
        "//packages/vitruvian-sdk:vitruvian-tool",
    ],
    edition = "2021",
    env = {
        "MANIFEST_PATH": "$(rootpath built/vitruvian-speaker/vitruvian-tool.json)",
        "CONFORMANCE_BIN": "$(rootpath //packages/vitruvian-sdk:conformance)",
        "VALIDATE_BIN": "$(rootpath //packages/vitruvian-sdk:vitruvian-tool)",
        # The app's time limits, five times over: beside builds and other
        # tests, Remote's tool missed two seconds in 16 runs of 20. A tool
        # that never answers still fails. See packages/vitruvian-sdk/README.md.
        "VITRUVIAN_CONFORMANCE_TIME_SCALE": "5",
    },
    tags = [
        "block-network",
        "manual",
    ],
    target_compatible_with = ["@platforms//os:macos"],
    deps = [
        "//packages/vitruvian-sdk:conformance_lib",
        "@crates//:serde_json",
    ],
)

# The tool's version is the app's, in the manifest, the tool's Version.swift
# and the app's; and release-please writes all three. Not tied to macOS.
rust_test(
    name = "tool_version_test",
    size = "small",
    srcs = ["atrium-extension/src/version_test.rs"],
    data = [
        "Package.swift",
        "Sources/VitruvianSpeakerCore/Version.swift",
        "Sources/VitruvianSpeakerToolCore/Version.swift",
        "atrium-extension/vitruvian-tool.json",
        "release-please-config.json",
    ],
    edition = "2021",
    deps = [
        "//packages/vitruvian-sdk:conformance_lib",
        "@crates//:serde_json",
    ],
)

macos_application(
    name = "VitruvianSpeaker",
    bundle_id = "com.vitruviansoftware.speaker",
    bundle_name = "Vitruvian Speaker",
    entitlements = "Resources/VitruvianSpeaker.entitlements",
    executable_name = "VitruvianSpeaker",
    infoplists = ["Resources/Info.plist"],
    minimum_os_version = "14.0",
    resources = ["Resources/AppIcon.icns"],
    tags = ["manual"],
    deps = [":VitruvianSpeakerLib"],
)

# `bazel run //apps/desktop/vitruvian-speaker:sync-secrets` -- put Vitruvian Speaker's
# Slack user token on this Mac from Bitwarden, so the vault is the only place
# it lives. Uses the session //tools/sync-env-secrets:unlock caches.
rust_binary(
    name = "sync-secrets",
    srcs = ["scripts/src/sync_secrets/main.rs"],
    edition = "2021",
    deps = [":sync_secrets_lib"],
)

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

rust_test(
    name = "zip_tool_lib_test",
    size = "small",
    crate = ":zip_tool_lib",
    edition = "2021",
)

test_suite(
    name = "zip_tool_test",
    tests = [":zip_tool_lib_test"],
)

rust_library(
    name = "sync_secrets_lib",
    srcs = ["scripts/src/sync_secrets/lib.rs"],
    crate_name = "sync_secrets_lib",
    edition = "2021",
)

rust_test(
    name = "sync_secrets_lib_test",
    size = "small",
    crate = ":sync_secrets_lib",
    edition = "2021",
)

test_suite(
    name = "sync_secrets_test",
    tests = [":sync_secrets_lib_test"],
)

rust_library(
    name = "publish_lib",
    srcs = ["scripts/src/publish/lib.rs"],
    crate_name = "publish_lib",
    edition = "2021",
)

rust_binary(
    name = "publish",
    srcs = ["scripts/src/publish/main.rs"],
    edition = "2021",
    deps = [":publish_lib"],
)

rust_test(
    name = "publish_lib_test",
    size = "small",
    crate = ":publish_lib",
    edition = "2021",
)

test_suite(
    name = "publish_test",
    tests = [":publish_lib_test"],
)

# The mirror's Sponsor button. The stripe stack's donations_pages_test.go
# checks it opens a donate page that a Payment Link backs.
exports_files(
    [
        ".github/FUNDING.yml",
        "Sources/VitruvianSpeakerToolCore/Pages.swift",
        "testdata/controls.json",
        "testdata/state_v1.json",
    ],
    visibility = [
        "//apps/mobile/vitruvian-remote:__subpackages__",
        "//infrastructure/pulumi/platform/stripe:__pkg__",
    ],
)
