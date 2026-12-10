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

"""Bazel wrapper for Google Colab CLI auth, SSH setup, session management, and verification.

  bazel run //tools/colab -- status
  bazel run //tools/colab -- login [--auth oauth2|adc]
  bazel run //tools/colab -- setup-ssh [--force] [--dry-run]
  bazel run //tools/colab -- usage [--auth oauth2|adc]
  bazel run //tools/colab -- sessions
  bazel run //tools/colab -- stop <session-name|--all>
  bazel run //tools/colab -- verify [--live] [--gpu T4|L4|A100|H100] [--audio <path>]
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

rust_library(
    name = "colab_lib",
    srcs = [
        "src/lib.rs",
        "src/tests.rs",
    ],
    crate_name = "colab",
    crate_root = "src/lib.rs",
    edition = "2021",
)

rust_binary(
    name = "colab",
    srcs = ["src/main.rs"],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [":colab_lib"],
)

rust_test(
    name = "colab_lib_test",
    size = "small",
    crate = ":colab_lib",
    edition = "2021",
)

rust_test(
    name = "colab_cli_test",
    size = "small",
    srcs = ["tests/colab.rs"],
    data = [":colab"],
    edition = "2021",
    env = {"COLAB_TOOL_BIN": "$(rootpath :colab)"},
)

test_suite(
    name = "colab_test",
    tests = [
        ":colab_cli_test",
        ":colab_lib_test",
    ],
)
