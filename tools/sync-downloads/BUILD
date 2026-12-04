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

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

rust_library(
    name = "sync_downloads_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    crate_name = "sync_downloads",
    crate_root = "src/lib.rs",
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [
        "//packages/pycompat/vitruvian-pycompat:vitruvian_pycompat",
    ],
)

rust_binary(
    name = "sync_downloads",
    srcs = ["src/main.rs"],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [":sync_downloads_lib"],
)

rust_test(
    name = "sync_downloads_lib_test",
    size = "small",
    # The live catalog: the test checks every entry the sync updates has the
    # labels it writes.
    compile_data = ["//apps/web/vitruviansoftware-dev:_data/downloads.yml"],
    crate = ":sync_downloads_lib",
)

test_suite(
    name = "sync_downloads_test",
    tests = [":sync_downloads_lib_test"],
)

# The sources, for //packages/pycompat/vitruvian-pycompat:rustc_build_test, which
# builds this tool with plain rustc the way its scheduled workflow does, and for
# //tools/desktop-package, whose driver does the same at run time.
filegroup(
    name = "rust_sources",
    srcs = glob(["src/**/*.rs"]),
    visibility = [
        "//packages/pycompat/vitruvian-pycompat:__pkg__",
        "//tools/desktop-package:__pkg__",
    ],
)
