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

"""Release packaging and release checks shared by every Vitruvian Atrium extension.

Each extension keeps its own `:publish-tool`, `:publish_tool_lib`,
`:version_test` and `:minos_test` targets; their sources only describe the
extension and call into this crate.
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

rust_library(
    name = "atrium_extension_scripts",
    srcs = glob(["src/**/*.rs"]),
    crate_name = "atrium_extension_scripts",
    crate_root = "src/lib.rs",
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [
        "//catalog:catalog_lib",
        "//packages/pycompat/vitruvian-pycompat:vitruvian_pycompat",
    ],
)

rust_test(
    name = "atrium_extension_scripts_test",
    size = "small",
    crate = ":atrium_extension_scripts",
    edition = "2021",
)
