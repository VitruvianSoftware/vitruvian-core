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

# //tools/skill-docs-check: checks that the relative links and package paths in
# an app's agent docs and skills exist. An app's `agent_docs_test` runs it.
#
# Its own package, not part of //tools/conformance: Vitruvian Code's test uses
# it, so whatever package holds it is in the Mac job's path filter
# (//tools/ci:macos_paths), and every conformance change started a Mac runner.
load("@rules_shell//shell:sh_test.bzl", "sh_test")

exports_files(
    ["skill_docs_check.sh"],
    visibility = ["//visibility:public"],
)

sh_test(
    name = "skill_docs_check_test",
    size = "small",
    srcs = ["skill_docs_check_test.sh"],
    data = ["skill_docs_check.sh"],
)
