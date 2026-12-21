#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# Turns the shallow checkout actions/checkout just made into a full-history,
# blobless one: every commit, tree, branch and tag, but old file contents only
# when something asks for them. It is the second half of a checkout that used
# to be `fetch-depth: 0` + `filter: blob:none` in actions/checkout.
#
# Why not let actions/checkout do it. With `filter: blob:none` its fetch brings
# no file contents at all, so its `git checkout` then downloads every file of
# HEAD in a second, lazy request to github.com. actions/checkout retries its
# fetch, but not that request. When the connection stalls, curl gives up after
# its 300 s connect timeout (git has no setting for it) and the job dies:
#
#   fatal: unable to access 'https://github.com/VitruvianSoftware/vitruvian-core/':
#     Connection timed out after 300030 milliseconds
#   fatal: could not fetch 8c607011... from promisor remote
#
# (license-check, run 50426800184 attempt 1, 2026-12-19; conformance-check,
# run 50392493288 attempt 1, 2026-12-18. The object is just the first file of
# the tree, .agents/agents/aegis.md.) So callers check out shallow instead,
# which brings HEAD's files in actions/checkout's own, retried fetch, and this
# script fetches the history in a request it bounds and retries itself.
#
# Ends with the same repository the old checkout gave: not shallow, origin
# marked as a promisor remote with the blob:none filter (so `git show` of an
# old file still fetches it on demand), all branches as origin/*, all tags.
#
# Environment:
#   FETCH_HISTORY_TOKEN     token for https://github.com/ (optional). Sent as
#                           a header for these fetches only: never written to
#                           .git/config, never on a command line.
#   FETCH_HISTORY_ATTEMPTS  attempts before giving up (default 3).
#   FETCH_HISTORY_TIMEOUT   seconds one attempt may take (default 180).
#   FETCH_HISTORY_BACKOFF   seconds to wait before retry N, times N (default 5).
#   FETCH_HISTORY_GIT       git binary (default git; tests swap in a fake).

set -euo pipefail

git_bin="${FETCH_HISTORY_GIT:-git}"
attempts="${FETCH_HISTORY_ATTEMPTS:-3}"
limit="${FETCH_HISTORY_TIMEOUT:-180}"
backoff="${FETCH_HISTORY_BACKOFF:-5}"

timeout_bin="$(command -v timeout || command -v gtimeout || true)"
if [ -z "$timeout_bin" ]; then
	echo "::error title=fetch-history::no timeout(1) on this runner; cannot bound the history fetch" >&2
	exit 1
fi

if [ "$("$git_bin" rev-parse --is-inside-work-tree 2>/dev/null)" != true ]; then
	echo "::error title=fetch-history::not inside a git checkout; run actions/checkout first" >&2
	exit 1
fi
git_dir="$("$git_bin" rev-parse --absolute-git-dir)"

if [ -n "${FETCH_HISTORY_TOKEN:-}" ]; then
	basic="$(printf 'x-access-token:%s' "$FETCH_HISTORY_TOKEN" | base64 | tr -d '\n')"
	echo "::add-mask::${basic}"
	# GIT_CONFIG_COUNT/KEY/VALUE: config for this process tree only.
	export GIT_CONFIG_COUNT=1
	export GIT_CONFIG_KEY_0='http.https://github.com/.extraheader'
	export GIT_CONFIG_VALUE_0="AUTHORIZATION: basic ${basic}"
fi

# Mark origin as a partial-clone (promisor) remote BEFORE fetching: git refuses
# --filter for a remote that is not one, and it is what lets a later step read
# an old file it was not given (git fetches the blob on demand).
"$git_bin" config remote.origin.promisor true
"$git_bin" config remote.origin.partialclonefilter blob:none

fetch_args=(-c protocol.version=2 fetch --no-tags --no-recurse-submodules --filter=blob:none)
if [ "$("$git_bin" rev-parse --is-shallow-repository)" = true ]; then
	# The server unshallows every shallow commit it is told about, HEAD
	# included even when no branch points at it (a pull request's merge
	# commit), and sends their parents' history.
	fetch_args+=(--unshallow)
fi
fetch_args+=(origin '+refs/heads/*:refs/remotes/origin/*' '+refs/tags/*:refs/tags/*')

attempt=0
while :; do
	attempt=$((attempt + 1))
	started=$SECONDS
	set +e
	# timeout(1) signals git's whole process group, so a stalled
	# git-remote-https child dies with it instead of holding the lock.
	"$timeout_bin" --kill-after=15 "$limit" "$git_bin" "${fetch_args[@]}"
	status=$?
	set -e
	if [ "$status" -eq 0 ]; then
		break
	fi
	if [ "$status" -eq 124 ] || [ "$status" -eq 137 ]; then
		why="took longer than ${limit}s and was stopped"
	else
		why="failed with exit ${status} after $((SECONDS - started))s"
	fi
	if [ "$attempt" -ge "$attempts" ]; then
		echo "::error title=fetch-history::fetching history ${why} (attempt ${attempt} of ${attempts}); giving up" >&2
		exit 1
	fi
	echo "::warning title=fetch-history::fetching history ${why} (attempt ${attempt} of ${attempts}); trying again" >&2
	# A stopped fetch can leave its lock files behind, and the next attempt
	# would refuse to start. Nothing else runs git in this checkout now.
	rm -f "$git_dir/shallow.lock" "$git_dir/packed-refs.lock" "$git_dir/FETCH_HEAD.lock"
	find "$git_dir/refs" -name '*.lock' -type f -delete 2>/dev/null || true
	sleep $((attempt * backoff))
done

if [ "$("$git_bin" rev-parse --is-shallow-repository)" != false ]; then
	echo "::error title=fetch-history::the fetch succeeded but the checkout is still shallow" >&2
	exit 1
fi
echo "fetch-history: full history, blobless ($("$git_bin" rev-list --count HEAD) commits behind HEAD, attempt ${attempt})"
