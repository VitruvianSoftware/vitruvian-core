#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# Builds a standard-library-only Rust tool with plain rustc, outside Bazel,
# the way the scheduled workflows and package-desktop run these tools:
# <lib.rs> as crate <crate>, then <main.rs> linked against it, to
# <out_dir>/<crate>. When the tool's sources use vitruvian-pycompat,
# vitruvian-jq or vitruvian-gocompat, those crates are built first and linked
# in. Every out-of-Bazel build of such a tool goes through here, so
# :rustc_build_test proves on each PR what they run.
#
#   rustc-build.sh <out_dir> <crate> <lib.rs> <main.rs> [rustc flags for the lib...]
#   rustc-build.sh --test <out_dir> <crate> <lib.rs> [rustc flags...]  # its unit tests, to <out_dir>/<crate>-test
#   rustc-build.sh --lib <out_dir> <crate> <lib.rs> [rustc flags...]   # rlib only, to <out_dir>/lib<crate>.rlib
#
# RUSTC names the compiler (default: rustc on PATH).
#
# RUSTC_BUILD_CACHE_DIR (optional) names a directory where
# libvitruvian_pycompat, libvitruvian_jq and libvitruvian_gocompat are compiled
# at most once and shared by every build that sets it, even concurrent ones;
# each build copies them into its <out_dir>. Unset or empty, they are compiled
# straight into <out_dir> as before. The cache is keyed on nothing: point it
# only at builds of one source tree with one rustc.
set -euo pipefail

mode=
case "${1:-}" in
--test | --lib)
	mode=$1
	shift
	if [ "$#" -lt 3 ]; then
		echo "usage: rustc-build.sh [--test|--lib] <out_dir> <crate> <lib.rs> [<main.rs>] [rustc flags...]" >&2
		exit 2
	fi
	set -- "$1" "$2" "$3" "-" "${@:4}"
	;;
esac
if [ "$#" -lt 4 ]; then
	echo "usage: rustc-build.sh [--test|--lib] <out_dir> <crate> <lib.rs> [<main.rs>] [rustc flags for the lib...]" >&2
	exit 2
fi
out=$1 crate=$2 lib=$3 main=$4
shift 4
rustc=${RUSTC:-rustc}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

mkdir -p "$out"
cache=${RUSTC_BUILD_CACHE_DIR:-}
if [ -n "$cache" ]; then
	mkdir -p "$cache"
	cache=$(cd "$cache" && pwd)
fi
repo_root=$(cd "$here/../../.." && pwd)
jq_dir="$repo_root/packages/jq"
gocompat_dir="$repo_root/packages/gocompat"

# Lock directories and temp files this run holds, removed however it exits.
held_locks=()
temps=()
cleanup() {
	local p
	for p in ${temps[@]+"${temps[@]}"}; do rm -f "$p"; done
	for p in ${held_locks[@]+"${held_locks[@]}"}; do rm -rf "$p"; done
}
trap cleanup EXIT
trap 'cleanup; trap - INT; kill -INT $$' INT
trap 'cleanup; trap - TERM; kill -TERM $$' TERM

# mkdir is atomic on every POSIX filesystem, and macOS has no flock(1). A lock
# whose holder died without cleaning up (kill -9) is taken over: the holder
# writes its pid into the directory, and a waiter that finds that pid gone
# renames the directory away (atomic, so only one waiter wins) and retries.
acquire() {
	local lock=$1 waited=0 pid
	until mkdir "$lock" 2>/dev/null; do
		pid=$(cat "$lock/pid" 2>/dev/null || true)
		if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
			mv "$lock" "$lock.stale.$$" 2>/dev/null && rm -rf "$lock.stale.$$"
			continue
		fi
		waited=$((waited + 1))
		if [ "$waited" -ge 6000 ]; then # 10 minutes of 0.1s waits
			echo "rustc-build.sh: timed out waiting for $lock (held by pid ${pid:-?})" >&2
			exit 1
		fi
		sleep 0.1
	done
	held_locks+=("$lock")
	echo $$ >"$lock/pid"
}
release() {
	rm -rf "$1"
	local keep=() p
	for p in ${held_locks[@]+"${held_locks[@]}"}; do
		[ "$p" = "$1" ] || keep+=("$p")
	done
	held_locks=(${keep[@]+"${keep[@]}"})
}

# Copies <src> to <dst> through a temp file in <dst>'s directory, so a reader
# never sees half a file and an existing <dst> is replaced cleanly.
install_file() {
	local src=$1 dst=$2 tmp
	tmp="$(dirname "$dst")/.$(basename "$dst").$$.tmp"
	temps+=("$tmp")
	cp -f "$src" "$tmp"
	mv -f "$tmp" "$dst"
}

