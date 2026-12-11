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

# The Rust half of the macOS permissions package: status checks for a helper
# process written in Rust, and the report it serves to the Swift app that shows
# it (the same JSON as HelperPermissionReport.swift). Standard library and FFI
# only, so any crate hub can link it. Hand-written: Gazelle has no Rust here.
#
# The macOS checks compile only on macOS; elsewhere every check reads unknown,
# so the crate and its tests also build and run on the Linux CI runners.

load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

rust_library(
    name = "macos_permissions",
    srcs = glob(["src/**/*.rs"]),
    crate_name = "macos_permissions",
    crate_root = "src/lib.rs",
    edition = "2021",
    visibility = ["//visibility:public"],
)

rust_test(
    name = "macos_permissions_test",
    size = "small",
    crate = ":macos_permissions",
    edition = "2021",
)
