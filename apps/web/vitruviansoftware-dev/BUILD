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

# The vitruviansoftware.dev Jekyll site. Nothing here is built by Bazel: the
# site is exported to its standalone repo, whose jekyll.yml builds and deploys
# it (see README.md). This file only declares the inter-app boundary.
package(default_visibility = ["//apps/web/vitruviansoftware-dev:__subpackages__"])

# The Tools section. Its copies of the SDK's docs and samples are held to their
# sources by //tools/sync-site-tools:in_sync_test, which reads them here.
filegroup(
    name = "tools_pages",
    # allow_empty: so that the test can run, and say what is missing, before
    # the first copies are written.
    srcs = glob(
        ["tools/**"],
        allow_empty = True,
    ),
    visibility = ["//tools/sync-site-tools:__pkg__"],
)

# The catalog's data files and machine-readable feeds: written by
# //tools/sync-site-tools, whose drift test reads them.
exports_files(
    [
        ".claude-plugin/marketplace.json",
        "_data/extensions.yml",
        "_data/projects.yml",
        "_data/tools.yml",
        "ai/catalog.json",
    ],
    visibility = ["//tools/sync-site-tools:__pkg__"],
)

# What the Android app verifies with the catalogue key it is built with: the
# signed tool catalogue, and Vitruvian Remote's signed update feed, both
# written by catalog-publish. allow_empty: the feed's first signed copy is
# written after the change that adds it merges.
filegroup(
    name = "signed_feeds",
    srcs = [
        "tools/catalog/tools.json",
        "tools/catalog/tools.json.sig",
    ] + glob(
        ["updates/android/*"],
        allow_empty = True,
    ),
    visibility = ["//apps/mobile/vitruvian-remote:__pkg__"],
)

# The Vitruvian Userkit catalog as the site serves it (index.json, its
# signature and each item's code file), written by catalog-publish.
# //catalog/userkit:site_copy_test checks it. allow_empty: it is first written
# after the catalog itself merges.
filegroup(
    name = "userkit_catalog",
    srcs = glob(
        ["userkit/catalog/**"],
        allow_empty = True,
    ),
    visibility = ["//catalog/userkit:__pkg__"],
)

# The downloads catalog: //tools/sync-downloads keeps it current, and its test
# checks each entry it updates has the labels it writes.
exports_files(
    ["_data/downloads.yml"],
    visibility = [
        "//tools/sync-downloads:__pkg__",
        "//tools/sync-site-tools:__pkg__",
    ],
)

# The donate pages, shared card includes, and the links/amounts they read. The
# stripe stack's donations_pages_test.go checks they list the same apps as its
# donations.apps, so each app's donations reach its own Payment Link.
filegroup(
    name = "donate_pages",
    srcs = [
        "_data/donation_amounts.yml",
        "_data/donation_checkout.yml",
        "_data/donations.yml",
        "donate/thanks/index.html",
    ] + glob([
        "_includes/donate-*.html",
        "donate/*.html",
    ]),
    visibility = ["//infrastructure/pulumi/platform/stripe:__pkg__"],
)

# The mirror's Sponsor button. The stripe stack's donations_pages_test.go
# checks it opens a donate page that a Payment Link backs.
exports_files(
    [
        ".github/FUNDING.yml",
    ],
    visibility = ["//infrastructure/pulumi/platform/stripe:__pkg__"],
)
