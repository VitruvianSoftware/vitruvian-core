#!/usr/bin/env bash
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
#
# Delivery orchestrate jobs build //tools/delivery/orchestrate with plain rustc
# through rustc-build-orchestrate.sh. Runs that script as written with Bazel's
# rustc and checks the resulting binary answers -h and writes a valid manifest.
set -euo pipefail

: "${REAL_RUSTC:?}"
export RUSTC
RUSTC=$(cd "$(dirname "$REAL_RUSTC")" && pwd)/$(basename "$REAL_RUSTC")
out=${TEST_TMPDIR:-$(mktemp -d)}/orchestrate-bin

bash tools/delivery/orchestrate/rustc-build-orchestrate.sh "$out" -O

bin="$out/orchestrate"
test -x "$bin" || {
	echo "FAIL: $bin was not built" >&2
	exit 1
}

help=$("$bin" -h 2>&1) || true
case "$help" in
*"Usage of orchestrate:"*) ;;
*)
	echo "FAIL: orchestrate -h did not print its usage:" >&2
	echo "$help" >&2
	exit 1
	;;
esac

work=${TEST_TMPDIR:-$(mktemp -d)}/orchestrate-smoke
mkdir -p "$work"
fake_engine="$work/deploy-affected"
printf '#!/bin/sh\nexit 0\n' >"$fake_engine"
chmod +x "$fake_engine"
fake_bazel="$work/bazel"
printf '#!/bin/sh\ncase "$1" in\n  query) exit 0 ;;\n  *) exit 1 ;;\nesac\n' >"$fake_bazel"
chmod +x "$fake_bazel"

(
	cd "$work"
	DEPLOY_AFFECTED_BIN="$fake_engine" BEFORE_REV="" BASE_REF="" \
		"$bin" --bazel "$fake_bazel" --out "$work/manifest.json"
)
grep -q '"computed_by": "fail-open"' "$work/manifest.json" || {
	echo "FAIL: smoke run did not write expected fail-open manifest:" >&2
	cat "$work/manifest.json" >&2
	exit 1
}

echo "PASS orchestrate builds with plain rustc (rustc-build-orchestrate.sh) and runs"
