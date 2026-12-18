#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# The tools that scheduled workflows and package-desktop build with plain
# rustc still build that way and run: the catalog signer (catalog-publish),
# sync-downloads (site-sync-downloads,
# package-desktop --sync-downloads) and agent-app's permission-drift
# (agent-app-permissions), release-scope with its tests (the required
# release-scope check), dupcheck with its tests (the required dupcheck
# check), and license_verify with its tests (the required license-check
# check, which builds both with plain rustc and sets up no Bazel),
# lint_naming's tests (the lint-naming check, likewise without Bazel), and
# claude_cli_pin with its tests (the claude-cli-pin workflow, likewise without
# Bazel), and conflict_precheck and copybara_sync with their tests (the
# _copybara-export.yaml workflow, likewise without Bazel). Their only CI is a schedule or a push to main, so
# without this a missing link surfaces the next morning, not on the PR.
#
# The tools build concurrently, one job per output directory (a tool's binary
# and its --test share a directory, so they stay in one job, in order), all
# sharing one RUSTC_BUILD_CACHE_DIR: pycompat, jq and gocompat compile once,
# and the cache's locking is exercised by real contention on every run.
set -euo pipefail

: "${REAL_RUSTC:?}"
export RUSTC
RUSTC=$(cd "$(dirname "$REAL_RUSTC")" && pwd)/$(basename "$REAL_RUSTC")
build=packages/pycompat/vitruvian-pycompat/rustc-build.sh
out=${TEST_TMPDIR:-$(mktemp -d)}

export RUSTC_BUILD_CACHE_DIR="$out/_rlib_cache"
mkdir -p "$RUSTC_BUILD_CACHE_DIR"

# A rustc that logs the crate it compiles, so the cache's "at most once" is
# checked, not assumed.
calls="$out/_rustc_calls"
: >"$calls"
mkdir -p "$out/_shim"
cat >"$out/_shim/rustc" <<EOF
#!/bin/sh
prev=
for a in "\$@"; do
    [ "\$prev" = --crate-name ] && echo "\$a" >>'$calls'
    prev=\$a
done
exec '$RUSTC' "\$@"
EOF
chmod +x "$out/_shim/rustc"
RUSTC="$out/_shim/rustc"

sync_downloads() {
	bash "$build" "$out/sync" sync_downloads \
		tools/sync-downloads/src/lib.rs tools/sync-downloads/src/main.rs
	"$out/sync/sync_downloads" --help >/dev/null
	echo "PASS sync_downloads builds with plain rustc and runs"
}

permission_drift() {
	bash "$build" "$out/drift" permission_drift \
		tools/agent-app/src/lib.rs tools/agent-app/src/main.rs \
		--cfg 'feature="standalone_permission_drift"'
	"$out/drift/permission_drift" --help >/dev/null
	echo "PASS permission_drift builds with plain rustc and runs"
}

release_scope() {
	bash "$build" "$out/scope" release_scope \
		tools/release-scope/src/lib.rs tools/release-scope/src/main.rs
	"$out/scope/release_scope" --help >/dev/null
	bash "$build" --test "$out/scope" release_scope tools/release-scope/src/lib.rs
	"$out/scope/release_scope-test" >/dev/null
	echo "PASS release_scope and its tests build with plain rustc and run"
}

appset_render_lib() {
	bash "$build" --lib "$out/appset-lib" appset_render \
		tools/gitops/appset-render/src/lib.rs -O
	test -f "$out/appset-lib/libvitruvian_pycompat.rlib"
	test -f "$out/appset-lib/libappset_render.rlib"
	echo "PASS appset_render rlib builds with plain rustc (--lib) and links pycompat"
}

appset_render() {
	bash "$build" "$out/appset" appset_render \
		tools/gitops/appset-render/src/lib.rs tools/gitops/appset-render/src/main.rs -O
	"$out/appset/appset_render" --help >/dev/null 2>&1
	bash "$build" --test "$out/appset" appset_render tools/gitops/appset-render/src/lib.rs -O
	"$out/appset/appset_render-test" >/dev/null
	echo "PASS appset_render and its tests build with plain rustc and run"
}

