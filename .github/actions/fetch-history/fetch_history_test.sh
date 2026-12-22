#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# Tests fetch_history.sh against a real local origin (file://), shaped like
# GitHub's: branches, tags, and a pull request's merge commit that only
# refs/pull/1/merge points at. Each case starts from what actions/checkout
# leaves with its default depth 1. A fake git in front of the real one makes
# the history fetch stall or fail on cue.

set -euo pipefail

SCRIPT="${FETCH_HISTORY_SCRIPT:?set by the BUILD rule}"
SCRIPT="$(cd "$(dirname "$SCRIPT")" && pwd -P)/$(basename "$SCRIPT")"
REAL_GIT="$(command -v git)"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
export HOME="$WORK/home" GIT_CONFIG_NOSYSTEM=1
mkdir -p "$HOME"
git config --global user.name test
git config --global user.email test@example.com
git config --global init.defaultBranch main
git config --global advice.detachedHead false
git config --global protocol.file.allow always

fail() {
	echo "FAIL: $*" >&2
	exit 1
}

# --- origin -----------------------------------------------------------------
SEED="$WORK/seed"
git init -q "$SEED"
for i in 1 2 3 4 5; do
	echo "main $i" >"$SEED/a.txt"
	git -C "$SEED" add a.txt
	git -C "$SEED" commit -q -m "main $i"
	[ "$i" -eq 2 ] && git -C "$SEED" tag v1
done
OLD_BLOB="$(git -C "$SEED" rev-parse HEAD~3:a.txt)" # "main 2"
git -C "$SEED" tag v2
git -C "$SEED" checkout -q -b feature HEAD~1
echo feature >"$SEED/b.txt"
git -C "$SEED" add b.txt
git -C "$SEED" commit -q -m feature
git -C "$SEED" checkout -q main
git -C "$SEED" merge -q --no-ff -m "Merge feature into main" feature
MERGE="$(git -C "$SEED" rev-parse HEAD)"
git -C "$SEED" reset -q --hard HEAD~1 # main stays at "main 5"; only the PR ref has the merge
ORIGIN="$WORK/origin.git"
git clone -q --bare "$SEED" "$ORIGIN"
git -C "$ORIGIN" update-ref refs/pull/1/merge "$MERGE"
git -C "$ORIGIN" config uploadpack.allowFilter true
COMMITS_AT_MERGE="$(git -C "$ORIGIN" rev-list --count "$MERGE")"

# What actions/checkout leaves for a pull request with its default depth 1.
shallow_checkout() {
	local dir="$1"
	git init -q "$dir"
	git -C "$dir" remote add origin "file://$ORIGIN"
	git -C "$dir" -c protocol.version=2 fetch -q --no-tags --depth=1 origin '+refs/pull/1/merge:refs/remotes/pull/1/merge'
	git -C "$dir" checkout -q --force refs/remotes/pull/1/merge
}

# A git that stalls or fails `fetch` as FAKE_MODE says and passes everything
# else to the real git. FAKE_STATE counts the fetches.
FAKE="$WORK/fake-git"
cat >"$FAKE" <<EOF
#!/usr/bin/env bash
real="$REAL_GIT"
EOF
cat >>"$FAKE" <<'EOF'
is_fetch=false
for a in "$@"; do [ "$a" = fetch ] && is_fetch=true && break; done
if $is_fetch; then
	n=$(( $(cat "$FAKE_STATE" 2>/dev/null || echo 0) + 1 ))
	echo "$n" >"$FAKE_STATE"
	env | grep -E '^GIT_CONFIG_(COUNT|KEY_0|VALUE_0)=' >"$FAKE_STATE.env" || true
	case "${FAKE_MODE:-}:$n" in
	stall_once:1)
		# Like a stopped fetch: leaves its lock, then hangs.
		touch "$(git rev-parse --absolute-git-dir)/shallow.lock"
		sleep 60
		;;
	fail_always:*)
		echo "fatal: unable to access 'https://github.com/x/y/': Connection timed out after 300030 milliseconds" >&2
		exit 128
		;;
	esac
fi
exec "$real" "$@"
EOF
chmod +x "$FAKE"

run() { # <dir> [env...]
	local dir="$1"
	shift
	rm -f "$WORK/state" "$WORK/state.env"
	set +e
	(cd "$dir" && env FETCH_HISTORY_GIT="$FAKE" FAKE_STATE="$WORK/state" FETCH_HISTORY_BACKOFF=0 "$@" \
		bash "$SCRIPT" >"$WORK/out" 2>"$WORK/err")
	STATUS=$?
	set -e
}

