# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Go standard-library behaviour for Rust ports of Go tools.

No third-party crates, so any tool can link it whatever crate hub it uses.
"""

load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

rust_library(
    name = "vitruvian_gocompat",
    srcs = glob(["src/**/*.rs"]),
    crate_name = "vitruvian_gocompat",
    crate_root = "src/lib.rs",
    edition = "2021",
    visibility = ["//visibility:public"],
)

rust_test(
    name = "vitruvian_gocompat_test",
    size = "small",
    crate = ":vitruvian_gocompat",
)

# The sources, for //packages/pycompat/vitruvian-pycompat:rustc_build_test,
# which builds the Copybara tools that link this crate with plain rustc.
filegroup(
    name = "srcs",
    srcs = glob(["src/**/*.rs"]),
    visibility = ["//packages/pycompat/vitruvian-pycompat:__pkg__"],
)