pipeline_status() {
	bash "$build" "$out/pipeline" pipeline_status \
		tools/pipeline-status/src/lib.rs tools/pipeline-status/src/main.rs -O
	test -f "$out/pipeline/libvitruvian_jq.rlib"
	test -x "$out/pipeline/pipeline_status"
	bash "$build" --test "$out/pipeline" pipeline_status tools/pipeline-status/src/lib.rs -O
	"$out/pipeline/pipeline_status-test" >/dev/null
	echo "PASS pipeline_status and its tests build with plain rustc (linking vitruvian_jq) and run"
}

osv_scan() {
	bash "$build" "$out/osv" osv_scan tools/osv-scan/src/lib.rs tools/osv-scan/src/main.rs
	test -f "$out/osv/libvitruvian_jq.rlib"
	test -x "$out/osv/osv_scan"
	echo "PASS osv_scan builds with plain rustc (linking vitruvian_jq)"
}

catalog_bump() {
	bash "$build" "$out/catalog-bump" catalog catalog/src/lib.rs catalog/src/bin/bump.rs
	test -f "$out/catalog-bump/libvitruvian_pycompat.rlib"
	"$out/catalog-bump/catalog" --help >/dev/null
	echo "PASS catalog bump builds with plain rustc (linking vitruvian_pycompat) and runs"
}

catalog_check_downloads() {
	bash "$build" "$out/catalog-dl" catalog catalog/src/lib.rs catalog/src/bin/check_downloads.rs -O
	test -f "$out/catalog-dl/libvitruvian_pycompat.rlib"
	"$out/catalog-dl/catalog" --help >/dev/null
	echo "PASS catalog check_downloads builds with plain rustc (linking vitruvian_pycompat) and runs"
}

catalog_sign() {
	# As catalog-publish builds it: crate catalog, binary renamed catalog_sign.
	bash "$build" "$out/catalog-sign" catalog catalog/src/lib.rs catalog/src/bin/sign.rs -O
	test -f "$out/catalog-sign/libvitruvian_pycompat.rlib"
	mv "$out/catalog-sign/catalog" "$out/catalog-sign/catalog_sign"
	"$out/catalog-sign/catalog_sign" --help >/dev/null
	# With no key it must refuse by name and sign nothing (catalog-publish
	# relies on that exit, not on a half-written site copy).
	rc=0
	CATALOG_SIGNING_KEY= "$out/catalog-sign/catalog_sign" \
		--catalog "$PWD/catalog/tools.json" --out "$out/catalog-sign/site" \
		2>"$out/catalog-sign/err" || rc=$?
	if [ "$rc" -ne 2 ] || ! grep -q "nothing was signed" "$out/catalog-sign/err"; then
		echo "catalog_sign with no key: exit $rc, want 2 and 'nothing was signed':" >&2
		cat "$out/catalog-sign/err" >&2
		return 1
	fi
	test ! -e "$out/catalog-sign/site"
	echo "PASS catalog sign builds with plain rustc (linking vitruvian_pycompat) and runs"
}

registry_trust() {
	bash "$build" "$out/registry-trust" registry_trust \
		tools/registry-trust/src/lib.rs tools/registry-trust/src/main.rs
	test -f "$out/registry-trust/libvitruvian_pycompat.rlib"
	test -x "$out/registry-trust/registry_trust"
	echo "PASS registry_trust builds with plain rustc (linking vitruvian_pycompat)"
}

dupcheck() {
	bash "$build" "$out/dupcheck" dupcheck \
		tools/dupcheck/src/lib.rs tools/dupcheck/src/main.rs -O
	"$out/dupcheck/dupcheck" --help >/dev/null
	bash "$build" --test "$out/dupcheck" dupcheck tools/dupcheck/src/lib.rs -O
	"$out/dupcheck/dupcheck-test" >/dev/null
	echo "PASS dupcheck and its tests build with plain rustc and run"
}

