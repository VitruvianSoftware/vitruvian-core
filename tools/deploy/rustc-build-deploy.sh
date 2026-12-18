#!/usr/bin/env bash
# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT
#
# Builds the Cloud Run deploy binaries (gcp-token, pulumi-cmd, cloud-run, and
# vitruvian_tabs_deploy_preflight) with plain rustc, outside Bazel, so
# digest-only deploys in .github/workflows/_deploy-cloud-run.yaml need neither
# Bazel nor the LLVM toolchain:
#
#   1. vitruvian_pycompat               (packages/pycompat/vitruvian-pycompat/src/lib.rs)
#   2. shell_compat                     (tools/shell-compat/src/lib.rs)
#   3. pulumi_tools + pulumi-cmd        (tools/pulumi/src/)
#   4. gcp_token + gcp-token            (tools/gcp-token/src/)
#   5. deploy + cloud-run               (tools/deploy/src/)
#   6. vitruvian_tabs_deploy_preflight  (tools/ci/src/vitruvian_tabs_deploy_preflight/)
#
# The result is four executables in <out_dir>. Extra arguments are rustc flags
# passed to every step (defaults to -O when none are given).
#
#   rustc-build-deploy.sh <out_dir> [rustc flags...]
#
# RUSTC names the compiler (default: rustc on PATH).
set -euo pipefail

if [ "$#" -lt 1 ]; then
	echo "usage: rustc-build-deploy.sh <out_dir> [rustc flags...]" >&2
	exit 2
fi
out=$1
shift
if [ "$#" -eq 0 ]; then
	set -- -O
fi
rustc=${RUSTC:-rustc}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../.." && pwd)

# Every runner that runs this ships rustc (GitHub-hosted ubuntu images and
# tools/ci-runner/Dockerfile). Fail loudly if absent instead of installing via apt.
if ! command -v "$rustc" >/dev/null 2>&1; then
	echo "::error::rustc-build-deploy.sh: no rustc on this runner (RUNNER_ENVIRONMENT=${RUNNER_ENVIRONMENT:-unset}), so deploy tools cannot be built; the runner image must ship one" >&2
	exit 1
fi

mkdir -p "$out"
out=$(cd "$out" && pwd)

"$rustc" --version

"$rustc" --edition 2021 --crate-type lib --crate-name vitruvian_pycompat "$@" \
	"$root/packages/pycompat/vitruvian-pycompat/src/lib.rs" -o "$out/libvitruvian_pycompat.rlib"

"$rustc" --edition 2021 --crate-type lib --crate-name shell_compat "$@" \
	"$root/tools/shell-compat/src/lib.rs" -o "$out/libshell_compat.rlib"

"$rustc" --edition 2021 --crate-type lib --crate-name pulumi_tools "$@" \
	"$root/tools/pulumi/src/lib.rs" -L "$out" \
	--extern vitruvian_pycompat="$out/libvitruvian_pycompat.rlib" \
	-o "$out/libpulumi_tools.rlib"

"$rustc" --edition 2021 "$@" "$root/tools/pulumi/src/bin/pulumi_cmd.rs" -L "$out" \
	--extern pulumi_tools="$out/libpulumi_tools.rlib" \
	-o "$out/pulumi-cmd"

"$rustc" --edition 2021 --crate-type lib --crate-name gcp_token "$@" \
	"$root/tools/gcp-token/src/lib.rs" -L "$out" \
	--extern shell_compat="$out/libshell_compat.rlib" \
	-o "$out/libgcp_token.rlib"

"$rustc" --edition 2021 "$@" "$root/tools/gcp-token/src/main.rs" -L "$out" \
	--extern shell_compat="$out/libshell_compat.rlib" \
	--extern gcp_token="$out/libgcp_token.rlib" \
	-o "$out/gcp-token"

"$rustc" --edition 2021 --crate-type lib --crate-name deploy "$@" \
	"$here/src/lib.rs" -L "$out" \
	--extern shell_compat="$out/libshell_compat.rlib" \
	--extern vitruvian_pycompat="$out/libvitruvian_pycompat.rlib" \
	-o "$out/libdeploy.rlib"

"$rustc" --edition 2021 "$@" "$here/src/main.rs" -L "$out" \
	--extern shell_compat="$out/libshell_compat.rlib" \
	--extern deploy="$out/libdeploy.rlib" \
	-o "$out/cloud-run"

"$rustc" --edition 2021 --crate-type lib --crate-name vitruvian_tabs_deploy_preflight "$@" \
	"$root/tools/ci/src/vitruvian_tabs_deploy_preflight/lib.rs" -L "$out" \
	--extern shell_compat="$out/libshell_compat.rlib" \
	--extern deploy="$out/libdeploy.rlib" \
	-o "$out/libvitruvian_tabs_deploy_preflight.rlib"

"$rustc" --edition 2021 "$@" "$root/tools/ci/src/vitruvian_tabs_deploy_preflight/main.rs" -L "$out" \
	--extern shell_compat="$out/libshell_compat.rlib" \
	--extern vitruvian_tabs_deploy_preflight="$out/libvitruvian_tabs_deploy_preflight.rlib" \
	-o "$out/vitruvian_tabs_deploy_preflight"

for bin in gcp-token pulumi-cmd cloud-run vitruvian_tabs_deploy_preflight; do
	if [ ! -f "$out/$bin" ] || [ ! -x "$out/$bin" ]; then
		echo "rustc-build-deploy.sh: rustc reported success but $out/$bin is not an executable file" >&2
		exit 1
	fi
done
