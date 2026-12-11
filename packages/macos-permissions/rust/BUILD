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

load("@rules_rust//rust:defs.bzl", "rust_clippy", "rust_library", "rust_test")

# gazelle:ignore

# macos_permissions: what macOS's privacy settings (TCC) say about this
# process, read without a dialog, and the calls that ask. Used by vrelay;
# Remote's Mac agent is planned to use it too. On other platforms every call answers "unknown", so the
# consumers' Linux CI builds and tests it too. Its tests run in each
# consumer's unit (vrelay's `unit_tests` lists them), so it has no CI unit of
# its own.
package(default_visibility = [
    "//apps/mobile/vitruvian-remote:__subpackages__",
    "//apps/suites/vitruvian-relay:__subpackages__",
])

rust_library(
    name = "macos_permissions",
    srcs = [
        "src/lib.rs",
        "src/macos.rs",
        "src/tests.rs",
    ],
    crate_name = "macos_permissions",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = [
        "@crates//:libc",
        "@crates//:serde_json",
    ],
)

rust_test(
    name = "macos_permissions_test",
    size = "small",
    crate = ":macos_permissions",
)

# Clippy over the code and its tests; a lint error fails the unit.
rust_clippy(
    name = "macos_permissions_clippy",
    testonly = True,
    deps = [
        ":macos_permissions",
        ":macos_permissions_test",
    ],
)

test_suite(
    name = "unit_tests",
    tests = [":macos_permissions_test"],
)
