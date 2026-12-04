# Copyright (c) 2026 VitruvianSoftware
# gazelle:ignore

load("@rules_android//android:rules.bzl", "android_binary")
load("@rules_java//java:java_import.bzl", "java_import")
load("@rules_kotlin//kotlin:android.bzl", "kt_android_library")
load("@rules_kotlin//kotlin:jvm.bzl", "kt_jvm_library", "kt_jvm_test")
load("//apps/suites/vitruvian-wand:version.bzl", "VITRUVIAN_WAND_VERSION", "VITRUVIAN_WAND_VERSION_CODE")
load("//apps/suites/vitruvian-wand/android:defs.bzl", "vitruvian_wand_multi_abi_apk")
load("//packages/android-launch-test:defs.bzl", "android_launch_test")

package(default_visibility = ["//apps/suites/vitruvian-wand/android:__subpackages__"])

kt_jvm_library(
    name = "core",
    srcs = glob(["src/main/kotlin/com/vitruviansoftware/wand/core/*.kt"]),
)

kt_jvm_test(
    name = "gesture_planner_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/wand/core/GesturePlannerTest.kt"],
    test_class = "com.vitruviansoftware.wand.core.GesturePlannerTest",
    deps = [
        ":core",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "actions_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/wand/core/ActionsTest.kt"],
    test_class = "com.vitruviansoftware.wand.core.ActionsTest",
    deps = [
        ":core",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "stroke_coordinator_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/wand/core/StrokeCoordinatorTest.kt"],
    test_class = "com.vitruviansoftware.wand.core.StrokeCoordinatorTest",
    deps = [
        ":core",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "native_engine_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/wand/core/NativeEngineTest.kt"],
    test_class = "com.vitruviansoftware.wand.core.NativeEngineTest",
    deps = [
        ":core",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "wand_header_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/wand/core/WandHeaderTest.kt"],
    test_class = "com.vitruviansoftware.wand.core.WandHeaderTest",
    deps = [
        ":core",
        "@maven//:junit_junit",
    ],
)

# Fails if WandScreens.kt puts two buttons side by side in a plain Row: one-line
# labels then truncate on a phone ("SCAN & PA…"). See the test for why it reads source.
kt_jvm_test(
    name = "button_rows_wrap_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/wand/ui/ButtonRowsWrapTest.kt"],
    data = ["src/main/kotlin/com/vitruviansoftware/wand/ui/WandScreens.kt"],
    test_class = "com.vitruviansoftware.wand.ui.ButtonRowsWrapTest",
    deps = ["@maven//:junit_junit"],
)

test_suite(
    name = "core_test",
    tests = [
        ":actions_test",
        ":button_rows_wrap_test",
        ":gesture_planner_test",
        ":native_engine_test",
        ":stroke_coordinator_test",
        ":wand_header_test",
        ":wand_sentry_test",
    ],
)

java_import(
    name = "android_sdk_stub_jar",
    testonly = True,
    # The compile SDK's android.jar, from the Android SDK toolchain, so it
    # follows whichever platform MODULE.bazel selects.
    jars = ["@rules_android//tools/android:android_jar"],
)

kt_jvm_test(
    name = "wand_sentry_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/wand/WandSentryTest.kt"],
    data = [
        "src/main/AndroidManifest.xml",
        "src/main/kotlin/com/vitruviansoftware/wand/MainActivity.kt",
        "//apps/suites/vitruvian-wand:version.bzl",
    ],
    test_class = "com.vitruviansoftware.wand.WandSentryTest",
    deps = [
        ":android_sdk_stub_jar",
        ":lib",
        "//packages/android-crash-privacy",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
        "@maven//:junit_junit",
    ],
)

# WandVersion.NAME, from //apps/suites/vitruvian-wand:version.bzl, so the
# crash-report release name moves with every release.
genrule(
    name = "wand_version_kt",
    outs = ["WandVersion.kt"],
    cmd = "printf '%s\\n' 'package com.vitruviansoftware.wand' '' '/** The release this build is: from version.bzl. */' 'object WandVersion {' '  const val NAME: String = \"{v}\"' '}' > $@".replace("{v}", VITRUVIAN_WAND_VERSION),
)

kt_android_library(
    name = "lib",
    srcs = glob(
        ["src/main/kotlin/**/*.kt"],
        exclude = ["src/main/kotlin/com/vitruviansoftware/wand/core/*.kt"],
    ) + [":wand_version_kt"],
    custom_package = "com.vitruviansoftware.wand",
    manifest = "src/main/AndroidManifest.xml",
    plugins = ["//packages/design-system/android:compose_compiler"],
    resource_files = glob(["src/main/res/**"]),
    deps = [
        ":core",
        "//packages/android-crash-privacy",
        "//packages/design-system/android:lib",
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
        "@maven//:androidx_core_core_ktx",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
        "@maven//:org_jetbrains_kotlinx_kotlinx_coroutines_android",
        "@maven//:org_jetbrains_kotlinx_kotlinx_coroutines_core_jvm",
    ],
)

android_binary(
    name = "vitruvian_wand_apk_binary",
    custom_package = "com.vitruviansoftware.wand",
    manifest = "src/main/AndroidManifest.xml",
    manifest_values = {
        "applicationId": "com.vitruviansoftware.wand",
        "minSdkVersion": "26",
        "targetSdkVersion": "35",
        "versionCode": str(VITRUVIAN_WAND_VERSION_CODE),
        "versionName": VITRUVIAN_WAND_VERSION,
    },
    tags = ["manual"],
    deps = [
        ":lib",
        "//apps/suites/vitruvian-wand/android/jni:vitruvian_wand_jni_cc",
    ],
)

vitruvian_wand_multi_abi_apk(
    name = "vitruvian_wand_apk",
    apk = ":vitruvian_wand_apk_binary",
)

# The same app for the launch test. The release APK above is ARM only, and the
# CI emulator is x86_64, so this one adds x86_64; arm64-v8a stays for an
# emulator on Apple silicon or a phone. Never published.
vitruvian_wand_multi_abi_apk(
    name = "vitruvian_wand_launch_test_apk",
    apk = ":vitruvian_wand_apk_binary",
    platforms = [
        "@rules_android//:arm64-v8a",
        "@rules_android//:x86_64",
    ],
)

# Proves the app starts on a device: install, launch MainActivity, fail on a
# crash. On a fresh install Wand shows its "Accessibility Service Not Enabled"
# banner and asks for permissions; reaching MainActivity's first frame without
# a crash is the pass. Manual (it needs a device); the
# vitruvian-wand-android-launch pipeline unit runs it on an emulator.
#   bazel test //apps/suites/vitruvian-wand/android:launch_test \
#     --test_env=ANDROID_HOME --test_env=ANDROID_SERIAL --test_env=PATH \
#     --test_output=all
android_launch_test(
    name = "launch_test",
    apk = ":vitruvian_wand_launch_test_apk",
    app_activity = ".MainActivity",
    app_package = "com.vitruviansoftware.wand",
)
