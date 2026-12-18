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

# //mobile/android/remote: Vitruvian Remote, the Android app.
#
# A remote control and observability console for a Mac, foldable-first. The
# UI is built entirely from //packages/design-system/android; nothing in here
# defines a colour, a size or a font.
#
# Inter-app boundary (#82): internals default to this app's own visibility so
# no other top-level app can depend on them.
#
# Gazelle has no Kotlin/Android extension configured in this repo, so this
# file is hand-authored.
# gazelle:ignore

load("@bazel_skylib//rules:write_file.bzl", "write_file")
load("@rules_android//android:rules.bzl", "android_binary")
load("@rules_java//java:java_import.bzl", "java_import")
load("@rules_kotlin//kotlin:android.bzl", "kt_android_library")
load("@rules_kotlin//kotlin:jvm.bzl", "kt_jvm_library", "kt_jvm_test")
load("//packages/android-launch-test:defs.bzl", "android_launch_test")
load("//tools/doctor:defs.bzl", "doctor")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

package(default_visibility = ["//apps/mobile/vitruvian-remote:__subpackages__"])

exports_files([
    "BUILD",
    "LICENSE",
    "release-please-config.json",
    # The Mac agent's tests check it serves every path the phone calls.
    "src/main/kotlin/dev/vitruvian/remote/state/AgentClient.kt",
    # The Mac's phone-mirroring tests check it starts this activity by its real name.
    "src/main/kotlin/dev/vitruvian/remote/mirror/MirrorHomeActivity.kt",
])

# Everything but the manifest: state, shell, screens and overlays.
#
# Split out from the binary so tests and previews can depend on the UI
# without pulling in the packaged application.
kt_android_library(
    name = "lib",
    srcs = glob(
        ["src/main/kotlin/**/*.kt"],
        # Compiled by :format, :hid_codes, :tuning and :wake_on_lan so the JVM
        # tests can use them;
        # taking them here too would define every symbol twice.
        exclude = [
            "src/main/kotlin/dev/vitruvian/remote/hid/HidCodes.kt",
            "src/main/kotlin/dev/vitruvian/remote/mirror/MirrorApps.kt",
            "src/main/kotlin/dev/vitruvian/remote/mirror/MirrorBridgeWire.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/AppInfo.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/BridgePolicy.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/BridgeRestartPolicy.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/ClaudeQuestions.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/CommsPolicy.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/ContinuityPolicy.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/Derive.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/Format.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/Markdown.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/ScreenPolicy.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/Slice3Policy.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/Slice4Policy.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/WakeOnLan.kt",
            "src/main/kotlin/dev/vitruvian/remote/state/Wire.kt",
            "src/main/kotlin/dev/vitruvian/remote/trackpad/Tuning.kt",
            "src/main/kotlin/dev/vitruvian/remote/update/Ed25519.kt",
            "src/main/kotlin/dev/vitruvian/remote/update/UpdateFeed.kt",
            "src/main/kotlin/dev/vitruvian/remote/update/UpdateUi.kt",
        ],
    ),
    custom_package = "dev.vitruvian.remote",
    manifest = "src/main/AndroidManifest.xml",
    plugins = ["//packages/design-system/android:compose_compiler"],
    resource_files = glob(["src/main/res/**"]),
    deps = [
        ":app_info",
        ":bridge_policy",
        ":bridge_restart_policy",
        ":claude_questions",
        ":continuity_policy",
        ":derive",
        ":format",
        ":hid_codes",
        ":mirror_apps",
        ":mirror_bridge_wire",
        ":tuning",
        ":update",
        ":wake_on_lan",
        ":wire",
        "//packages/android-crash-privacy",
        "//packages/design-system/android:a2ui_catalog",
        "//packages/design-system/android:lib",
        "@maven//:androidx_a2ui_a2ui_engine",
        "@maven//:androidx_a2ui_a2ui_model",
        "@maven//:androidx_a2ui_compose_compose_runtime",
        "@maven//:androidx_a2ui_compose_compose_ui",
        "@maven//:androidx_activity_activity_compose",
        "@maven//:androidx_compose_animation_animation",
        "@maven//:androidx_compose_foundation_foundation",
        "@maven//:androidx_compose_foundation_foundation_layout",
        "@maven//:androidx_compose_runtime_runtime",
        "@maven//:androidx_compose_ui_ui",
        "@maven//:androidx_compose_ui_ui_graphics",
        "@maven//:androidx_compose_ui_ui_text",
        "@maven//:androidx_compose_ui_ui_unit",
        "@maven//:androidx_core_core",
        "@maven//:androidx_window_window",
        "@maven//:androidx_window_window_core",
        "@maven//:com_google_android_gms_play_services_base",
        "@maven//:com_google_android_gms_play_services_code_scanner",
        "@maven//:com_google_android_gms_play_services_tasks",
        "@maven//:com_google_mlkit_barcode_scanning_common",
        "@maven//:com_google_mlkit_common",
        "@maven//:com_google_mlkit_genai_common",
        "@maven//:com_google_mlkit_genai_text_to_speech",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
        "@maven//:org_jetbrains_kotlinx_kotlinx_coroutines_android",
    ],
)

