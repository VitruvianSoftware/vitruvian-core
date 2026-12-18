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

# init-worktree.sh — fast, zero-Bazel initialization for linked git worktrees
# (such as those created by Claude Code, Antigravity, OpenCode, or Thinkrail).
# Writes a gitignored user.bazelrc pinning an isolated --output_user_root and
# 30-minute idle server timeout, copies the primary checkout's build cache block,
# and records the .vitruvian-worktree marker so //tools/bazel-cache:gc and
# //tools/worktree manage it alongside repo-created worktrees.
#
# Usage:
#   init-worktree.sh [--force] [--quiet] [worktree_dir]

set -euo pipefail

force=0
quiet=0
wt_arg=""

while [ $# -gt 0 ]; do
	case "$1" in
	--force)
		force=1
		shift
		;;
	--quiet)
		quiet=1
		shift
		;;
	-h | --help)
		printf 'Usage: init-worktree.sh [--force] [--quiet] [worktree_dir]\n'
		exit 0
		;;
	--)
		shift
		if [ $# -gt 0 ] && [ -z "${wt_arg}" ]; then
			wt_arg="$1"
		fi
		break
		;;
	-*)
		printf 'init-worktree.sh: unknown flag: %s\n' "$1" >&2
		exit 2
		;;
	*)
		if [ -z "${wt_arg}" ]; then
			wt_arg="$1"
		else
			printf 'init-worktree.sh: unexpected argument: %s\n' "$1" >&2
			exit 2
		fi
		shift
		;;
	esac
done

if [ "${force}" -eq 0 ] && { [ -n "${CI:-}" ] || [ -n "${GITHUB_ACTIONS:-}" ]; }; then
	exit 0
fi

if [ -z "${HOME:-}" ]; then
	exit 0
fi

wt_dir=""
if [ -n "${wt_arg}" ]; then
	if [ -d "${wt_arg}" ]; then
		wt_dir="$(git -C "${wt_arg}" rev-parse --show-toplevel 2>/dev/null || true)"
	fi
else
	wt_dir="$(git rev-parse --show-toplevel 2>/dev/null || true)"
	if [ -z "${wt_dir}" ] && [ -n "${CLAUDE_PROJECT_DIR:-}" ] && [ -d "${CLAUDE_PROJECT_DIR}" ]; then
		wt_dir="$(git -C "${CLAUDE_PROJECT_DIR}" rev-parse --show-toplevel 2>/dev/null || true)"
	fi
fi

if [ -z "${wt_dir}" ] || [ ! -d "${wt_dir}" ]; then
	exit 0
fi

git_dir="$(git -C "${wt_dir}" rev-parse --path-format=absolute --git-dir 2>/dev/null || true)"
git_common_dir="$(git -C "${wt_dir}" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"

if [ -z "${git_dir}" ] || [ -z "${git_common_dir}" ] || [ "${git_dir}" = "${git_common_dir}" ]; then
	# Primary checkout (or not a linked worktree): nothing to isolate.
	exit 0
fi

primary_repo="$(cd "$(dirname "${git_common_dir}")" 2>/dev/null && pwd -P)"
wt_real="$(cd "${wt_dir}" 2>/dev/null && pwd -P)"
if [ -z "${primary_repo}" ] || [ -z "${wt_real}" ] || [ "${primary_repo}" = "${wt_real}" ]; then
	exit 0
fi

repo_name="$(basename "${primary_repo}")"
cache_root="${HOME}/.cache/bazel/worktrees"
rc_path="${wt_real}/user.bazelrc"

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

