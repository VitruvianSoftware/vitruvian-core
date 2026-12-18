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

# //packages/upstream-track:run_target_test. Every tracker a
# .github/workflows/*-upstream-watch.yaml names is built the way the watch
# builds it (run-target.sh, plain rustc, no Bazel environment) and must run
# its --help and its offline check from the files in this test's data.
set -euo pipefail

# $(RUSTC) is an execroot path (.../external/<repo>/bin/rustc); in the
# runfiles tree that repo sits beside this one.
case "${RUSTC:?the sh_test must set RUSTC to \$(RUSTC)}" in
*external/*) rustc_rel=../${RUSTC##*external/} ;;
*) rustc_rel=$RUSTC ;;
esac
RUSTC=$(cd "$(dirname "$rustc_rel")" && pwd)/$(basename "$rustc_rel")
export RUSTC
export RUNNER_TEMP=${TEST_TMPDIR:-$(mktemp -d)}
unset BUILD_WORKSPACE_DIRECTORY
# The runfiles tree is no git checkout; keep git from finding one above it.
export GIT_CEILING_DIRECTORIES=$(dirname "$PWD")

run=packages/upstream-track/run-target.sh
failed=()
fail() {
	echo "FAIL $*" >&2
	failed+=("$1")
}

# expect <want-rc> <label> <args...>: runs the target; keeps its stderr in $err.
err=$RUNNER_TEMP/err
expect() {
	local want=$1 label=$2 rc=0
	shift 2
	bash "$run" "$label" -- "$@" >"$RUNNER_TEMP/out" 2>"$err" || rc=$?
	if [ "$rc" -ne "$want" ]; then
		fail "$label" "$*: exit $rc, want $want; stderr:"
		sed 's/^/    /' "$err" >&2
		return 1
	fi
}

targets=$(sed -n 's/^[[:space:]]*target:[[:space:]]*\(\/\/[^[:space:]]*\).*/\1/p' \
	.github/workflows/*-upstream-watch.yaml | sort -u)
count=$(printf '%s\n' "$targets" | grep -c . || true)
if [ "$count" -eq 0 ]; then
	echo "FAIL found no target: in any .github/workflows/*-upstream-watch.yaml" >&2
	exit 1
fi

for t in $targets; do
	pkg=${t#//}
	pkg=${pkg%%:*}
	if [ ! -f "$pkg/BUILD" ] && [ ! -f "$pkg/BUILD.bazel" ]; then
		fail "$t" "its BUILD file is not in this test's data: add the package's" \
			"<name>_build_config (or upstream_rust_sources) to run_target_test"
		continue
	fi
	# --help with no workspace at all: BUILD_WORKSPACE_DIRECTORY unset, then
	# set but empty. The shared tracker reads its BUILD file first, so it
	# needs the root; the package's own trackers answer before looking.
	root_args=(--root "$PWD")
	[ -f "$pkg/upstream/src/main.rs" ] && root_args=()
	expect 0 "$t" ${root_args[@]+"${root_args[@]}"} --help || continue
	grep -q '^Usage: track_upstream' "$err" || fail "$t" "--help printed no usage"
	BUILD_WORKSPACE_DIRECTORY= expect 0 "$t" ${root_args[@]+"${root_args[@]}"} -h || continue
	# The offline check reads the committed list the watch compares against.
	if [ -f "$pkg/upstream/ledger.tsv" ]; then
		expect 0 "$t" --root "$PWD" check-ledger || continue
	else
		expect 0 "$t" --root "$PWD" check-changes || continue
	fi
	echo "PASS $t builds with plain rustc and runs"
done

# A label that names no tracker fails by name, for both kinds.
for t in //apps/embedded/tinkerglass:no_such_tracker //apps/web/gods-eye-view:no_such_tracker; do
	if expect 2 "$t" --root "$PWD" --help; then
		grep -q 'no_such_tracker' "$err" || fail "$t" "the error does not name the target"
	fi
done

if [ "${#failed[@]}" -gt 0 ]; then
	echo "FAILED: ${failed[*]}" >&2
	exit 1
fi
echo "PASS all $count watched trackers"