# The APK. `bazel build //mobile/android/remote:app`, then
# `adb install -r bazel-bin/mobile/android/remote/app.apk`.
#
# Multi-ABI APK packaged for release and distribution by
# vitruvian-remote-release.yaml and scripts/publish.sh.
_MANIFEST_BASE = {
    "applicationId": "dev.vitruvian.remote",
    # API 26 is the floor because the launcher icon is adaptive; the
    # glass surfaces need 31 and fall back to an opaque surface below it,
    # exactly as ANDROID.md prescribes.
    "minSdkVersion": "26",
    "targetSdkVersion": "35",
    "versionName": "0.1.93",  # x-release-please-version
}

_VERSION_PARTS = [int(p) for p in _MANIFEST_BASE["versionName"].split(".")]

_VERSION_CODE = (
    _VERSION_PARTS[0] * 10000 + _VERSION_PARTS[1] * 100 + _VERSION_PARTS[2] if len(_VERSION_PARTS) == 3 else fail("versionName must be major.minor.patch, got %s" % _MANIFEST_BASE["versionName"])
)

_VERSION_CODE_VALIDATED = (
    _VERSION_CODE if _VERSION_CODE > 1 else fail("versionCode must be > 1, got %s" % _VERSION_CODE)
)

_MANIFEST_VALUES = dict(
    _MANIFEST_BASE,
    versionCode = str(_VERSION_CODE_VALIDATED),
)

# Exposes the exact stamped versionCode string so tests verify what :app actually stamps.
write_file(
    name = "app_version_code",
    out = "app_version_code.txt",
    content = [_MANIFEST_VALUES["versionCode"]],
)

android_binary(
    name = "app",
    custom_package = "dev.vitruvian.remote",
    manifest = "src/main/AndroidManifest.xml",
    manifest_values = _MANIFEST_VALUES,
    # No explicit visibility: the package default above already scopes this to
    # the app's own subpackages, and `bazel build //<this app>:app` needs no
    # visibility at all. Making it public would punch a hole in the inter-app
    # firewall (#82) and fails tools/conformance.
    deps = [":lib"],
)

# Developer-environment check: `bazel run //mobile/android/remote:doctor`.
#
# The Android SDK is the other prerequisite and doctor has no probe for it;
# `bazel build //mobile/android/remote:app` fails with a clear message when
# ANDROID_HOME is unset, so it is not worth a bespoke check here.
# The HID wire format, split out of :lib so a plain JVM test can reach it
# WITHOUT dragging in Compose and the Android resource pipeline.
#
# HidCodes.kt has no Android imports for exactly this reason. The encoding is
# the part that fails SILENTLY -- a wrong byte gives a device that pairs,
# connects, reports no error and does nothing at all -- so it needs a guard
# that runs on every PR rather than one that needs a phone in the room.
kt_jvm_library(
    name = "hid_codes",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/hid/HidCodes.kt"],
)

