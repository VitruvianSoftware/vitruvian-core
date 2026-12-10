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

load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

# Test helpers for the macOS Swift apps (Vitruvian Code, Courier and Speaker).
# Package.swift lists the same targets for the apps' standalone mirrors
# (`swift build` / `swift test` there); a change here goes there too.
swift_library(
    name = "MacTestSupport",
    testonly = True,
    srcs = glob(["Sources/MacTestSupport/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "MacTestSupport",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = ["//visibility:public"],
)

# The sources, for the Vitruvian Code mirror's build test, which lays them out
# the way the mirror's export does (apps/desktop/vitruvian-code/macos:mirror_build_test).
filegroup(
    name = "mirror_files",
    testonly = True,
    srcs = ["Package.swift"] + glob([
        "Sources/**",
        "Tests/**",
    ]),
    visibility = ["//apps/desktop/vitruvian-code/macos:__pkg__"],
)

swift_test(
    name = "MacTestSupportTests",
    srcs = glob(["Tests/MacTestSupportTests/**/*.swift"]),
    features = ["swift.enable_v6"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":MacTestSupport"],
)
