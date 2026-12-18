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

# cleanup-worktree.sh — fast, zero-Bazel cleanup for a harness-removed worktree.
# Stops any Bazel server for the worktree and removes its isolated output root
# under ~/.cache/bazel/worktrees/. Safe for Claude Code WorktreeRemove hooks
# (accepts either a path argument or JSON on stdin with worktree_path / path).
# Best-effort: always exits 0 so it never blocks harness teardown.

set -uo pipefail

if [ -z "${HOME:-}" ]; then
	exit 0
fi

wt_path=""
if [ $# -ge 1 ]; then
	wt_path="$1"
elif [ ! -t 0 ]; then
	payload="$(cat || true)"
	if [ -n "${payload}" ]; then
		if command -v jq >/dev/null 2>&1; then
			wt_path="$(printf '%s' "${payload}" | jq -r '.worktree_path // .path // empty' 2>/dev/null || true)"
		fi
		if [ -z "${wt_path}" ]; then
			wt_path="$(printf '%s' "${payload}" | tr '\n' ' ' | sed -n 's/.*"worktree_path"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
		fi
		if [ -z "${wt_path}" ]; then
			wt_path="$(printf '%s' "${payload}" | tr '\n' ' ' | sed -n 's/.*"path"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
		fi
	fi
fi

case "${wt_path}" in
/*) ;;
*) exit 0 ;;
esac

wt_real="${wt_path}"
if [ -d "${wt_path}" ]; then
	wt_real="$(cd "${wt_path}" 2>/dev/null && pwd -P || printf '%s' "${wt_path}")"
fi

cache_root="${HOME}/.cache/bazel/worktrees"
output_root=""

if [ -f "${wt_path}/user.bazelrc" ]; then
	output_root="$(grep -E '^startup --output_user_root=' "${wt_path}/user.bazelrc" 2>/dev/null | tail -n 1 | sed 's/^startup --output_user_root=//' | tr -d '\r' || true)"
fi

if [ -z "${output_root}" ] && [ -d "${cache_root}" ]; then
	for marker in "${cache_root}"/*/.vitruvian-worktree; do
		[ -f "${marker}" ] || continue
		recorded="$(head -n 1 "${marker}" | tr -d '\r' || true)"
		if [ "${recorded}" = "${wt_path}" ] || [ "${recorded}" = "${wt_real}" ]; then
			output_root="$(dirname "${marker}")"
			break
		fi
	done
fi

valid_cache_root() {
	local p="$1"
	[ -n "${p}" ] || return 1
	case "${p}" in
	*..*) return 1 ;;
	"${cache_root}/"*)
		[ "${#p}" -gt "$((${#cache_root} + 1))" ]
		return $?
		;;
	*) return 1 ;;
	esac
}

if ! valid_cache_root "${output_root}"; then
	exit 0
fi

md5_of() {
	local input="$1"
	if command -v md5sum >/dev/null 2>&1; then
		printf '%s' "${input}" | md5sum | awk '{print $1}'
	elif [ -x /sbin/md5 ]; then
		printf '%s' "${input}" | /sbin/md5 -q
	elif command -v md5 >/dev/null 2>&1; then
		printf '%s' "${input}" | md5 -q
	elif command -v openssl >/dev/null 2>&1; then
		printf '%s' "${input}" | openssl md5 -r | awk '{print $1}'
	fi
}

user_name="${USER:-$(id -un 2>/dev/null || true)}"
bazel_root=""
if [ -n "${user_name}" ]; then
	if [ -d "${HOME}/Library/Caches/bazel/_bazel_${user_name}" ]; then
		bazel_root="${HOME}/Library/Caches/bazel/_bazel_${user_name}"
	else
		bazel_root="${HOME}/.cache/bazel/_bazel_${user_name}"
	fi
fi

collect_pids() {
	local p_raw p_real h pid
	for p_candidate in "${wt_path}" "${wt_real}"; do
		[ -n "${p_candidate}" ] || continue
		h="$(md5_of "${p_candidate}")"
		[ -n "${h}" ] || continue
		for root_dir in "${output_root}" "${bazel_root}"; do
			[ -n "${root_dir}" ] || continue
			pid_file="${root_dir}/${h}/server/server.pid.txt"
			if [ -f "${pid_file}" ]; then
				pid="$(tr -d ' \t\r\n' <"${pid_file}" 2>/dev/null || true)"
				case "${pid}" in
				'' | *[!0-9]*) ;;
				*)
					if [ "${pid}" -gt 0 ] 2>/dev/null && kill -0 "${pid}" 2>/dev/null; then
						printf '%s\n' "${pid}"
					fi
					;;
				esac
			fi
		done
	done | sort -u
}

pids="$(collect_pids || true)"
if [ -n "${pids}" ]; then
	for pid in ${pids}; do
		kill -TERM "${pid}" 2>/dev/null || true
	done
	for _ in 1 2 3 4 5 6 7 8 9 10; do
		pids="$(collect_pids || true)"
		[ -z "${pids}" ] && break
		sleep 0.5
	done
fi

if [ -n "${pids}" ]; then
	# Do not remove an output root while a Bazel server is still alive in it.
	exit 0
fi

if [ -d "${output_root}" ]; then
	chmod -R u+w "${output_root}" 2>/dev/null || true
	rm -rf "${output_root}" 2>/dev/null || true
fi

exit 0
