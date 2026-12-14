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

"""JSON-RPC 2.0 and MCP server plumbing shared by the Vitruvian MCP servers.

Standard library only and no JSON type in its API, so one build links into
every server whatever crate hub (or JSON parser) it uses.
"""

load("@build_bazel_rules_swift//swift:swift_library.bzl", "swift_library")
load("@rules_rust//rust:defs.bzl", "rust_clippy", "rust_library", "rust_test")
load("//tools/apple:defs.bzl", "APPLE_TOOLCHAIN_ONLY")
load("//tools/swift-linux:defs.bzl", "SWIFT_LINUX_ONLY", "swift_linux_module")

# gazelle:ignore

rust_library(
    name = "vitruvian_mcp_server",
    srcs = [
        "src/lib.rs",
        "src/stdio.rs",
    ],
    crate_name = "vitruvian_mcp_server",
    crate_root = "src/lib.rs",
    edition = "2021",
    visibility = ["//visibility:public"],
)

rust_test(
    name = "vitruvian_mcp_server_test",
    size = "small",
    crate = ":vitruvian_mcp_server",
    edition = "2021",
)

# Clippy over the code and its tests; a lint error fails the build.
rust_clippy(
    name = "vitruvian_mcp_server_clippy",
    testonly = True,
    deps = [
        ":vitruvian_mcp_server",
        ":vitruvian_mcp_server_test",
    ],
)

test_suite(
    name = "unit_tests",
    tests = [":vitruvian_mcp_server_test"],
)

# The same protocol plumbing for Swift MCP servers (MCPToolServer): initialize,
# ping, tools/list, tools/call and replies over newline-delimited stdio.
swift_library(
    name = "MCPServerKit",
    srcs = glob(["Sources/MCPServerKit/*.swift"]),
    module_name = "MCPServerKit",
    tags = ["manual"],
    target_compatible_with = APPLE_TOOLCHAIN_ONLY,
    visibility = ["//visibility:public"],
)

# The same module compiled with Linux's Swift, which catches its compile errors
# where the swift_library above is skipped (//tools/swift-linux).
swift_linux_module(
    name = "MCPServerKit_linux",
    srcs = glob(["Sources/MCPServerKit/*.swift"]),
    module_name = "MCPServerKit",
    swift_version = "5",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    visibility = ["//visibility:public"],
)
