#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# _deploy-cloud-run.yaml builds gcp-token, pulumi-cmd, cloud-run, and
# vitruvian_tabs_deploy_preflight with plain rustc through
# tools/deploy/rustc-build-deploy.sh. This test runs that script and checks
# that every built binary exists, is executable, and answers a basic invocation.
set -euo pipefail

: "${REAL_RUSTC:?}"
export RUSTC
RUSTC=$(cd "$(dirname "$REAL_RUSTC")" && pwd)/$(basename "$REAL_RUSTC")
out=${TEST_TMPDIR:-$(mktemp -d)}/deploy-tools-bin

bash tools/deploy/rustc-build-deploy.sh "$out" -O

for bin in gcp-token pulumi-cmd cloud-run vitruvian_tabs_deploy_preflight; do
	test -x "$out/$bin" || {
		echo "FAIL: $out/$bin was not built" >&2
		exit 1
	}
done

help=$("$out/cloud-run" --help 2>&1) || true
case "$help" in
*"Usage:"*"cloud-run"*) ;;
*)
	echo "FAIL: cloud-run --help did not print its usage:" >&2
	echo "$help" >&2
	exit 1
	;;
esac

gcp_out=$("$out/gcp-token" 2>&1) || true
case "$gcp_out" in
*"usage: gcp-token"*) ;;
*)
	echo "FAIL: gcp-token with no args did not print its usage:" >&2
	echo "$gcp_out" >&2
	exit 1
	;;
esac

pulumi_out=$("$out/pulumi-cmd" 2>&1) || true
case "$pulumi_out" in
*"usage: pulumi-cmd"*) ;;
*)
	echo "FAIL: pulumi-cmd with no args did not print its usage:" >&2
	echo "$pulumi_out" >&2
	exit 1
	;;
esac

preflight_out=$(env -u DEPLOY_ENV "$out/vitruvian_tabs_deploy_preflight" 2>&1) || true
case "$preflight_out" in
*"DEPLOY_ENV is required"*) ;;
*)
	echo "FAIL: vitruvian_tabs_deploy_preflight with no env did not print required env error:" >&2
	echo "$preflight_out" >&2
	exit 1
	;;
esac

echo "PASS deploy tools build with plain rustc (rustc-build-deploy.sh) and run"