assert_full_blobless() {
	local dir="$1"
	[ "$(git -C "$dir" rev-parse --is-shallow-repository)" = false ] || fail "$dir is still shallow"
	[ "$(git -C "$dir" rev-list --count HEAD)" = "$COMMITS_AT_MERGE" ] || fail "$dir: wrong commit count"
	git -C "$dir" rev-parse -q --verify refs/remotes/origin/main >/dev/null || fail "$dir: no origin/main"
	git -C "$dir" rev-parse -q --verify refs/remotes/origin/feature >/dev/null || fail "$dir: no origin/feature"
	git -C "$dir" rev-parse -q --verify refs/tags/v1 >/dev/null || fail "$dir: no tag v1"
	git -C "$dir" rev-parse -q --verify refs/tags/v2 >/dev/null || fail "$dir: no tag v2"
	[ "$(git -C "$dir" config remote.origin.promisor)" = true ] || fail "$dir: origin is not a promisor"
	[ "$(git -C "$dir" config remote.origin.partialclonefilter)" = blob:none ] || fail "$dir: no blob:none filter"
	# Blobless: an old file's contents are not here yet...
	git -C "$dir" rev-list --objects --missing=print --all | grep -qx "?$OLD_BLOB" ||
		fail "$dir: the old blob was downloaded; the history fetch was not blobless"
	# ...but git fetches them on demand, as before.
	[ "$(git -C "$dir" cat-file -p "$OLD_BLOB")" = "main 2" ] || fail "$dir: old blob not fetchable on demand"
	git -C "$dir" diff --quiet HEAD || fail "$dir: the working tree changed"
}

# 1. Shallow pull-request checkout -> full blobless history, one attempt.
shallow_checkout "$WORK/c1"
[ "$(git -C "$WORK/c1" rev-parse --is-shallow-repository)" = true ] || fail "setup: c1 is not shallow"
run "$WORK/c1"
[ "$STATUS" -eq 0 ] || fail "case 1 exited $STATUS: $(cat "$WORK/err")"
[ "$(cat "$WORK/state")" = 1 ] || fail "case 1 fetched $(cat "$WORK/state") times"
assert_full_blobless "$WORK/c1"
grep -q 'attempt 1)' "$WORK/out" || fail "case 1: no summary line: $(cat "$WORK/out")"

# 2. A fetch that stalls (and leaves shallow.lock) is stopped and retried.
shallow_checkout "$WORK/c2"
start=$SECONDS
run "$WORK/c2" FAKE_MODE=stall_once FETCH_HISTORY_TIMEOUT=2
elapsed=$((SECONDS - start))
[ "$STATUS" -eq 0 ] || fail "case 2 exited $STATUS: $(cat "$WORK/err")"
[ "$(cat "$WORK/state")" = 2 ] || fail "case 2 fetched $(cat "$WORK/state") times, want 2"
[ "$elapsed" -lt 40 ] || fail "case 2 took ${elapsed}s: the stalled attempt was not stopped"
grep -q '::warning title=fetch-history::fetching history took longer than 2s and was stopped (attempt 1 of 3); trying again' "$WORK/err" ||
	fail "case 2: no retry warning: $(cat "$WORK/err")"
assert_full_blobless "$WORK/c2"

# 3. A fetch that always fails: the step fails after the set attempts.
shallow_checkout "$WORK/c3"
run "$WORK/c3" FAKE_MODE=fail_always FETCH_HISTORY_ATTEMPTS=2
[ "$STATUS" -eq 1 ] || fail "case 3 exited $STATUS, want 1"
[ "$(cat "$WORK/state")" = 2 ] || fail "case 3 fetched $(cat "$WORK/state") times, want 2"
grep -q '::error title=fetch-history::fetching history failed with exit 128 .*(attempt 2 of 2); giving up' "$WORK/err" ||
	fail "case 3: no error annotation: $(cat "$WORK/err")"

# 4. An already complete clone: no --unshallow (git would refuse it), still fine.
git clone -q --no-local "file://$ORIGIN" "$WORK/c4"
git -C "$WORK/c4" fetch -q origin '+refs/pull/1/merge:refs/remotes/pull/1/merge'
git -C "$WORK/c4" checkout -q --force refs/remotes/pull/1/merge
run "$WORK/c4"
[ "$STATUS" -eq 0 ] || fail "case 4 exited $STATUS: $(cat "$WORK/err")"
[ "$(git -C "$WORK/c4" rev-parse --is-shallow-repository)" = false ] || fail "case 4 is shallow"

# 5. The token goes to git through the environment only, never into .git/config.
shallow_checkout "$WORK/c5"
run "$WORK/c5" FETCH_HISTORY_TOKEN=s3cr3t-token
[ "$STATUS" -eq 0 ] || fail "case 5 exited $STATUS: $(cat "$WORK/err")"
want="$(printf 'x-access-token:%s' s3cr3t-token | base64 | tr -d '\n')"
grep -qx "GIT_CONFIG_VALUE_0=AUTHORIZATION: basic $want" "$WORK/state.env" || fail "case 5: git did not get the header"
grep -qx 'GIT_CONFIG_KEY_0=http.https://github.com/.extraheader' "$WORK/state.env" || fail "case 5: wrong header key"
grep -qx "::add-mask::$want" "$WORK/out" || fail "case 5: the header was not masked"
if grep -rq "$want\|s3cr3t" "$WORK/c5/.git/config"; then fail "case 5: the token reached .git/config"; fi

# 6. Outside a checkout it refuses.
mkdir -p "$WORK/empty"
run "$WORK/empty"
[ "$STATUS" -eq 1 ] || fail "case 6 exited $STATUS, want 1"
grep -q 'not inside a git checkout' "$WORK/err" || fail "case 6: wrong message: $(cat "$WORK/err")"

echo "PASS: fetch_history.sh"
