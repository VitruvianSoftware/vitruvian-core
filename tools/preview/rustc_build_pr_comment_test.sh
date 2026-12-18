#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# preview-teardown.yaml's reap job sets up no Bazel: it builds pr-comment with
# plain rustc through rustc-build-pr-comment.sh. That job only runs from main
# (and its pr-comment step only on the paused pull_request trigger), so without
# this a change that breaks the plain-rustc build (a new crate dependency, a
# moved file, a missing --extern) would surface in the teardown, not on the PR.
#
# Runs the script exactly as the workflow does, with Bazel's rustc, and checks
# the binary it leaves answers --help and renders a dry-run teardown comment.
set -euo pipefail

: "${REAL_RUSTC:?}"
export RUSTC
RUSTC=$(cd "$(dirname "$REAL_RUSTC")" && pwd)/$(basename "$REAL_RUSTC")
out=${TEST_TMPDIR:-$(mktemp -d)}/pr-comment-bin

bash tools/preview/rustc-build-pr-comment.sh "$out" -O

bin="$out/pr-comment"
test -x "$bin" || {
	echo "FAIL: $bin was not built" >&2
	exit 1
}

help=$("$bin" --help 2>&1) || true
case "$help" in
*"Usage: pr-comment"*) ;;
*)
	echo "FAIL: pr-comment --help did not print its usage:" >&2
	echo "$help" >&2
	exit 1
	;;
esac

body=$("$bin" --pr 1 --app vitruvian-tabs --status teardown --dry-run 2>&1)
case "$body" in
*"DRY RUN"*"vitruvian-tabs"*) ;;
*)
	echo "FAIL: pr-comment --dry-run did not render the teardown comment:" >&2
	echo "$body" >&2
	exit 1
	;;
esac

echo "PASS pr-comment builds with plain rustc (rustc-build-pr-comment.sh) and runs"