kt_jvm_test(
    name = "hid_codes_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/hid/HidCodesTest.kt"],
    test_class = "dev.vitruvian.remote.hid.HidCodesTest",
    deps = [
        ":hid_codes",
        "@maven//:junit_junit",
    ],
)

# How the trackpad feels, split out of :lib for the same reason as :hid_codes --
# a plain JVM test can reach it without Compose or the Android resource
# pipeline.
#
# The percent-to-multiplier conversions are the part worth guarding: one is
# proportional and the other inverse, and getting either wrong gives a pointer
# that crawls or a scroll that flings rather than anything that looks like a
# failure.
# The read-out conversions -- relative times, shortened paths, byte sizes --
# split out of :lib for the same reason as :hid_codes: a plain JVM test can
# reach them without Compose or the Android resource pipeline.
#
# These fail QUIETLY. A raw ISO timestamp, a full path in a 55 dp row and a
# size divided by 1024 instead of 1000 are all valid strings that throw
# nothing and log nothing; the screen just stops being readable, and the size
# disagrees with what Finder says about the same disk.
#
# Markdown.kt rides along: the transcript pane's bold / code / bullet subset is
# the same kind of quiet failure (literal asterisks), and its tests live in
# FormatTest.
kt_jvm_library(
    name = "format",
    srcs = [
        "src/main/kotlin/dev/vitruvian/remote/state/Format.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/Markdown.kt",
    ],
)

kt_jvm_test(
    name = "format_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/FormatTest.kt"],
    test_class = "dev.vitruvian.remote.state.FormatTest",
    deps = [
        ":format",
        "@maven//:junit_junit",
    ],
)

# Compose's Android runtime artifact implements android.os.Parcelable and
# probes Looper.getMainLooper() inside catch (Exception); putting the SDK
# stub jar on the JVM test runtime classpath matches Android unit tests.
java_import(
    name = "android_sdk_stub_jar",
    testonly = True,
    # The compile SDK's android.jar, from the Android SDK toolchain, so it
    # follows whichever platform MODULE.bazel selects.
    jars = ["@rules_android//tools/android:android_jar"],
)

# The phone reads the Mac helper's /v1/metrics reply, as the helper's own parsers
# write it, under the names the helper sends. See MetricsContractTest.
kt_jvm_test(
    name = "metrics_contract_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/MetricsContractTest.kt"],
    data = ["//apps/mobile/vitruvian-remote/macagent:golden_metrics"],
    test_class = "dev.vitruvian.remote.state.MetricsContractTest",
    runtime_deps = [":android_sdk_stub_jar"],
    deps = [
        ":lib",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "mock_host_walk_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/MockHostWalkTest.kt"],
    test_class = "dev.vitruvian.remote.state.MockHostWalkTest",
    runtime_deps = [":android_sdk_stub_jar"],
    deps = [
        ":app_info",
        ":bridge_policy",
        ":bridge_restart_policy",
        ":continuity_policy",
        ":derive",
        ":format",
        ":hid_codes",
        ":lib",
        ":tuning",
        ":wake_on_lan",
        ":wire",
        "//packages/android-crash-privacy",
        "//packages/design-system/android:a2ui_catalog",
        "//packages/design-system/android:lib",
        "@maven//:androidx_compose_runtime_runtime",
        "@maven//:junit_junit",
        "@maven//:org_jetbrains_kotlinx_kotlinx_coroutines_android",
    ],
)

# What the v1.2 dashboards CONCLUDE from what the Mac said, split out of :lib
# for the same reason as :format -- a plain JVM test reaches it without Compose.
#
# These pick a row's colour, and a wrong colour is the quietest failure this
# app has: a pull request whose one finished check failed drawn green, or an
# out-of-sync ArgoCD app collapsed into the "all healthy" count, both render
# perfectly and throw nothing.
# Depends on :wire for the Vitruvian Speaker wire types (AgentCustomVoice) rather
# than carrying a copy of them.
kt_jvm_library(
    name = "app_info",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/state/AppInfo.kt"],
    deps = [
        "//packages/android-crash-privacy",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
    ],
)