# rlib <crate> <src> <dest_dir> [rustc args...]: compiles <src> as crate
# <crate> to <dest_dir>/lib<crate>.rlib. With a cache, the compile happens
# once, under the crate's lock, into a temp file renamed into the cache; the
# cached rlib is then copied to <dest_dir>.
rlib() {
	local crate=$1 src=$2 dest=$3
	shift 3
	if [ -z "$cache" ]; then
		"$rustc" --edition 2021 --crate-type lib --crate-name "$crate" \
			"$src" "$@" -o "$dest/lib$crate.rlib"
		return
	fi
	local cached="$cache/lib$crate.rlib"
	if [ ! -f "$cached" ]; then
		acquire "$cache/.lock.${crate#vitruvian_}"
		if [ ! -f "$cached" ]; then
			local tmp="$cache/.lib$crate.$$.tmp.rlib"
			temps+=("$tmp")
			"$rustc" --edition 2021 --crate-type lib --crate-name "$crate" \
				"$src" "$@" -o "$tmp"
			mv -f "$tmp" "$cached"
		fi
		release "$cache/.lock.${crate#vitruvian_}"
	fi
	install_file "$cached" "$dest/lib$crate.rlib"
}

# ensure_pycompat [--if-missing]: puts libvitruvian_pycompat.rlib in <out_dir>
# and sets pycompat_built. --if-missing keeps one already there; with a cache
# it is always refreshed from the cache, so it matches the libvitruvian_jq
# built against it.
pycompat_built=
ensure_pycompat() {
	if [ "${1:-}" = --if-missing ] && [ -f "$out/libvitruvian_pycompat.rlib" ]; then
		if [ -z "$cache" ] || [ -n "$pycompat_built" ]; then
			return
		fi
	fi
	rlib vitruvian_pycompat "$here/src/lib.rs" "$out"
	pycompat_built=1
}

# ensure_jq: puts libvitruvian_jq.rlib (and, when jq uses it,
# libvitruvian_pycompat.rlib) in <out_dir>.
ensure_jq() {
	local deps_dir=${cache:-$out} jq_externs=()
	if uses vitruvian_pycompat "$jq_dir/src"; then
		ensure_pycompat --if-missing
		jq_externs=(--extern "vitruvian_pycompat=$deps_dir/libvitruvian_pycompat.rlib")
	fi
	rlib vitruvian_jq "$jq_dir/src/lib.rs" "$out" \
		-L "$deps_dir" ${jq_externs[@]+"${jq_externs[@]}"}
}

# ensure_gocompat: puts libvitruvian_gocompat.rlib in <out_dir>. It is
# standard-library only, so it links nothing in itself.
ensure_gocompat() {
	rlib vitruvian_gocompat "$gocompat_dir/src/lib.rs" "$out"
}

# uses <crate> <dir>: whether any .rs under <dir> names <crate>.
# find -L: under Bazel the sources are symlinks, which grep -r skips.
uses() {
	[ -n "$(find -L "$2" -name '*.rs' -exec grep -l "$1" {} + 2>/dev/null || true)" ]
}

externs=()
if uses vitruvian_pycompat "$(dirname "$lib")"; then
	ensure_pycompat
	externs=(--extern "vitruvian_pycompat=$out/libvitruvian_pycompat.rlib")
fi
if uses vitruvian_jq "$(dirname "$lib")"; then
	had_pycompat_extern=${externs[0]+1}
	ensure_jq
	# As before: a pycompat built only for jq is also handed to the tool.
	if [ -z "$had_pycompat_extern" ] && [ -n "$pycompat_built" ]; then
		externs+=(--extern "vitruvian_pycompat=$out/libvitruvian_pycompat.rlib")
	fi
	externs+=(--extern "vitruvian_jq=$out/libvitruvian_jq.rlib")
fi
if uses vitruvian_gocompat "$(dirname "$lib")"; then
	ensure_gocompat
	externs+=(--extern "vitruvian_gocompat=$out/libvitruvian_gocompat.rlib")
fi
if [ "$mode" = --test ]; then
	"$rustc" --edition 2021 --test --crate-name "$crate" "$@" "$lib" \
		-L "$out" ${externs[@]+"${externs[@]}"} -o "$out/$crate-test"
	exit 0
fi
"$rustc" --edition 2021 --crate-type lib --crate-name "$crate" "$@" "$lib" \
	-L "$out" ${externs[@]+"${externs[@]}"} -o "$out/lib$crate.rlib"
if [ "$mode" = --lib ]; then
	exit 0
fi
"$rustc" --edition 2021 "$main" -L "$out" \
	--extern "$crate=$out/lib$crate.rlib" ${externs[@]+"${externs[@]}"} -o "$out/$crate"
