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

# //packages/design-system/android: Vitruvian for Jetpack Compose.
#
# The Kotlin half of the design system. The web package next door
# (//packages/design-system/web) is the source of truth for the language; this
# module is the Compose realisation of the mapping written down in that
# package's ANDROID.md. It has no app dependencies, on purpose: an app
# depends on the design system, never the other way round.
#
# Gazelle has no Kotlin/Android extension configured in this repo, so this
# file is hand-authored like //packages/design-system/web's.
# gazelle:ignore

load("@rules_kotlin//kotlin:android.bzl", "kt_android_library")
load("@rules_kotlin//kotlin:core.bzl", "kt_compiler_plugin")
load("@rules_kotlin//kotlin:jvm.bzl", "kt_jvm_library", "kt_jvm_test")
load("@rules_rust//rust:defs.bzl", "rust_test")
load("//tools/doctor:defs.bzl", "doctor")
load("//tools/pipeline:defs.bzl", "pipeline_unit")

package(default_visibility = ["//visibility:public"])

exports_files([
    "BUILD",
    "src/main/kotlin/dev/vitruvian/design/VitruvianTokens.kt",
])

filegroup(
    name = "kotlin_sources",
    srcs = glob(["src/main/kotlin/**/*.kt"]),
)

# The overlay rules -- where a long option list opens, what a tap on it does,
# how much padding keeps an overlay clear of the bars and keyboard, and when a
# banner moves its actions under its text -- are plain Kotlin with no Compose
# in them. They are their own JVM library, which
# :lib depends on rather than compiling a second copy, and a plain JUnit test
# pins them: no device, no emulator.
OVERLAY_RULES = [
    "src/main/kotlin/dev/vitruvian/design/A11y.kt",
    "src/main/kotlin/dev/vitruvian/design/BannerLayout.kt",
    "src/main/kotlin/dev/vitruvian/design/OptionList.kt",
    "src/main/kotlin/dev/vitruvian/design/SafeArea.kt",
]

# The Compose compiler plugin.
#
# Since Kotlin 2.0 the Compose compiler ships with the Kotlin release rather
# than as a separate androidx artifact, but its plugin id is unchanged. Every
# target that compiles @Composable code needs it - both this module and the
# app - so it lives here and is public.
kt_compiler_plugin(
    name = "compose_compiler",
    id = "androidx.compose.compiler.plugins.kotlin",
    target_embedded_compiler = True,
    visibility = ["//visibility:public"],
    deps = ["@maven//:org_jetbrains_kotlin_kotlin_compose_compiler_plugin_embeddable"],
)

# The Vitruvian Compose library: tokens, primitives and the mobile shell.
#
# An Android library rather than a plain JVM one because the module ships
# resources: res/font carries JetBrains Mono and IBM Plex Sans, and the
# generated R class is what Theme.kt resolves the families through.
kt_android_library(
    name = "lib",
    srcs = glob(
        ["src/main/kotlin/**/*.kt"],
        exclude = OVERLAY_RULES + [
            "src/main/kotlin/dev/vitruvian/design/a2ui/**/*.kt",
        ],
    ),
    custom_package = "dev.vitruvian.design",
    manifest = "src/main/AndroidManifest.xml",
    plugins = [":compose_compiler"],
    resource_files = glob(["src/main/res/**"]),
    exports = [":overlay_rules"],
    deps = [
        ":overlay_rules",
        "@maven//:androidx_annotation_annotation",
        "@maven//:androidx_compose_animation_animation",
        "@maven//:androidx_compose_animation_animation_core",
        "@maven//:androidx_compose_foundation_foundation",
        "@maven//:androidx_compose_foundation_foundation_layout",
        "@maven//:androidx_compose_runtime_runtime",
        "@maven//:androidx_compose_ui_ui",
        "@maven//:androidx_compose_ui_ui_graphics",
        "@maven//:androidx_compose_ui_ui_text",
        "@maven//:androidx_compose_ui_ui_unit",
        "@maven//:org_jetbrains_kotlinx_kotlinx_coroutines_android",
    ],
)

kt_jvm_library(
    name = "overlay_rules",
    srcs = OVERLAY_RULES,
)

kt_jvm_library(
    name = "a2ui_spec",
    srcs = ["src/main/kotlin/dev/vitruvian/design/a2ui/VitruvianCatalogSpec.kt"],
)

