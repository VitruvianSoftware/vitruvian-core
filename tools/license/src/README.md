# Src

## Overview
Component package providing implementation for `tools/license/src`: the
`bazel run //tools/license:verify` content gate.

`:verify` checks two things:

1. Every first-party app's `LICENSE` is MIT and names VitruvianSoftware.
2. Every tracked file of a type addlicense writes headers into (`PATHSPECS`)
   that carries a license header carries a complete one. Accepted forms:
   - the full MIT text after the `Copyright (c) <year> VitruvianSoftware`
     line, every sentence present and in order. Comment markers and line
     wrapping do not matter; missing or changed words do;
   - the short form: that line plus `SPDX-License-Identifier: MIT`.

   A cut-short header fails and names the first missing words, for example
   `license header is incomplete: missing 'SOFTWARE.'`. Files with no header
   are left to `:check` (addlicense). Vendored and third-party trees are
   listed in `EXEMPT_PREFIXES`.

## Interface
- `[lib.rs:APPS]`
- `[lib.rs:PATHSPECS]`
- `[lib.rs:MIT_TEXT]`
- `[lib.rs:is_exempt]`
- `[lib.rs:has_holder]`
- `[lib.rs:has_any_header]`
- `[lib.rs:has_mit_grant]`
- `[lib.rs:strip_comment]`
- `[lib.rs:check_header]`
- `[lib.rs:verify]`
- `[lib.rs:verify_in]`
- `[lib.rs:enter_workspace]`

## Invariants
- `lib.rs` is std-only: CI's license-check job builds it with plain `rustc`
  (`packages/pycompat/vitruvian-pycompat/rustc-build.sh`).
- `PATHSPECS` covers every file type the pinned addlicense has a comment style
  for, except gazelle's `BUILD`/`BUILD.bazel` (which addlicense is told to skip).
- Only the lines right after the holder line are the header, so MIT text
  further down a file (a string the code writes elsewhere) is not mistaken
  for it.

## Side Effects
- None

## Verification
- Run: `bazel test //tools/license/... //packages/pycompat/vitruvian-pycompat:rustc_build_test`
- Then: `bazel run //tools/license:verify`
