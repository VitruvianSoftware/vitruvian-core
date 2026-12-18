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

# Builds an upstream tracker with plain rustc and runs it: no Bazel.
#
#   bash packages/upstream-track/run-target.sh <//pkg:target> [-- <args...>]
#
# It does what `bazel run <//pkg:target> -- <args...>` does, for the daily
# upstream watch (.github/workflows/_upstream-watch.yaml), which then needs no
# Bazel setup. Every setting still comes from the BUILD file:
#
#   - A package with its own tracker (<pkg>/upstream/src/{lib,main}.rs, as
#     gods-eye-view and vitruvian-atrium have) builds that, under the
#     rust_library crate_name its BUILD file gives the library.
#   - Any other target is an `upstream_tracking(...)` call: the shared tracker
#     (packages/upstream-track/src) runs with `--from-build <target>`, which
#     reads the call's settings from <pkg>/BUILD.
#
# Run it from the repository checkout: the trackers find the repo root with
# `git rev-parse --show-toplevel` (or --root). Build output goes to stderr, so
# stdout is only the tracker's. RUSTC picks the compiler (default `rustc`).
set -euo pipefail

usage() {
	echo "usage: bash packages/upstream-track/run-target.sh <//pkg:target> [-- <args...>]" >&2
	exit 2
}

[ "$#" -ge 1 ] || usage
target=$1
shift
if [ "$#" -gt 0 ]; then
	[ "$1" = -- ] || usage
	shift
fi
case "$target" in
//*:* | //*) ;;
*)
	echo "run-target.sh: $target: want an absolute label such as //pkg:track_upstream" >&2
	exit 2
	;;
esac
rest=${target#//}
pkg=${rest%%:*}
name=track_upstream
[ "$rest" = "$pkg" ] || name=${rest#*:}

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=$(cd "$here/../.." && pwd)
build=$repo/packages/pycompat/vitruvian-pycompat/rustc-build.sh
tmp=${RUNNER_TEMP:-/tmp}
export RUSTC_BUILD_CACHE_DIR="${RUSTC_BUILD_CACHE_DIR:-$tmp/upstream-watch-rlib-cache}"
slug=$(printf '%s' "$pkg-$name" | tr '/:' '--')
out=$tmp/upstream-watch-build/$slug
pkg_dir=$repo/$pkg

# attr_of <BUILD> <rule> <needle> <attr>: the string value of <attr> in the
# first top-level <rule>(...) call whose text contains <needle>.
attr_of() {
	awk -v rule="$2(" -v needle="$3" -v attr="$4" '
		index($0, rule) == 1 { inblk = 1; blk = ""; next }
		inblk && /^\)/ {
			inblk = 0
			if (index(blk, needle) && match(blk, "\n[ \t]*" attr " = \"[^\"]*\"")) {
				v = substr(blk, RSTART, RLENGTH)
				sub(/^[^"]*"/, "", v)
				sub(/"$/, "", v)
				print v
				exit
			}
			next
		}
		inblk { blk = blk "\n" $0 }
	' "$1"
}

if [ -f "$pkg_dir/upstream/src/lib.rs" ] && [ -f "$pkg_dir/upstream/src/main.rs" ]; then
	build_file=
	for f in BUILD BUILD.bazel; do
		if [ -f "$pkg_dir/$f" ]; then
			build_file=$pkg_dir/$f
			break
		fi
	done
	[ -n "$build_file" ] || {
		echo "run-target.sh: $pkg has no BUILD or BUILD.bazel" >&2
		exit 2
	}
	bin_name=$(attr_of "$build_file" rust_binary upstream/src/main.rs name)
	crate=$(attr_of "$build_file" rust_library upstream/src/lib.rs crate_name)
	if [ "$bin_name" != "$name" ] || [ -z "$crate" ]; then
		echo "run-target.sh: $build_file: want a rust_binary \"$name\" on upstream/src/main.rs" \
			"(found \"$bin_name\") and a rust_library with a crate_name on upstream/src/lib.rs" \
			"(found \"$crate\")" >&2
		exit 2
	fi
	bash "$build" "$out" "$crate" "$pkg_dir/upstream/src/lib.rs" "$pkg_dir/upstream/src/main.rs" -O >&2
	exec "$out/$crate" "$@"
fi

crate=vitruvian_upstream_track
bash "$build" "$out" "$crate" "$here/src/lib.rs" "$here/src/main.rs" -O >&2
exec "$out/$crate" --from-build "$target" "$@"
