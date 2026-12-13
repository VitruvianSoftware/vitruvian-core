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

"""Vitruvian Userkit: Stylus (GPL-3.0) and Violentmonkey (MIT) in one Chrome extension.

Hand-written. The two upstream-*/ folders are verbatim upstream source, built with
their own toolchains by :build, so gazelle must not generate targets inside them.
"""

# gazelle:ignore
# gazelle:exclude upstream-stylus
# gazelle:exclude upstream-violentmonkey

load("@aspect_rules_js//js:defs.bzl", "js_binary", "js_test")
load("@rules_shell//shell:sh_binary.bzl", "sh_binary")
load("//packages/upstream-track:defs.bzl", "upstream_tracking")

HOST_FILES = glob(["host/**"])

js_test(
    name = "tenant_chrome_test",
    size = "small",
    data = ["host/tenant-chrome.js"],
    entry_point = "tests/tenant-chrome.test.mjs",
)

js_test(
    name = "catalog_core_test",
    size = "small",
    data = ["host/catalog-core.js"],
    entry_point = "tests/catalog-core.test.mjs",
)

# The key Userkit trusts is the one that signs the catalog.
js_test(
    name = "catalog_key_test",
    size = "small",
    # catalog/public-key.txt belongs to another package; read it in place.
    copy_data_to_bin = False,
    data = [
        "tenants.json",
        "//catalog:public-key.txt",
    ],
    entry_point = "tests/catalog-key.test.mjs",
)

js_test(
    name = "assemble_test",
    size = "small",
    data = HOST_FILES + [
        "tenants.json",
        "tools/assemble.mjs",
        "tools/design-system-lock.mjs",
    ],
    entry_point = "tests/assemble.test.mjs",
)

# Builds both upstreams at their vendored commits and assembles the extension:
#   bazel run //apps/extensions/chrome/vitruvian-userkit:build -- --out <dir>
# Not a build action: each upstream installs its own pinned dependencies with pnpm.
# The design-system files Userkit ships, pinned by sha256, so a change to them
# is also a change in this folder and goes out in a Userkit release
# (tools/design-system-lock.mjs explains why).
DESIGN_SYSTEM_LOCK_DATA = [
    "design-system.lock",
    "tools/assemble.mjs",
    "//packages/design-system/web:css_assets",
]

js_test(
    name = "design_system_lock_test",
    size = "small",
    args = ["--check"],
    # The design system's files belong to another package; read them in place.
    copy_data_to_bin = False,
    data = DESIGN_SYSTEM_LOCK_DATA,
    entry_point = "tools/design-system-lock.mjs",
)

# Rewrites design-system.lock in the source tree:
#   bazel run //apps/extensions/chrome/vitruvian-userkit:design_system_lock
js_binary(
    name = "design_system_lock",
    args = ["--write"],
    copy_data_to_bin = False,
    data = DESIGN_SYSTEM_LOCK_DATA,
    entry_point = "tools/design-system-lock.mjs",
)

sh_binary(
    name = "build",
    srcs = ["tools/build.sh"],
    data = HOST_FILES + [
        "tenants.json",
        "tools/assemble.mjs",
        "tools/notices.mjs",
        "//packages/design-system/web:css_assets",
    ],
)

# Loads an assembled extension into Chrome and checks both tenants end to end:
#   bazel run //apps/extensions/chrome/vitruvian-userkit:e2e -- <extension dir>
# Uses the repo's hermetic Chrome for Testing (@playwright//:chromium, pinned in
# MODULE.bazel) unless CHROME_BIN names another browser.
sh_binary(
    name = "e2e",
    srcs = ["tests/e2e.sh"],
    data = [
        "tests/cdp.mjs",
        "tests/e2e.mjs",
        "@playwright//:chromium",
    ],
    env = {
        "USERKIT_HERMETIC_CHROME": "$(rootpath @playwright//:chromium)/chrome-linux64/chrome",
    },
)

upstream_tracking(
    name = "track_stylus",
    changes = "local-changes-stylus.tsv",
    local_subdir = "upstream-stylus",
    test_name = "stylus_upstream_test",
    upstream_branch = "master",
    upstream_name = "Stylus",
    upstream_url = "https://github.com/openstyles/stylus",
    watch_hints = {
        "src/manifest": "Stylus manifest changed: run :build; tools/assemble.mjs fails on a manifest key it has no merge rule for.",
        "src/background/offscreen.js": "Stylus offscreen handling changed: check host/sw-host.js tenantOffscreen still covers it (tests/e2e.mjs).",
        "src/js/msg.js": "Stylus message format changed: check tenants.json `messages` still tells its messages from Violentmonkey's.",
    },
)

upstream_tracking(
    name = "track_violentmonkey",
    changes = "local-changes-violentmonkey.tsv",
    local_subdir = "upstream-violentmonkey",
    test_name = "violentmonkey_upstream_test",
    upstream_branch = "master",
    upstream_name = "Violentmonkey",
    upstream_url = "https://github.com/violentmonkey/violentmonkey",
    watch_hints = {
        "src/manifest.yml": "Violentmonkey manifest changed: run :build; tools/assemble.mjs fails on a manifest key it has no merge rule for.",
        "src/background/utils/offscreen.js": "Violentmonkey offscreen handling changed: check host/sw-host.js tenantOffscreen still covers it (tests/e2e.mjs).",
        "src/common/handlers.js": "Violentmonkey message format changed: check tenants.json `messages` still tells its messages from Stylus's.",
    },
)
