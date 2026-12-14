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

# //packages/colab-gpu: Foundation-only Swift wrapper over Google's official
# `google-colab-cli` (`colab`) for batch GPU jobs and loopback SSH tunnels.
#
# Swift has no Gazelle extension here, so this file is hand-written.
# gazelle:ignore

load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-linux:defs.bzl", "SWIFT_LINUX_ONLY", "swift_linux_module")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

swift_library(
    name = "ColabGPU",
    srcs = glob(["Sources/ColabGPU/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "ColabGPU",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = ["//visibility:public"],
)

# The same module compiled with Linux's Swift, which catches its compile errors
# where the swift_library above is skipped (//tools/swift-linux).
swift_linux_module(
    name = "ColabGPU_linux",
    srcs = glob(["Sources/ColabGPU/**/*.swift"]),
    module_name = "ColabGPU",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    visibility = ["//visibility:public"],
)

swift_test(
    name = "ColabGPUTests",
    size = "small",
    srcs = glob(["Tests/ColabGPUTests/**/*.swift"]),
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":ColabGPU"],
)
