# Copyright (c) 2026 VitruvianSoftware
#
# SPDX-License-Identifier: MIT

"""vitruvian-dark-themes: Antigravity UI theme plugin with animated SVG
wallpapers and syntax palettes built on top of the #101010 / #007acc dark theme.
"""

load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_test")

# gazelle:ignore

package(default_visibility = ["//apps/antigravity/plugins/vitruvian-dark-themes:__subpackages__"])

filegroup(
    name = "theme_files",
    srcs = glob([
        "assets/*.svg",
        "themes/*.json",
    ]) + [
        ".release-please-manifest.json",
        "CHANGELOG.md",
        "plugin.json",
        "release-please-config.json",
    ],
)

rust_test(
    name = "themes_test",
    size = "small",
    srcs = ["themes_test.rs"],
    crate_root = "themes_test.rs",
    data = [":theme_files"],
    edition = "2021",
    rustc_env = {
        "PLUGIN_PKG": package_name(),
    },
    deps = [
        "@crates//:serde_json",
    ],
)

# Draws assets/*-v2.svg in place: bazel run :wallpapers_v2_gen
rust_binary(
    name = "wallpapers_v2_gen",
    srcs = [
        "inventions.rs",
        "wallpapers_v2_gen.rs",
    ],
    crate_root = "wallpapers_v2_gen.rs",
    edition = "2021",
)

rust_test(
    name = "wallpapers_v2_gen_test",
    size = "small",
    crate = ":wallpapers_v2_gen",
    edition = "2021",
)

filegroup(
    name = "site_sources",
    srcs = glob(
        [
            "plugin.json",
            "themes/*.json",
        ],
        allow_empty = True,
    ),
    visibility = [
        "//apps/antigravity/plugins/ext-marketplace:__pkg__",
        "//tools/sync-site-tools:__pkg__",
    ],
)

# Pure theme plugin (no hooks/ or sidecars/), exposed so //apps/antigravity
# NO_HOOK_CONFORMANCE can include this subpackage cleanly.
filegroup(
    name = "conformance_files",
    srcs = ["plugin.json"],
    visibility = ["//apps/antigravity:__pkg__"],
)
