# License header enforcement via addlicense.
#
# Usage:
#   bazel run //tools/license:add    — add/fix missing MIT headers
#   bazel run //tools/license:check  — verify all headers present (non-zero if missing)
#   bazel run //tools/license:verify — verify present headers are complete MIT + VitruvianSoftware
#
# All three are `bazel run` targets (not `bazel test`): they must run in the live
# source tree, which a `bazel test` sandbox does not have. A generated launcher
# cd's to $BUILD_WORKSPACE_DIRECTORY before invoking addlicense so it scans the
# real workspace. addlicense is hermetic via multitool (@multitool//tools/addlicense,
# v1.2.0, pinned in tools/tools.lock.json).
#
# The ignore set lives in ignore-globs.txt (one glob per line, `#` comments),
# which the launcher reads from runfiles at run time. CI's license-check job
# (.github/workflows/ci.yaml) sets up no Bazel: it installs the same pinned
# addlicense with ./.github/actions/install-pinned-tool and passes the same
# file's globs with the same flags (-c VitruvianSoftware -l mit -check), so
# `:check` and the CI gate agree.
#
# Hand-written: gazelle would generate targets for the parity test.
# gazelle:ignore

load("@bazel_skylib//:bzl_library.bzl", "bzl_library")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")
load("//tools/license:defs.bzl", "addlicense_run_target")

_LICENSE_FLAG = "mit"

_COPYRIGHT = "VitruvianSoftware"

# bazel run //tools/license:add — write/fix missing MIT headers.
addlicense_run_target(
    name = "add",
    check_mode = False,
    copyright = _COPYRIGHT,
    ignore_file = "ignore-globs.txt",
    license_flag = _LICENSE_FLAG,
    visibility = ["//visibility:public"],
)

# bazel run //tools/license:check — exit non-zero if any headers are missing.
addlicense_run_target(
    name = "check",
    check_mode = True,
    copyright = _COPYRIGHT,
    ignore_file = "ignore-globs.txt",
    license_flag = _LICENSE_FLAG,
    visibility = ["//visibility:public"],
)

exports_files(["ignore-globs.txt"])

# bazel run //tools/license:verify — CONTENT gate (issue #457). addlicense -check
# (:check above) is presence-only; this makes the invariant real:
#   1. every first-party app's LICENSE is MIT and names VitruvianSoftware;
#   2. every tracked file of the types in lib.rs PATHSPECS (those addlicense
#      writes headers into and this repo uses) that carries a header carries
#      a COMPLETE one: the full MIT text, every sentence present and in order
#      after the `Copyright (c) <year> VitruvianSoftware` line (comment style
#      and line wrapping ignored), or the short form, that line plus
#      `SPDX-License-Identifier: MIT` just before or after it. A cut-short
#      header fails and names the first missing words. The header's comment
#      block must not name another licence too. Header-less files are left
#      to :check.
#
# The library's unit tests are the gate's tests; CI's license-check job also
# builds and runs them with plain rustc (see rust_sources below).
rust_library(
    name = "license_verify_lib",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/main.rs"],
    ),
    crate_name = "license_verify",
    crate_root = "src/lib.rs",
    edition = "2021",
)

rust_binary(
    name = "verify",
    srcs = ["src/main.rs"],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [":license_verify_lib"],
)

rust_test(
    name = "license_verify_lib_test",
    size = "small",
    crate = ":license_verify_lib",
    edition = "2021",
)

test_suite(
    name = "verify_test",
    tests = [":license_verify_lib_test"],
)

# Sources of the verifier, for the plain-rustc build that CI's license-check
# job runs (packages/pycompat/vitruvian-pycompat:rustc_build_test covers it).
filegroup(
    name = "rust_sources",
    srcs = glob(["src/**/*.rs"]),
    visibility = ["//packages/pycompat/vitruvian-pycompat:__pkg__"],
)

bzl_library(
    name = "defs",
    srcs = ["defs.bzl"],
    visibility = ["//visibility:public"],
)
