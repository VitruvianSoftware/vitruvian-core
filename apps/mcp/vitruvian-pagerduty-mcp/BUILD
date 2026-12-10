"""vitruvian-pagerduty-mcp: pdctl, a CLI, stdio MCP server and dashboard around PagerDuty's official remote MCP server."""

# Hand-written: gazelle has no Rust extension here, and the plugin manifests
# are data, not code.
# gazelle:ignore
# gazelle:exclude plugin
# gazelle:exclude rust_src

load("@aspect_rules_js//js:defs.bzl", "js_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//apps/mcp/vitruvian-pagerduty-mcp:__subpackages__"])

exports_files([
    ".release-please-manifest.json",
    "Cargo.lock",
    "Cargo.toml",
    "release-please-config.json",
])

# The crates come from apps/mcp/vitruvian-pagerduty-mcp/Cargo.toml through the
# @vitruvian_pagerduty_mcp_crates hub (MODULE.bazel), so `cargo install` in a
# standalone mirror and Bazel here build the same dependency set.
_CRATES = [
    "@vitruvian_pagerduty_mcp_crates//:base64",
    "@vitruvian_pagerduty_mcp_crates//:getrandom",
    "@vitruvian_pagerduty_mcp_crates//:regex",
    "@vitruvian_pagerduty_mcp_crates//:rustls",
    "@vitruvian_pagerduty_mcp_crates//:serde",
    "@vitruvian_pagerduty_mcp_crates//:serde_json",
    "@vitruvian_pagerduty_mcp_crates//:sha2",
    "@vitruvian_pagerduty_mcp_crates//:ureq",
    "@vitruvian_pagerduty_mcp_crates//:webpki-roots",
]

# The plugin manifests, skills and the sidecar panel, for anything that
# packages or validates them. pdctl embeds them with include_str! (the
# dashboard UI and `pdctl install`).
filegroup(
    name = "plugin",
    srcs = glob(
        ["plugin/**"],
        exclude_directories = 1,
    ),
)

# The sidecar panel sources for //apps/mcp/vitruvian-pagerduty-mcp/sidecar_tests
# (rules_js does not copy sources across packages).
js_library(
    name = "sidecar_panel",
    srcs = glob([
        "plugin/sidecars/panel/**/*.mjs",
        "plugin/sidecars/panel/*.js",
        "plugin/sidecars/panel/*.html",
        "plugin/sidecars/panel/*.css",
    ]),
    visibility = ["//apps/mcp/vitruvian-pagerduty-mcp/sidecar_tests:__pkg__"],
)

rust_library(
    name = "vitruvian_pagerduty_mcp_lib",
    srcs = glob(
        ["rust_src/*.rs"],
        exclude = ["rust_src/main.rs"],
    ),
    compile_data = [":plugin"],
    crate_name = "vitruvian_pagerduty_mcp_rs_lib",
    crate_root = "rust_src/lib.rs",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    version = "0.1.6",  # x-release-please-version
    deps = _CRATES,
)

# `bazel run //apps/mcp/vitruvian-pagerduty-mcp:pdctl -- doctor`
rust_binary(
    name = "pdctl",
    srcs = ["rust_src/main.rs"],
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    version = "0.1.6",  # x-release-please-version
    deps = [":vitruvian_pagerduty_mcp_lib"],
)

# Unit tests plus integration tests against an in-process mock Streamable
# HTTP MCP server on loopback.
rust_test(
    name = "vitruvian_pagerduty_mcp_test",
    size = "small",
    # Read with include_str! by the release-metadata tests in lib.rs.
    compile_data = [
        ".claude-plugin/marketplace.json",
        "Cargo.toml",
        ":plugin",
    ],
    crate = ":vitruvian_pagerduty_mcp_lib",
    edition = "2021",
    rustc_flags = ["-Copt-level=3"],
    version = "0.1.6",  # x-release-please-version
)
