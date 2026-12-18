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

"""Expose a rust_library's source files from CrateInfo.srcs for plain-rustc sh_tests."""

load("@rules_rust//rust:rust_common.bzl", "CrateInfo")

def _crate_srcs_impl(ctx):
    srcs = ctx.attr.dep[CrateInfo].srcs
    return [
        DefaultInfo(
            files = srcs,
            runfiles = ctx.runfiles(transitive_files = srcs),
        ),
    ]

crate_srcs = rule(
    implementation = _crate_srcs_impl,
    attrs = {
        "dep": attr.label(providers = [CrateInfo], mandatory = True),
    },
)
