load("@bazel_skylib//:bzl_library.bzl", "bzl_library")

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

# The shims are files for the Swift compiler, not C++ to build: gazelle leaves them alone.
# gazelle:exclude shims

load(":defs.bzl", "SWIFT_LINUX_ONLY", "swift_linux_c_module", "swift_linux_module")

# Stand-ins for the Apple SDK modules the portable Swift imports. See README.md.

swift_linux_c_module(
    name = "SQLite3",
    hdrs = [
        "shims/SQLite3/module.modulemap",
        "shims/SQLite3/sqlite3_shim.h",
    ],
    include_dir = "shims/SQLite3",
    visibility = ["//visibility:public"],
)

swift_linux_module(
    name = "CryptoKit",
    srcs = ["shims/CryptoKit/CryptoKit.swift"],
    module_name = "CryptoKit",
    tags = ["manual"],
    target_compatible_with = SWIFT_LINUX_ONLY,
    visibility = ["//visibility:public"],
)

bzl_library(
    name = "defs",
    srcs = ["defs.bzl"],
    visibility = ["//visibility:public"],
)