if [ -f "${rc_path}" ] && [ "${force}" -eq 0 ]; then
	existing_root="$(grep -E '^startup --output_user_root=' "${rc_path}" 2>/dev/null | tail -n 1 | sed 's/^startup --output_user_root=//' | tr -d '\r' || true)"
	if [ -n "${existing_root}" ] && valid_cache_root "${existing_root}"; then
		mkdir -p "${existing_root}"
		if [ ! -f "${existing_root}/.vitruvian-worktree" ]; then
			printf '%s\n' "${wt_real}" >"${existing_root}/.vitruvian-worktree"
		fi
		if [ "${quiet}" -eq 0 ]; then
			printf 'worktree: already initialized (%s)\n' "${existing_root}"
		fi
	fi
	exit 0
fi

md5_8() {
	local input="$1"
	local digest=""
	if command -v md5sum >/dev/null 2>&1; then
		digest="$(printf '%s' "${input}" | md5sum | awk '{print $1}')"
	elif [ -x /sbin/md5 ]; then
		digest="$(printf '%s' "${input}" | /sbin/md5 -q)"
	elif command -v md5 >/dev/null 2>&1; then
		digest="$(printf '%s' "${input}" | md5 -q)"
	elif command -v openssl >/dev/null 2>&1; then
		digest="$(printf '%s' "${input}" | openssl md5 -r | awk '{print $1}')"
	fi
	printf '%.8s' "${digest}"
}

branch="$(git -C "${wt_real}" symbolic-ref --quiet --short HEAD 2>/dev/null || true)"
if [ -n "${branch}" ]; then
	slug_raw="${branch}"
else
	slug_raw="$(basename "${wt_real}")"
fi
slug="$(printf '%s' "${slug_raw}" | tr '/' '-')"
output_root="${cache_root}/${repo_name}-${slug}"

if [ -f "${output_root}/.vitruvian-worktree" ]; then
	recorded="$(head -n 1 "${output_root}/.vitruvian-worktree" | tr -d '\r' || true)"
	if [ -n "${recorded}" ] && [ -d "${recorded}" ]; then
		recorded_real="$(cd "${recorded}" 2>/dev/null && pwd -P || printf '%s' "${recorded}")"
		if [ "${recorded_real}" != "${wt_real}" ]; then
			short_hash="$(md5_8 "${wt_real}")"
			if [ -n "${short_hash}" ]; then
				output_root="${output_root}-${short_hash}"
			fi
		fi
	fi
fi

mkdir -p "${output_root}"
printf '%s\n' "${wt_real}" >"${output_root}/.vitruvian-worktree"

tmp_rc="${wt_real}/.user.bazelrc.tmp.$$"
trap 'rm -f "${tmp_rc}" 2>/dev/null || true' EXIT
(
	umask 077
	cat >"${tmp_rc}" <<EOF
# Auto-generated by //tools/worktree (issue #455). Gives this worktree its own
# Bazel server + analysis cache so it doesn't contend with the main checkout or
# sibling worktrees. Safe to edit or delete. Not committed (user.bazelrc is
# gitignored).
startup --output_user_root=${output_root}
# Idle servers here are reaped after 30 min (Bazel's default is 3 h); with one
# server per worktree, the 3 h default let idle fleets pile up in memory.
startup --max_idle_secs=1800
EOF
	primary_rc="${primary_repo}/user.bazelrc"
	if [ -f "${primary_rc}" ]; then
		awk '/^# >>> build cache \(managed by tools\/remote:setup\)/{inblk=1}
		     inblk{print}
		     /^# <<< build cache \(managed by tools\/remote:setup\)/{inblk=0}' "${primary_rc}" >>"${tmp_rc}"
		grep -E '^common:remote --(remote_header|bes_header)=' "${primary_rc}" >>"${tmp_rc}" || true
	fi
	chmod 600 "${tmp_rc}"
)
mv -f "${tmp_rc}" "${rc_path}"
trap - EXIT

if [ "${quiet}" -eq 0 ]; then
	printf '\n  ✔ worktree initialized\n    path:               %s\n    bazel output root:  %s\n                        (pinned in %s/user.bazelrc)\n' \
		"${wt_real}" "${output_root}" "${wt_real}"
fi