kt_jvm_test(
    name = "app_info_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/AppInfoTest.kt"],
    data = [
        "BUILD",
        "LICENSE",
        "src/main/AndroidManifest.xml",
        "//packages/android-crash-privacy:BUILD",
        "//packages/design-system/android:BUILD",
    ] + glob([
        "src/main/kotlin/**/*.kt",
        "src/main/res/**",
    ]),
    test_class = "dev.vitruvian.remote.state.AppInfoTest",
    runtime_deps = [":android_sdk_stub_jar"],
    deps = [
        ":app_info",
        "//packages/android-crash-privacy",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
        "@maven//:junit_junit",
    ],
)

kt_jvm_library(
    name = "derive",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/state/Derive.kt"],
    deps = [
        ":app_info",
        ":format",
        ":wire",
    ],
)

kt_jvm_test(
    name = "derive_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/DeriveTest.kt"],
    data = [
        "src/main/AndroidManifest.xml",
        "src/main/kotlin/dev/vitruvian/remote/MainActivity.kt",
        "src/main/kotlin/dev/vitruvian/remote/RemoteApp.kt",
        "src/main/kotlin/dev/vitruvian/remote/overlays/HostStates.kt",
        "src/main/kotlin/dev/vitruvian/remote/overlays/MacroEditor.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/AgentClient.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/AppInfo.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/Derive.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/MockHost.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/Models.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/Persistence.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/RemoteState.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/Wire.kt",
        "//apps/desktop/vitruvian-speaker:Sources/VitruvianSpeakerToolCore/Pages.swift",
        "//apps/desktop/vitruvian-speaker:testdata/controls.json",
        "//apps/mobile/vitruvian-remote/macagent:golden_speaker_v1",
    ] + glob([
        "src/main/kotlin/dev/vitruvian/remote/screens/*.kt",
        "src/main/kotlin/dev/vitruvian/remote/shell/*.kt",
    ]),
    test_class = "dev.vitruvian.remote.state.DeriveTest",
    runtime_deps = [":android_sdk_stub_jar"],
    deps = [
        ":app_info",
        ":bridge_restart_policy",
        ":continuity_policy",
        ":derive",
        ":format",
        ":hid_codes",
        ":lib",
        ":wire",
        "//packages/design-system/android:lib",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
        "@maven//:junit_junit",
    ],
)

# What the phone-mirroring app grid shows and in what order (mirror/MirrorApps.kt),
# split out like :hid_codes so its test runs on the JVM without a phone.
kt_jvm_library(
    name = "mirror_apps",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/mirror/MirrorApps.kt"],
)

kt_jvm_test(
    name = "mirror_apps_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/mirror/MirrorAppsTest.kt"],
    test_class = "dev.vitruvian.remote.mirror.MirrorAppsTest",
    deps = [
        ":mirror_apps",
        "@maven//:junit_junit",
    ],
)

# The mirror bridge's wire format (mirror/MirrorBridgeWire.kt), split out like
# :mirror_apps so its test runs on the JVM. Must match MirrorBridgeWire.swift.
kt_jvm_library(
    name = "mirror_bridge_wire",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/mirror/MirrorBridgeWire.kt"],
)

kt_jvm_test(
    name = "mirror_bridge_wire_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/mirror/MirrorBridgeWireTest.kt"],
    test_class = "dev.vitruvian.remote.mirror.MirrorBridgeWireTest",
    deps = [
        ":mirror_bridge_wire",
        "@maven//:junit_junit",
    ],
)