license_verify() {
	bash "$build" "$out/license" license_verify \
		tools/license/src/lib.rs tools/license/src/main.rs
	test -x "$out/license/license_verify"
	bash "$build" --test "$out/license" license_verify tools/license/src/lib.rs
	"$out/license/license_verify-test" >/dev/null
	# Run the real binary the way CI does, outside Bazel: no
	# BUILD_WORKSPACE_DIRECTORY, so it asks git for the repo root. In a
	# directory that is no git repo it stays put and checks it, and an empty
	# tree has none of the first-party LICENSE files, so the gate must fail
	# loudly, never pass by finding nothing to check.
	local empty="$out/license/empty-tree" rc=0
	mkdir -p "$empty"
	(cd "$empty" && env -u BUILD_WORKSPACE_DIRECTORY GIT_CEILING_DIRECTORIES="$out/license" \
		"$out/license/license_verify") >"$out/license/run.out" 2>&1 || rc=$?
	if [ "$rc" -ne 1 ] || ! grep -q '^license-verify: FAIL' "$out/license/run.out"; then
		echo "license_verify on an empty tree: want exit 1 with FAIL lines, got $rc:" >&2
		cat "$out/license/run.out" >&2
		return 1
	fi
	echo "PASS license_verify and its tests build with plain rustc and run"
}

lint_naming() {
	bash "$build" --test "$out/lint-naming" lint_naming tools/lint-naming/src/lib.rs
	# Run from the repo root, as CI does: testdata_fixtures reads
	# tools/lint-naming/testdata/... relative to the working directory.
	"$out/lint-naming/lint_naming-test" >"$out/lint-naming/test.out" 2>&1 || {
		cat "$out/lint-naming/test.out" >&2
		return 1
	}
	grep -q 'test result: ok' "$out/lint-naming/test.out"
	grep -q 'testdata_fixtures ... ok' "$out/lint-naming/test.out"
	echo "PASS lint_naming's tests build with plain rustc and run"
}

claude_cli_pin() {
	bash "$build" "$out/claude-cli-pin" claude_cli_pin \
		tools/claude-cli-pin/src/lib.rs tools/claude-cli-pin/src/main.rs
	test -f "$out/claude-cli-pin/libvitruvian_pycompat.rlib"
	"$out/claude-cli-pin/claude_cli_pin" --help >/dev/null
	bash "$build" --test "$out/claude-cli-pin" claude_cli_pin tools/claude-cli-pin/src/lib.rs
	"$out/claude-cli-pin/claude_cli_pin-test" >"$out/claude-cli-pin/test.out" 2>&1 || {
		cat "$out/claude-cli-pin/test.out" >&2
		return 1
	}
	grep -q 'test result: ok' "$out/claude-cli-pin/test.out"
	echo "PASS claude_cli_pin and its tests build with plain rustc and run"
}

upstream_track() {
	local d="$out/upstream-track"
	bash "$build" "$d" vitruvian_upstream_track \
		packages/upstream-track/src/lib.rs packages/upstream-track/src/main.rs
	env -u BUILD_WORKSPACE_DIRECTORY "$d/vitruvian_upstream_track" --help 2>/dev/null
	bash "$build" --test "$d" vitruvian_upstream_track packages/upstream-track/src/lib.rs
	# Only build_config's tests: they read packages/upstream-track/BUILD from
	# the working directory, which is what the plain build relies on. The rest
	# drive hundreds of git processes and already run as
	# //packages/upstream-track:vitruvian_upstream_track_test.
	"$d/vitruvian_upstream_track-test" build_config:: >"$d/test.out" 2>&1 || {
		cat "$d/test.out" >&2
		return 1
	}
	grep -q 'test result: ok' "$d/test.out"
	grep -q 'build_config::tests::sample_declaration ... ok' "$d/test.out"
	echo "PASS upstream_track and its build_config tests build with plain rustc and run"
}

