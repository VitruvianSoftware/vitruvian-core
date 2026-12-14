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

# //packages/agent-telemetry: shared AI agent telemetry snapshot schema, atomic store,
# and live quota readers for Vitruvian Atrium and Vitruvian Hub. See README.md.
#
# Swift has no Gazelle extension here, so this file is hand-written.
# gazelle:ignore

load("@build_bazel_rules_apple//apple:macos.bzl", "macos_command_line_application")
load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-linux:defs.bzl", "SWIFT_LINUX_ONLY", "swift_linux_module")
load("//tools/swift-test-preferences:defs.bzl", "swift_test")

swift_library(
    name = "AgentTelemetry",
    srcs = glob(["Sources/AgentTelemetry/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "AgentTelemetry",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = ["//visibility:public"],
)

# The same module compiled with Linux's Swift, which catches its compile errors
# where the swift_library above is skipped (//tools/swift-linux).
swift_linux_module(
    name = "AgentTelemetry_linux",
    srcs = glob(["Sources/AgentTelemetry/**/*.swift"]),
    module_name = "AgentTelemetry",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    visibility = ["//visibility:public"],
)

swift_library(
    name = "AgentTelemetryCLI",
    srcs = glob(["Sources/AgentTelemetryCLI/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "AgentTelemetryCLI",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":AgentTelemetry"],
)

swift_library(
    name = "VitruvianTelemetryTool",
    srcs = glob(["Sources/vitruvian-telemetry/**/*.swift"]),
    features = ["swift.enable_v6"],
    module_name = "VitruvianTelemetryTool",
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [":AgentTelemetryCLI"],
)

macos_command_line_application(
    name = "vitruvian-telemetry",
    bundle_id = "com.vitruviansoftware.vitruvian-telemetry",
    minimum_os_version = "14.0",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = ["//visibility:public"],
    deps = [":VitruvianTelemetryTool"],
)

swift_test(
    name = "AgentTelemetryTests",
    size = "small",
    srcs = glob(["Tests/AgentTelemetryTests/**/*.swift"]),
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    deps = [
        ":AgentTelemetry",
        ":AgentTelemetryCLI",
    ],
)

# Presubmit runs this package's Mac tests in the batched mac-packages unit in
# packages/peripherals/BUILD, which shares one scarce Mac runner.
