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

"""The Vitruvian Userkit catalog: styles and scripts anyone can install from
Userkit's Catalog tab, served signed from vitruviansoftware.dev/userkit/catalog/.
See README.md. Exported to VitruvianSoftware/catalog-userkit, where
contributions arrive and come back here as pull requests."""

load("@aspect_rules_js//js:defs.bzl", "js_binary", "js_test")
load("@rules_shell//shell:sh_binary.bzl", "sh_binary")

# Hand-written: the catalog's targets are not ones gazelle generates.
# gazelle:ignore
# gazelle:exclude items
# gazelle:exclude tests
# gazelle:exclude tools

ITEMS = glob(["items/**"])

TOOLS = [
    "tools/catalog.mjs",
    "tools/check.mjs",
    "tools/publish.mjs",
]

# Every rule an item must pass, that index.json matches the items, and the
# publish step. Plain Node: the same checks run in the mirror.
js_test(
    name = "catalog_test",
    size = "small",
    data = ITEMS + TOOLS + [
        "README.md",
        "index.json",
        "tests/harness.mjs",
    ],
    entry_point = "tests/catalog.test.mjs",
)

# The catalog's signed and hashed files are exempt from the formatter.
js_test(
    name = "gitattributes_test",
    size = "small",
    # .gitattributes belongs to the root package; read it in place.
    copy_data_to_bin = False,
    data = ["//:.gitattributes"],
    entry_point = "tests/gitattributes.test.mjs",
)

# Rewrites index.json, and the README's list of items, from the items:
#   bazel run //catalog/userkit:check -- --write
js_binary(
    name = "check",
    data = ITEMS + TOOLS + [
        "README.md",
        "index.json",
    ],
    entry_point = "tools/check.mjs",
)

# Writes what the website serves (index.json and each item's code file):
#   bazel run //catalog/userkit:publish -- --out apps/web/vitruviansoftware-dev/userkit/catalog
# catalog-publish runs it, then signs index.json with //catalog:sign.
js_binary(
    name = "publish",
    data = ITEMS + TOOLS + ["index.json"],
    entry_point = "tools/publish.mjs",
    visibility = ["//visibility:public"],
)

# Runs every item in headless Chrome against its fixture pages:
#   bazel run //catalog/userkit:items_e2e [-- <id> ...]
# Uses the repo's pinned Chrome for Testing (@playwright//:chromium) unless
# CHROME_BIN names another browser. userkit-catalog-e2e.yaml runs it in CI.
sh_binary(
    name = "items_e2e",
    srcs = ["tests/items_e2e.sh"],
    data = ITEMS + [
        "tests/harness.mjs",
        "tests/items.e2e.mjs",
        "tools/catalog.mjs",
        "//packages/cdp-client:src/cdp.mjs",
        "@playwright//:chromium",
    ],
    env = {
        "USERKIT_HERMETIC_CHROME": "$(rootpath @playwright//:chromium)/chrome-linux64/chrome",
    },
)

# The website's copy (written by catalog-publish) verifies with the catalog's
# public key and matches its index.
js_test(
    name = "site_copy_test",
    size = "small",
    # The site and the key belong to other packages; read them in place.
    copy_data_to_bin = False,
    data = [
        "//apps/web/vitruviansoftware-dev:userkit_catalog",
        "//catalog:public-key.txt",
    ],
    entry_point = "tests/site-copy.test.mjs",
)
