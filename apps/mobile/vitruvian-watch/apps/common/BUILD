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

# gazelle:ignore

load("@rules_java//java:java_import.bzl", "java_import")
load("@rules_kotlin//kotlin:android.bzl", "kt_android_library")
load("@rules_kotlin//kotlin:jvm.bzl", "kt_jvm_test")

package(default_visibility = ["//apps/mobile/vitruvian-watch:__subpackages__"])

kt_android_library(
    name = "common",
    srcs = glob(["src/main/kotlin/**/*.kt"]),
    custom_package = "com.vitruviansoftware.watch.common",
    manifest = "src/main/AndroidManifest.xml",
    deps = [
        "//packages/android-crash-privacy",
        "//packages/design-system/android:a2ui_spec",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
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
    name = "common_test",
    size = "small",
    srcs = ["src/test/kotlin/com/vitruviansoftware/watch/common/WatchCommonTest.kt"],
    data = [
        "src/main/AndroidManifest.xml",
        "//apps/mobile/vitruvian-watch/apps/code:src/main/AndroidManifest.xml",
        "//apps/mobile/vitruvian-watch/apps/home-control:src/main/AndroidManifest.xml",
        "//apps/mobile/vitruvian-watch/apps/remote:src/main/AndroidManifest.xml",
        "//apps/mobile/vitruvian-watch/apps/vitruvian-pulse:src/main/AndroidManifest.xml",
    ],
    test_class = "com.vitruviansoftware.watch.common.WatchCommonTest",
    deps = [
        ":android_sdk_stub_jar",
        ":common",
        "//packages/android-crash-privacy",
        "//packages/design-system/android:a2ui_spec",
        "@maven//:io_sentry_sentry",
        "@maven//:io_sentry_sentry_android_core",
        "@maven//:junit_junit",
    ],
)