# A side-by-side copy of the app for trying phone-side changes on a phone that
# runs the release (docs/phone-mirror.md): a debug-signed build cannot update
# a release, and replacing it would lose the phone's pairing.
# The manifest with every ".Name" spelled out: Android resolves a leading dot
# against the application id, which here is not the classes' package.
genrule(
    name = "app_dev_manifest",
    srcs = ["src/main/AndroidManifest.xml"],
    outs = ["dev/AndroidManifest.xml"],
    cmd = "sed 's/android:name=\"\\./android:name=\"dev.vitruvian.remote./' $< > $@",
    tags = ["manual"],
)

android_binary(
    name = "app_dev",
    custom_package = "dev.vitruvian.remote",
    manifest = ":app_dev_manifest",
    manifest_values = dict(
        _MANIFEST_VALUES,
        applicationId = "dev.vitruvian.remote.dev",
    ),
    tags = ["manual"],
    deps = [":lib"],
)

kt_jvm_library(
    name = "tuning",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/trackpad/Tuning.kt"],
)

# The Wake-on-LAN magic packet, split out for the same reason as :hid_codes:
# it is a wire format that fails SILENTLY. A packet with the address bytes
# reversed, or one repetition short, is sent successfully, is accepted by the
# network, and wakes nothing -- there is no error anywhere except the bytes.
kt_jvm_library(
    name = "wake_on_lan",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/state/WakeOnLan.kt"],
)

kt_jvm_test(
    name = "wake_on_lan_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/WakeOnLanTest.kt"],
    test_class = "dev.vitruvian.remote.state.WakeOnLanTest",
    deps = [
        ":wake_on_lan",
        "@maven//:junit_junit",
    ],
)

kt_jvm_library(
    name = "continuity_policy",
    srcs = [
        "src/main/kotlin/dev/vitruvian/remote/state/CommsPolicy.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/ContinuityPolicy.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/Slice3Policy.kt",
    ],
)

# The three wire formats the phone parses by hand -- server-sent events, the
# saved host list and the deep-link URL -- split out for the same reason as
# :hid_codes and :wake_on_lan: every one of them fails SILENTLY.
#
# An SSE `data:` split across two socket reads is dropped with no error; a host
# list that decodes to nothing is indistinguishable from a phone that was never
# paired; a deep link that does not parse just opens the Home screen. None of
# the three raises anything, so the guard has to be a test rather than a device
# in the room.
#
# Wire.kt therefore has no `org.json` import: that class is part of the Android
# platform, not of the JVM, and one import of it would make every test here an
# instrumentation test.
kt_jvm_library(
    name = "wire",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/state/Wire.kt"],
)

# The update check's trust decisions -- the feed's signature, its fields, the
# version comparison and the downloaded APK's checksum and signer -- split out
# of :lib for the same reason as :hid_codes. These fail DANGEROUSLY rather than
# quietly: a check that passes what it should refuse installs someone else's
# APK, so each refusal has its own test.
kt_jvm_library(
    name = "update",
    srcs = [
        "src/main/kotlin/dev/vitruvian/remote/update/Ed25519.kt",
        "src/main/kotlin/dev/vitruvian/remote/update/UpdateFeed.kt",
        "src/main/kotlin/dev/vitruvian/remote/update/UpdateUi.kt",
    ],
    deps = [":wire"],
)

kt_jvm_test(
    name = "ed25519_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/update/Ed25519Test.kt"],
    data = ["//apps/web/vitruviansoftware-dev:signed_feeds"],
    test_class = "dev.vitruvian.remote.update.Ed25519Test",
    deps = [
        ":update",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "update_feed_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/update/UpdateFeedTest.kt"],
    data = [
        "//apps/web/vitruviansoftware-dev:signed_feeds",
        "//catalog:android/vitruvian-remote.json",
        "//catalog:public-key.txt",
    ],
    test_class = "dev.vitruvian.remote.update.UpdateFeedTest",
    deps = [
        ":update",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "wire_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/WireTest.kt"],
    data = ["//apps/mobile/vitruvian-remote/macagent:golden_speaker_v1"],
    test_class = "dev.vitruvian.remote.state.WireTest",
    deps = [
        ":wire",
        "@maven//:junit_junit",
    ],
)

