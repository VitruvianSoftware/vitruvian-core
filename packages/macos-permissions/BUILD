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

# Swift 6 mode. Package.swift lists the same targets for the standalone mirrors
# that build with SwiftPM; a change here goes there too.
swift_library(
    name = "MacPermissions",
    srcs = glob(["Sources/MacPermissions/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "MacPermissions",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = ["//visibility:public"],
)

# The sources, for the mirror build tests of the apps that copy this folder
# beside themselves.
filegroup(
    name = "mirror_files",
    srcs = ["Package.swift"] + glob([
        "Sources/**",
        "Tests/**",
    ]),
    visibility = [
        "//apps/desktop/vitruvian-code/macos:__pkg__",
        "//apps/desktop/vitruvian-courier/app:__pkg__",
    ],
)

# Depends only on the package itself (no macos-test-support): the mirrors copy
# this folder beside the app, where a path to macos-test-support would not resolve.
swift_test(
    name = "MacPermissionsTests",
    srcs = glob(["Tests/MacPermissionsTests/**/*.swift"]),
    # SourceScanTests reads these to check that status code calls nothing that asks.
    data = [
        "Sources/MacPermissions/Sources/LocalStatusSource.swift",
        "Sources/MacPermissions/System/PermissionAsker.swift",
        "Sources/MacPermissions/System/PermissionChecks.swift",
    ],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":MacPermissions"],
)
