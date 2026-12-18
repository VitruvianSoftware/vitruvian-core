#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# Builds //tools/preview:pr-comment with plain rustc, outside Bazel, for jobs
# that set up no Bazel (preview-teardown.yaml's reap job):
#
#   1. shell_compat   (tools/shell-compat/src/lib.rs)
#   2. preview        (src/lib.rs), through rustc-build.sh --lib, which also
#                     builds and links vitruvian_jq (and vitruvian_pycompat
#                     when jq uses it)
#   3. pr-comment     (src/bin/pr_comment.rs), linked against both
#
# The result is <out_dir>/pr-comment. Extra arguments are rustc flags passed
# to every step (for example -O).
#
#   rustc-build-pr-comment.sh <out_dir> [rustc flags...]
#
# RUSTC names the compiler (default: rustc on PATH). :rustc_build_pr_comment_test
# runs this script with Bazel's rustc on every PR, so a change that breaks
# this build fails presubmit, not the teardown.
set -euo pipefail

if [ "$#" -lt 1 ]; then
	echo "usage: rustc-build-pr-comment.sh <out_dir> [rustc flags...]" >&2
	exit 2
fi
out=$1
shift
rustc=${RUSTC:-rustc}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../.." && pwd)

mkdir -p "$out"
out=$(cd "$out" && pwd)

"$rustc" --edition 2021 --crate-type lib --crate-name shell_compat "$@" \
	"$root/tools/shell-compat/src/lib.rs" -o "$out/libshell_compat.rlib"
bash "$root/packages/pycompat/vitruvian-pycompat/rustc-build.sh" --lib "$out" preview \
	"$here/src/lib.rs" "$@" -L "$out" --extern shell_compat="$out/libshell_compat.rlib"
"$rustc" --edition 2021 "$@" "$here/src/bin/pr_comment.rs" -L "$out" \
	--extern shell_compat="$out/libshell_compat.rlib" \
	--extern preview="$out/libpreview.rlib" -o "$out/pr-comment"

if [ ! -x "$out/pr-comment" ]; then
	echo "rustc-build-pr-comment.sh: rustc reported success but $out/pr-comment is not an executable file" >&2
	exit 1
fi