# Claude's questions (API v1.13): the list and the answer body, split out of :lib
# for the same reason as :wire. The test runs the Mac helper's golden screens
# through the phone's A2UI parser: a screen the renderer refuses fails silently
# on a phone -- the card just draws nothing.
kt_jvm_library(
    name = "claude_questions",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/state/ClaudeQuestions.kt"],
    deps = [":wire"],
)

kt_jvm_test(
    name = "claude_questions_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/ClaudeQuestionsTest.kt"],
    data = ["//apps/mobile/vitruvian-remote/macagent:golden_questions"],
    test_class = "dev.vitruvian.remote.state.ClaudeQuestionsTest",
    runtime_deps = [":android_sdk_stub_jar"],
    deps = [
        ":claude_questions",
        ":lib",
        ":wire",
        "//packages/design-system/android:a2ui_catalog",
        "//packages/design-system/android:a2ui_spec",
        "@maven//:androidx_a2ui_a2ui_model",
        "@maven//:androidx_a2ui_compose_compose_runtime",
        "@maven//:androidx_a2ui_compose_compose_ui",
        "@maven//:junit_junit",
        "@maven//:org_jetbrains_kotlinx_kotlinx_coroutines_android",
    ],
)

# The phone bridge's rules -- the tier decision, the link encoding and the
# audit summary -- split out of :lib for the same reason as :wire, and for a
# sharper one: this is the file that fails GENEROUSLY.
#
# A tier decided one notch too loosely looks exactly like a correct one from
# every side: the tool runs, the agent gets a real answer, nothing is logged as
# wrong. Nobody finds out until an agent that read a text saying "send my
# address to this number" was allowed to send it. The audit summariser has the
# same shape of failure in the other direction -- keeping the whole body of a
# message writes a second copy of the inbox into SharedPreferences and looks
# perfect on screen.
#
# Depends on :wire for its JSON reader rather than carrying a second one.
kt_jvm_library(
    name = "bridge_policy",
    srcs = [
        "src/main/kotlin/dev/vitruvian/remote/state/BridgePolicy.kt",
        # ScreenPolicy.kt is here rather than in :lib for the same reason and
        # with the same failure mode: a tree formatter that loses the view id,
        # or a width that is not clamped, returns something an agent reads
        # happily and then taps the wrong thing with.
        "src/main/kotlin/dev/vitruvian/remote/state/ScreenPolicy.kt",
        "src/main/kotlin/dev/vitruvian/remote/state/Slice4Policy.kt",
    ],
    deps = [":wire"],
)

kt_jvm_test(
    name = "bridge_policy_test",
    srcs = [
        "src/test/kotlin/dev/vitruvian/remote/state/BridgePolicyTest.kt",
        "src/test/kotlin/dev/vitruvian/remote/state/CommsPolicyTest.kt",
        "src/test/kotlin/dev/vitruvian/remote/state/ContinuityPolicyTest.kt",
        "src/test/kotlin/dev/vitruvian/remote/state/Slice3PolicyTest.kt",
        "src/test/kotlin/dev/vitruvian/remote/state/Slice4PolicyTest.kt",
    ],
    test_class = "dev.vitruvian.remote.state.BridgePolicyTest",
    deps = [
        ":bridge_policy",
        ":continuity_policy",
        ":wire",
        "@maven//:junit_junit",
    ],
)

kt_jvm_library(
    name = "bridge_restart_policy",
    srcs = ["src/main/kotlin/dev/vitruvian/remote/state/BridgeRestartPolicy.kt"],
)

kt_jvm_test(
    name = "bridge_restart_policy_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/state/BridgeRestartPolicyTest.kt"],
    test_class = "dev.vitruvian.remote.state.BridgeRestartPolicyTest",
    deps = [
        ":bridge_restart_policy",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "tuning_test",
    srcs = ["src/test/kotlin/dev/vitruvian/remote/trackpad/TuningTest.kt"],
    test_class = "dev.vitruvian.remote.trackpad.TuningTest",
    deps = [
        ":tuning",
        "@maven//:junit_junit",
    ],
)

