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

"""Install, upgrade and check developer command-line tools on this Mac.

  bazel run //tools/devtool -- list
  bazel run //tools/devtool -- status [codex]
  bazel run //tools/devtool -- install codex [--dry-run] [--force] [--version X] [--all-copies]
  bazel run //tools/devtool -- upgrade codex
  bazel run //tools/devtool -- upgrade --all

Only the tools in tools.json are accepted. Each runs through the package manager
that already owns it (an npm prefix, or Homebrew); nothing uses sudo.
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

exports_files(["tools.json"])

rust_library(
    name = "devtool_lib",
    srcs = [
        "src/lib.rs",
        "src/tests.rs",
    ],
    compile_data = ["tools.json"],
    crate_name = "devtool",
    crate_root = "src/lib.rs",
    edition = "2021",
    deps = ["@crates//:serde_json"],
)

rust_binary(
    name = "devtool",
    srcs = ["src/main.rs"],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [":devtool_lib"],
)

rust_test(
    name = "devtool_lib_test",
    size = "small",
    crate = ":devtool_lib",
    edition = "2021",
)

# The real binary against fake npm, brew and tool binaries on a scratch PATH and
# HOME. Nothing here touches the machine it runs on.
rust_test(
    name = "devtool_cli_test",
    size = "small",
    srcs = ["tests/devtool.rs"],
    data = [":devtool"],
    edition = "2021",
    env = {"DEVTOOL_BIN": "$(rootpath :devtool)"},
)

test_suite(
    name = "devtool_test",
    tests = [
        ":devtool_cli_test",
        ":devtool_lib_test",
    ],
)
