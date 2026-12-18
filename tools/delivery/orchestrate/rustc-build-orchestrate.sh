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
# Builds //tools/delivery/orchestrate with plain rustc, outside Bazel, so the
# delivery orchestrate job does not invoke Bazel (or extract @llvm_toolchain)
# just to compile the orchestrator binary:
#
#   1. vitruvian_gocompat (packages/gocompat/src/lib.rs)
#   2. orchestrate        (src/lib.rs), linked against vitruvian_gocompat
#   3. orchestrate        (src/main.rs), linked against both
#
# The result is <out_dir>/orchestrate. Extra arguments are rustc flags passed
# to every step (for example -O).
#
#   rustc-build-orchestrate.sh <out_dir> [rustc flags...]
#
# RUSTC names the compiler (default: rustc on PATH).
# :rustc_build_orchestrate_test runs this script with Bazel's rustc on every
# PR, so a change that breaks this build fails presubmit, not a delivery run.
set -euo pipefail

if [ "$#" -lt 1 ]; then
	echo "usage: rustc-build-orchestrate.sh <out_dir> [rustc flags...]" >&2
	exit 2
fi
out=$1
shift
rustc=${RUSTC:-rustc}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)

mkdir -p "$out"
out=$(cd "$out" && pwd)

"$rustc" --edition 2021 --crate-type lib --crate-name vitruvian_gocompat "$@" \
	"$root/packages/gocompat/src/lib.rs" -o "$out/libvitruvian_gocompat.rlib"
"$rustc" --edition 2021 --crate-type lib --crate-name vitruvian_pycompat "$@" \
	"$root/packages/pycompat/vitruvian-pycompat/src/lib.rs" -o "$out/libvitruvian_pycompat.rlib"
"$rustc" --edition 2021 --crate-type lib --crate-name orchestrate "$@" \
	"$here/src/lib.rs" -L "$out" \
	--extern vitruvian_gocompat="$out/libvitruvian_gocompat.rlib" \
	--extern vitruvian_pycompat="$out/libvitruvian_pycompat.rlib" \
	-o "$out/liborchestrate.rlib"
"$rustc" --edition 2021 "$@" "$here/src/main.rs" -L "$out" \
	--extern vitruvian_gocompat="$out/libvitruvian_gocompat.rlib" \
	--extern vitruvian_pycompat="$out/libvitruvian_pycompat.rlib" \
	--extern orchestrate="$out/liborchestrate.rlib" \
	-o "$out/orchestrate"

if [ ! -x "$out/orchestrate" ]; then
	echo "rustc-build-orchestrate.sh: rustc reported success but $out/orchestrate is not an executable file" >&2
	exit 1
fi