# The two packages with a tracker of their own; run-target.sh builds them
# under these crate names (their rust_library crate_name).
gods_eye_view_upstream() {
	local d="$out/gev-upstream" src=apps/web/gods-eye-view/upstream/src
	bash "$build" "$d" upstream "$src/lib.rs" "$src/main.rs"
	env -u BUILD_WORKSPACE_DIRECTORY "$d/upstream" --help 2>/dev/null
	echo "PASS gods_eye_view_upstream builds with plain rustc and runs"
}

vitruvian_atrium_upstream() {
	local d="$out/atrium-upstream" src=apps/desktop/vitruvian-atrium/upstream/src
	bash "$build" "$d" vitruvian_atrium_upstream_rs "$src/lib.rs" "$src/main.rs"
	env -u BUILD_WORKSPACE_DIRECTORY "$d/vitruvian_atrium_upstream_rs" --help 2>/dev/null
	echo "PASS vitruvian_atrium_upstream builds with plain rustc and runs"
}

model_prices() {
	# As the model-prices workflow builds it, linking vitruvian_pycompat.
	bash "$build" "$out/model-prices" model_prices \
		tools/model-prices/src/lib.rs tools/model-prices/src/main.rs -O
	test -f "$out/model-prices/libvitruvian_pycompat.rlib"
	# --help needs no BUILD_WORKSPACE_DIRECTORY.
	env -u BUILD_WORKSPACE_DIRECTORY "$out/model-prices/model_prices" --help >"$out/model-prices/help.out"
	grep -q -- '--max-change' "$out/model-prices/help.out"
	bash "$build" --test "$out/model-prices" model_prices tools/model-prices/src/lib.rs -O
	"$out/model-prices/model_prices-test" >"$out/model-prices/test.out" 2>&1 || {
		cat "$out/model-prices/test.out" >&2
		return 1
	}
	grep -q 'test result: ok' "$out/model-prices/test.out"
	echo "PASS model_prices and its tests build with plain rustc (linking vitruvian_pycompat) and run"
}

agent_roster() {
	bash "$build" "$out/agent-roster" agent_roster \
		tools/agent-roster/src/lib.rs tools/agent-roster/src/main.rs -O
	env -u BUILD_WORKSPACE_DIRECTORY "$out/agent-roster/agent_roster" --help >"$out/agent-roster/help.out"
	grep -q -- '--write' "$out/agent-roster/help.out"
	bash "$build" --test "$out/agent-roster" agent_roster tools/agent-roster/src/lib.rs -O
	# Run from the runfiles root, as the Bazel rust_test does: the tests read
	# the roster and generated files relative to the working directory.
	"$out/agent-roster/agent_roster-test" >"$out/agent-roster/test.out" 2>&1 || {
		cat "$out/agent-roster/test.out" >&2
		return 1
	}
	grep -q 'test result: ok' "$out/agent-roster/test.out"
	echo "PASS agent_roster and its tests build with plain rustc and run"
}

# _copybara-export.yaml builds both Copybara tools this way, linking
# vitruvian_gocompat (and, for sync, vitruvian_pycompat). In CI there is no
# BUILD_WORKSPACE_DIRECTORY; a bad call must still print usage and exit 2.
copybara_usage() {
	local bin=$1 want=$2 rc=0
	env -u BUILD_WORKSPACE_DIRECTORY "$bin" --help >"$bin.help" 2>&1 || rc=$?
	if [ "$rc" -ne 2 ] || ! grep -q "^usage: $want " "$bin.help"; then
		echo "$bin --help: want exit 2 and 'usage: $want', got $rc:" >&2
		cat "$bin.help" >&2
		return 1
	fi
}

copybara_conflict_precheck() {
	local d="$out/copybara-precheck" src=tools/copybara/conflict-precheck/src
	bash "$build" "$d" conflict_precheck "$src/lib.rs" "$src/main.rs" -O
	test -f "$d/libvitruvian_gocompat.rlib"
	copybara_usage "$d/conflict_precheck" conflict-precheck
	bash "$build" --test "$d" conflict_precheck "$src/lib.rs" -O
	env -u BUILD_WORKSPACE_DIRECTORY "$d/conflict_precheck-test" >"$d/test.out" 2>&1 || {
		cat "$d/test.out" >&2
		return 1
	}
	grep -q 'test result: ok' "$d/test.out"
	echo "PASS conflict_precheck and its tests build with plain rustc (linking vitruvian_gocompat) and run"
}

