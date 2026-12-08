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

# gazelle:ignore

# Bundles the A2UI core into one ES module that Vitruvian Hub's Claude questions
# widget imports on the Cast display. The bundle is checked in under
# upstream/plugins/claude_questions/ so the tool folder (which copies upstream/**)
# ships it; //apps/extensions/atrium/vitruvian-hub:update_a2ui_bundle keeps that
# copy equal to this build, and its diff test fails when they drift.

load("@npm//:defs.bzl", "npm_link_all_packages")
load("@npm//apps/extensions/atrium/vitruvian-hub/a2ui:esbuild/package_json.bzl", esbuild = "bin")

npm_link_all_packages(name = "node_modules")

esbuild.esbuild(
    name = "bundle",
    srcs = [
        "package.json",
        "src/entry.js",
        ":node_modules",
    ],
    outs = ["built/a2ui-core.js"],
    args = [
        "src/entry.js",
        "--bundle",
        "--format=esm",
        "--platform=browser",
        "--target=es2020",
        "--minify",
        "--legal-comments=eof",
        # @a2ui/web_core 0.17.0 is written against zod 3, but the workspace's
        # "zod@3": "^4.6.7" override (zod 3 has no fix for GHSA-mrhx-c7xc-m3w5)
        # hands it zod 4, whose schemas its resolver cannot read: child
        # component ids stay plain strings. zod 4 still ships the zod 3 API at
        # "zod/v3"; this is the stopgap upstream proposes (a2ui-project/a2ui#4192,
        # bug #3812). Drop it once a web_core release supports zod 4.
        "--alias:zod=zod/v3",
        # Files that already import "zod/v3" keep it (the longer alias wins).
        "--alias:zod/v3=zod/v3",
        "--outfile=built/a2ui-core.js",
    ],
    chdir = package_name(),
    visibility = ["//apps/extensions/atrium/vitruvian-hub:__pkg__"],
)