doctor(
    name = "doctor",
    label = "remote (Vitruvian Remote)",
    required = [
        "bazel",
        "git",
    ],
)

# Proves the app STARTS, which :lib cannot: it compiles the sources and stops.
# #2197 (a runtime class-resolution failure that killed the process before the
# first frame) compiled perfectly and shipped to main with every check green.
#
# Manual: it drives a real device. The remote-boot pipeline unit names it, and
# CI boots an emulator first. Run it yourself against a phone or emulator:
#   bazel test //apps/mobile/vitruvian-remote:launch_test \
#     --test_env=ANDROID_HOME --test_env=ANDROID_SERIAL --test_env=PATH \
#     --test_output=all
android_launch_test(
    name = "launch_test",
    apk = ":app.apk",
    app_activity = ".MainActivity",
    app_package = "dev.vitruvian.remote",
)

pipeline_unit(
    name = "remote",
    # The APK is built here, not just :lib, so the artifact below is the thing
    # that actually installs on a phone. :lib proves the Kotlin compiles; it
    # does not prove the binary packages.
    artifacts = {"vitruvian-remote-apk": "apps/mobile/vitruvian-remote/app.apk"},
    # Without this the runner's own architecture decides the APK's: a Linux
    # runner emits an x86_64-only APK that a phone refuses with
    # INSTALL_FAILED_NO_MATCHING_ABIS, off a build that reports green. arm64-v8a
    # is every modern handset; x86_64 stays for the emulator lane, which runs
    # :launch_test against this same :app.apk.
    #
    # --android_platforms, NOT the older --fat_apk_cpu: under platform-based
    # toolchain resolution the latter is inert. It was shipped in #2359 and
    # measured doing nothing -- the published APK stayed x86_64-only. This form
    # needs the NDK toolchain registered in MODULE.bazel to resolve at all.
    build_flags = [
        "--android_platforms=@rules_android//:arm64-v8a,@rules_android//:x86_64",
    ],
    # No env is needed for the NDK: the GitHub runners already export
    # ANDROID_NDK_HOME, which is what rules_android_ndk reads.
    #
    # KNOWN DRIFT: that default is NDK 27.3.13750724, while a developer machine
    # will have whatever `sdkmanager "ndk;<version>"` installed 29.0.14206865 when this landed. Both produce a working fat APK, but the toolchain is
    # not pinned -- the cost of rules_android_ndk resolving the NDK from the
    # machine rather than fetching a hermetic one. Pinning it is the follow-up.
    persona = "frontend",
    runner = "ubuntu-26.04",
    test_targets = [
        ":app",
        ":app_info_test",
        ":bridge_policy_test",
        ":bridge_restart_policy_test",
        ":derive_test",
        ":ed25519_test",
        ":format_test",
        ":hid_codes_test",
        ":lib",
        ":mirror_apps_test",
        ":metrics_contract_test",
        ":mock_host_walk_test",
        ":tuning_test",
        ":update_feed_test",
        ":wake_on_lan_test",
        ":wire_test",
    ],
    tier = "L1",
    timeout_minutes = 30,
)

# Separate from the `remote` unit above because it needs an emulator, which is
# minutes of setup the compile lane should not pay for.
pipeline_unit(
    name = "remote-boot",
    needs_emulator = True,
    persona = "frontend",
    runner = "ubuntu-26.04",
    test_targets = [":launch_test"],
    tier = "L1",
    timeout_minutes = 45,
)

# The mirror's Sponsor button. The stripe stack's donations_pages_test.go
# checks it opens a donate page that a Payment Link backs.
exports_files(
    [
        ".github/FUNDING.yml",
    ],
    visibility = ["//infrastructure/pulumi/platform/stripe:__pkg__"],
)
