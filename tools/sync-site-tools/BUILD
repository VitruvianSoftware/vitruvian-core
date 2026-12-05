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

"""The Tools section of vitruviansoftware.dev, copied from packages/vitruvian-sdk.

    bazel run //tools/sync-site-tools:sync       writes the copies (Rust)
"""

# gazelle:ignore

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

SITE_FILES = [
    "//:.claude-plugin/marketplace.json",
    "//apps/antigravity/plugins/ext-marketplace:site_sources",
    "//apps/antigravity/plugins/gh-watch:site_sources",
    "//apps/antigravity/plugins/hookify:site_sources",
    "//apps/antigravity/plugins/live-context:site_sources",
    "//apps/antigravity/plugins/ralph-loop:site_sources",
    "//apps/antigravity/plugins/receipts-report:site_sources",
    "//apps/antigravity/plugins/savvy-fleet:site_sources",
    "//apps/claude-code/plugins/vitruvian-orchestrator:site_sources",
    "//apps/antigravity/plugins/security-guidance:site_sources",
    "//apps/antigravity/plugins/vitruvian-orchestrator:site_sources",
    "//apps/antigravity/plugins/worktree-band:site_sources",
    "//apps/web/vitruviansoftware-dev:.claude-plugin/marketplace.json",
    "//apps/web/vitruviansoftware-dev:_data/extensions.yml",
    "//apps/web/vitruviansoftware-dev:_data/tools.yml",
    "//apps/web/vitruviansoftware-dev:ai/catalog.json",
    "//catalog:catalog.schema.json",
    "//catalog:public-key.txt",
    "//catalog:tools.json",
]

SYNC_DATA = SITE_FILES + [
    # The Vitruvian Desktop Relay listing is held to its manifests (lib.rs).
    "//apps/suites/vitruvian-relay/connector:plugin_files",
    "//apps/suites/vitruvian-relay/connector:server.json",
    "//apps/web/vitruviansoftware-dev:_data/downloads.yml",
    "//apps/web/vitruviansoftware-dev:_data/projects.yml",
    "//apps/web/vitruviansoftware-dev:tools_pages",
    "//packages/vitruvian-sdk:release-please-config.json",
    "//packages/vitruvian-sdk:site_sources",
]

rust_library(
    name = "sync_site_tools_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    crate_name = "sync_site_tools",
    crate_root = "src/lib.rs",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
    deps = ["//packages/pycompat/vitruvian-pycompat:vitruvian_pycompat"],
)

rust_binary(
    name = "sync",
    srcs = ["src/main.rs"],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
    deps = [":sync_site_tools_lib"],
)

rust_test(
    name = "sync_site_tools_lib_test",
    size = "small",
    crate = ":sync_site_tools_lib",
    data = SYNC_DATA,
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    visibility = ["//visibility:public"],
)

test_suite(
    name = "in_sync_test",
    tests = [":sync_site_tools_lib_test"],
    visibility = ["//visibility:public"],
)

test_suite(
    name = "sync_test",
    tests = [":sync_site_tools_lib_test"],
)