copybara_sync() {
	local d="$out/copybara-sync" src=tools/copybara/sync/src
	bash "$build" "$d" copybara_sync "$src/lib.rs" "$src/main.rs" -O
	test -f "$d/libvitruvian_gocompat.rlib"
	test -f "$d/libvitruvian_pycompat.rlib"
	copybara_usage "$d/copybara_sync" sync
	bash "$build" --test "$d" copybara_sync "$src/lib.rs" -O
	# mirror_url's test reads the real config, as the Bazel sync_test does.
	env -u BUILD_WORKSPACE_DIRECTORY COPY_BARA_SKY=tools/copybara/copy.bara.sky \
		"$d/copybara_sync-test" >"$d/test.out" 2>&1 || {
		cat "$d/test.out" >&2
		return 1
	}
	grep -q 'test result: ok' "$d/test.out"
	echo "PASS copybara_sync and its tests build with plain rustc (linking vitruvian_gocompat and vitruvian_pycompat) and run"
}

jobs_list=(sync_downloads permission_drift release_scope appset_render_lib appset_render
	pipeline_status osv_scan catalog_bump catalog_check_downloads catalog_sign registry_trust dupcheck
	license_verify lint_naming claude_cli_pin model_prices agent_roster
	upstream_track gods_eye_view_upstream vitruvian_atrium_upstream
	copybara_conflict_precheck copybara_sync)
max_jobs=${RUSTC_BUILD_TEST_JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)}
logs="$out/_logs"
mkdir -p "$logs"

# bash 3.2 (macOS) has no `wait -n`: throttle by polling the running count.
pids=()
for j in "${jobs_list[@]}"; do
	while [ "$(jobs -rp | wc -l)" -ge "$max_jobs" ]; do sleep 0.1; done
	(
		set -euo pipefail
		"$j"
	) >"$logs/$j.log" 2>&1 &
	pids+=("$!")
done

failed=()
for i in "${!jobs_list[@]}"; do
	j=${jobs_list[$i]}
	if wait "${pids[$i]}"; then
		grep '^PASS ' "$logs/$j.log" || {
			echo "FAIL $j: exited 0 but printed no PASS line" >&2
			failed+=("$j")
		}
	else
		rc=$?
		echo "FAIL $j (exit $rc); its output:" >&2
		sed 's/^/    /' "$logs/$j.log" >&2
		failed+=("$j")
	fi
done

# The shared cache did its job: each crate compiled once, no lock left behind.
for crate in vitruvian_pycompat vitruvian_jq vitruvian_gocompat; do
	if [ ! -f "$RUSTC_BUILD_CACHE_DIR/lib$crate.rlib" ]; then
		echo "FAIL lib$crate.rlib is missing from $RUSTC_BUILD_CACHE_DIR:" >&2
		ls -la "$RUSTC_BUILD_CACHE_DIR" >&2
		failed+=("$crate-cached")
	fi
	n=$(grep -cx "$crate" "$calls" || true)
	if [ "$n" -ne 1 ]; then
		echo "FAIL $crate compiled $n times with a shared RUSTC_BUILD_CACHE_DIR; want 1" >&2
		failed+=("$crate-once")
	fi
done
if ls -d "$RUSTC_BUILD_CACHE_DIR"/.lock.* >/dev/null 2>&1; then
	echo "FAIL a lock directory was left in $RUSTC_BUILD_CACHE_DIR" >&2
	failed+=(cache-locks)
fi

if [ "${#failed[@]}" -gt 0 ]; then
	echo "FAILED: ${failed[*]}" >&2
	exit 1
fi
echo "PASS all ${#jobs_list[@]} plain-rustc builds"
