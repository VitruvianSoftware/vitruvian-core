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

# Builds Vitruvian Userkit: each upstream with its own pinned pnpm and lockfile,
# then tools/assemble.mjs merges them into one extension.
#
#   bazel run //apps/extensions/chrome/vitruvian-userkit:build -- --out DIR [--zip FILE]
#   tools/build.sh --out DIR [--zip FILE]          # on the mirror, which has no Bazel
#
# The upstream folders are copied to a temporary directory first, so a build
# never writes node_modules or dist into the source tree.
set -euo pipefail

pkg="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/.." && pwd)"
out=""
zip=""
while [ $# -gt 0 ]; do
	case "$1" in
	--out)
		out="$2"
		shift 2
		;;
	--zip)
		zip="$2"
		shift 2
		;;
	*)
		echo "build.sh: unknown argument $1" >&2
		exit 2
		;;
	esac
done
[ -n "$out" ] || {
	echo "build.sh: --out DIR is required" >&2
	exit 2
}
# `bazel run` starts in the runfiles tree; resolve relative paths against where it was invoked.
base="${BUILD_WORKING_DIRECTORY:-$PWD}"
case "$out" in /*) ;; *) out="$base/$out" ;; esac
case "$zip" in "" | /*) ;; *) zip="$base/$zip" ;; esac

need_node=25
have_node="$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0)"
if [ "$have_node" -lt "$need_node" ]; then
	echo "build.sh: Node.js $need_node or newer is needed (Violentmonkey's engines field); found ${have_node}." >&2
	exit 1
fi

version="$(node -p 'Object.values(require(process.argv[1]))[0]' "$pkg/.release-please-manifest.json")"
[ "$version" != "0.0.0" ] || version="0.0.1"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# pnpm at exactly the version the upstream's package.json pins (packageManager).
pnpm_of() { node -p 'require(process.argv[1]).packageManager.split("+")[0]' "$1/package.json"; }

build_upstream() {
	local id="$1" src="$2"
	shift 2
	echo "== $id"
	cp -a "$src" "$work/$id"
	local pm
	pm="$(pnpm_of "$work/$id")"
	(cd "$work/$id" && npx --yes "$pm" install --frozen-lockfile --ignore-scripts && "$@")
}

# Stylus writes to dist/ instead of dist-chrome-mv3/ when GITHUB_ACTIONS is set
# (tools/webpack.vars.js), so build it without, for one output folder everywhere.
build_upstream stylus "$pkg/upstream-stylus" env -u GITHUB_ACTIONS node tools/build.js build chrome mv3
build_upstream violentmonkey "$pkg/upstream-violentmonkey" \
	npx --yes "$(pnpm_of "$pkg/upstream-violentmonkey")" run build:mv3

stylus_dist="$work/stylus/dist-chrome-mv3"
vm_dist="$work/violentmonkey/dist-mv3"
for dist in "$stylus_dist" "$vm_dist"; do
	if [ ! -f "$dist/manifest.json" ]; then
		echo "build.sh: expected an extension build in $dist, but it has no manifest.json." >&2
		echo "  The upstream build may have moved its output folder; found:" >&2
		find "$(dirname "$dist")" -maxdepth 2 -name manifest.json -not -path '*/node_modules/*' -not -path '*/src/*' >&2 || true
		exit 1
	fi
done

# The Vitruvian design system: Copybara exports packages/design-system/web/src
# to vendor/design-system on the mirror; in the monorepo it is read in place.
design_system="$pkg/vendor/design-system"
[ -d "$design_system" ] || design_system="$pkg/../../../../packages/design-system/web/src"
if [ ! -f "$design_system/tokens.css" ]; then
	echo "build.sh: no Vitruvian design system at vendor/design-system or packages/design-system/web/src." >&2
	exit 1
fi

node "$pkg/tools/assemble.mjs" --out "$out" --version "$version" \
	--dist "stylus=$stylus_dist" \
	--dist "vm=$vm_dist" \
	--design-system "$design_system"
node "$pkg/tools/notices.mjs" --out "$out" \
	--upstream "Stylus=$work/stylus" \
	--upstream "Violentmonkey=$work/violentmonkey"
cp "$pkg/LICENSE" "$out/LICENSE"

if [ -n "$zip" ]; then
	rm -f "$zip"
	(cd "$out" && python3 -c '
import os, sys, zipfile
with zipfile.ZipFile(sys.argv[1], "w", zipfile.ZIP_DEFLATED) as z:
    for root, _, files in sorted(os.walk(".")):
        for f in sorted(files):
            p = os.path.join(root, f)
            z.write(p, os.path.relpath(p, "."))
' "$zip")
	(cd "$(dirname "$zip")" && sha256sum "$(basename "$zip")" >"$(basename "$zip").sha256")
	echo "wrote $zip and $zip.sha256"
fi
echo "Vitruvian Userkit $version in $out"