kt_android_library(
    name = "a2ui_catalog",
    srcs = ["src/main/kotlin/dev/vitruvian/design/a2ui/VitruvianA2uiCatalog.kt"],
    custom_package = "dev.vitruvian.design.a2ui",
    manifest = "src/main/AndroidManifest.xml",
    plugins = [":compose_compiler"],
    exports = [
        ":a2ui_spec",
        ":lib",
    ],
    deps = [
        ":a2ui_spec",
        ":lib",
        "@maven//:androidx_a2ui_a2ui_engine",
        "@maven//:androidx_a2ui_a2ui_model",
        "@maven//:androidx_a2ui_compose_compose_runtime",
        "@maven//:androidx_a2ui_compose_compose_ui",
        "@maven//:androidx_compose_foundation_foundation",
        "@maven//:androidx_compose_foundation_foundation_layout",
        "@maven//:androidx_compose_runtime_runtime",
        "@maven//:androidx_compose_ui_ui",
        "@maven//:androidx_compose_ui_ui_unit",
        "@maven//:org_jetbrains_kotlinx_kotlinx_coroutines_android",
    ],
)

kt_jvm_test(
    name = "a2ui_catalog_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/design/a2ui/VitruvianA2uiCatalogTest.kt"],
    data = ["//packages/design-system/web:src/a2ui/catalog.json"],
    test_class = "dev.vitruvian.design.a2ui.VitruvianA2uiCatalogTest",
    deps = [
        ":a2ui_spec",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "a11y_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/design/A11yTest.kt"],
    data = [":kotlin_sources"],
    test_class = "dev.vitruvian.design.A11yTest",
    deps = [
        ":lib",
        ":overlay_rules",
        "@maven//:androidx_compose_ui_ui_graphics",
        "@maven//:androidx_compose_ui_ui_unit",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "banner_layout_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/design/BannerLayoutTest.kt"],
    test_class = "dev.vitruvian.design.BannerLayoutTest",
    deps = [
        ":overlay_rules",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "option_list_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/design/OptionListTest.kt"],
    test_class = "dev.vitruvian.design.OptionListTest",
    deps = [
        ":overlay_rules",
        "@maven//:junit_junit",
    ],
)

kt_jvm_test(
    name = "safe_area_test",
    size = "small",
    srcs = ["src/test/kotlin/dev/vitruvian/design/SafeAreaTest.kt"],
    test_class = "dev.vitruvian.design.SafeAreaTest",
    deps = [
        ":overlay_rules",
        "@maven//:junit_junit",
    ],
)

# The tokens are generated, never hand-edited (ANDROID.md). This test is the
# gate that says so: it regenerates VitruvianTokens.kt from tokens.json and
# fails if the checked-in file differs, so web and Android cannot drift
# without CI noticing.
rust_test(
    name = "tokens_are_current",
    size = "small",
    srcs = ["//packages/design-system/android/tools:src/tokens_are_current.rs"],
    data = [
        "src/main/kotlin/dev/vitruvian/design/VitruvianTokens.kt",
        "//packages/design-system/android/tools:gen_tokens",
        "//packages/design-system/android/tools:kt_license_header.txt",
        "//packages/design-system/web:src/tokens.json",
        "//tools/format:ktfmt",
    ],
    edition = "2021",
    env = {
        "GENERATOR": "$(rlocationpath //packages/design-system/android/tools:gen_tokens)",
        "KTFMT": "$(rlocationpath //tools/format:ktfmt)",
        "TOKENS": "$(rlocationpath //packages/design-system/web:src/tokens.json)",
        "HEADER": "$(rlocationpath //packages/design-system/android/tools:kt_license_header.txt)",
        "CHECKED_IN": "$(rlocationpath src/main/kotlin/dev/vitruvian/design/VitruvianTokens.kt)",
    },
    rustc_flags = ["-Copt-level=3"],
    deps = ["//packages/design-system/android/tools:gen_tokens_lib"],
)

rust_test(
    name = "parity_test",
    size = "small",
    srcs = ["//packages/design-system/android/tools:src/parity_test.rs"],
    data = glob(["src/main/kotlin/**/*.kt"]) + [
        "//packages/design-system/web:src/Icons.tsx",
        "//packages/design-system/web:src/Illustrations.tsx",
    ],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
)

# Developer-environment check: `bazel run //packages/design-system/android:doctor`.
doctor(
    name = "doctor",
    label = "design-system-android (Vitruvian for Compose)",
    required = [
        "bazel",
        "git",
        "python3",
    ],
)

pipeline_unit(
    name = "design-system-android",
    persona = "frontend",
    runner = "ubuntu-26.04",
    test_targets = [
        ":a11y_test",
        ":a2ui_catalog",
        ":a2ui_catalog_test",
        ":banner_layout_test",
        ":lib",
        ":option_list_test",
        ":parity_test",
        ":safe_area_test",
        ":tokens_are_current",
        "//packages/design-system/android/tools:gen_tokens_lib_test",
    ],
    tier = "L1",
    timeout_minutes = 20,
)
