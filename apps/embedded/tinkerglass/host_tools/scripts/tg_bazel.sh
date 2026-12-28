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

# Hermetic Bazel runner for apps/embedded/tinkerglass targets:
#   tg_bazel.sh bundle <pkg_dir> <out_zip> <out_bundle_json>
#   tg_bazel.sh web <pkg_dir> <bundle_zip> <out_web_tar>
#   tg_bazel.sh release_zip <pkg_dir> <bundle_zip> <web_tar> <out_zip> <out_sha256>
#   tg_bazel.sh test <pkg_dir>
#   tg_bazel.sh tg <args...>
#
# Resolves Bazel's hermetic Node (@nodejs_toolchains), @pnpm, and @androidndk
# without relying on host ANDROID_NDK_HOME or global node/pnpm installs.
set -euo pipefail

PKG_REL="apps/embedded/tinkerglass"

resolve_node() {
  local raw="${TG_NODE:-}"
  if [[ -z "$raw" ]]; then
    echo "tg_bazel: TG_NODE is unset" >&2
    exit 1
  fi
  local rf="${RUNFILES_DIR:-${0}.runfiles}"
  local cand
  for cand in \
    "$raw" \
    "$rf/${raw#external/}" \
    "${TEST_SRCDIR:-}/${raw#external/}" \
    "$(pwd)/$raw"; do
    if [[ -n "$cand" && -x "$cand" ]]; then
      cd "$(dirname "$cand")" && pwd -P
      return 0
    fi
  done
  echo "tg_bazel: cannot locate node executable from TG_NODE=$raw" >&2
  exit 1
}

resolve_pnpm() {
  local raw="${TG_PNPM:-}"
  if [[ -z "$raw" ]]; then
    echo "tg_bazel: TG_PNPM is unset" >&2
    exit 1
  fi
  local rf="${RUNFILES_DIR:-${0}.runfiles}"
  local cand
  for cand in \
    "$raw" \
    "$rf/_main/${raw}" \
    "$rf/${raw#external/}" \
    "${TEST_SRCDIR:-}/_main/${raw}" \
    "${TEST_SRCDIR:-}/${raw#external/}" \
    "$(pwd)/$raw"; do
    if [[ -n "$cand" && -x "$cand" ]]; then
      cd "$(dirname "$cand")" && printf '%s/%s\n' "$(pwd -P)" "$(basename "$cand")"
      return 0
    fi
  done
  echo "tg_bazel: cannot locate pnpm executable from TG_PNPM=$raw" >&2
  exit 1
}

resolve_ndk() {
  local search_roots=()
  local rf="${RUNFILES_DIR:-${0}.runfiles}"
  if [[ -d "external" ]]; then
    search_roots+=("external")
  fi
  if [[ -d "$rf" ]]; then
    search_roots+=("$rf")
  fi
  if [[ -n "${TEST_SRCDIR:-}" && -d "${TEST_SRCDIR}" ]]; then
    search_roots+=("${TEST_SRCDIR}")
  fi
  local root cand clang_path ndk_rel
  for root in "${search_roots[@]}"; do
    for cand in "$root"/*androidndk*; do
      [[ -d "$cand" ]] || continue
      clang_path="$(find -L "$cand" -maxdepth 6 -path '*/toolchains/llvm/prebuilt/*/bin/clang' -print -quit 2>/dev/null || true)"
      if [[ -n "$clang_path" ]]; then
        ndk_rel="${clang_path%/toolchains/llvm/prebuilt/*/bin/clang}"
        (cd "$ndk_rel" && pwd -P)
        return 0
      fi
    done
    clang_path="$(find -L "$root" -maxdepth 7 -path '*/toolchains/llvm/prebuilt/*/bin/clang' -print -quit 2>/dev/null || true)"
    if [[ -n "$clang_path" ]]; then
      ndk_rel="${clang_path%/toolchains/llvm/prebuilt/*/bin/clang}"
      (cd "$ndk_rel" && pwd -P)
      return 0
    fi
  done
  echo "tg_bazel: cannot locate @androidndk clang in external/ or runfiles" >&2
  exit 1
}

# Strip pnpm 12's leading packageManagerDependencies YAML document so Bazel's
# pinned @pnpm (10.20.0) consumes the lockfile cleanly without switching pnpm.
prepare_lockfile() {
  local src_lock="$1"
  local dst_lock="$2"
  local doc_count
  doc_count="$(grep -c '^---$' "$src_lock" || true)"
  if [[ "$doc_count" -ge 2 ]]; then
    awk '/^---$/{c++} c>=2{print}' "$src_lock" >"$dst_lock"
  else
    cp "$src_lock" "$dst_lock"
  fi
}

install_deps() {
  local work="$1"
  local pnpm_bin="$2"
  local store_dir="${TG_PNPM_STORE:-${HOME:-/tmp}/.cache/vitruvian-tinkerglass-pnpm-store}"
  mkdir -p "$store_dir"
  prepare_lockfile "$work/pnpm-lock.yaml" "$work/pnpm-lock.yaml.tmp"
  mv "$work/pnpm-lock.yaml.tmp" "$work/pnpm-lock.yaml"

  # @pnpm is a rules_js js_binary; clear Bazel-action JS_BINARY_* overrides so
  # pnpm writes into $work/node_modules instead of chdir'ing elsewhere.
  env -u RUNFILES_DIR -u RUNFILES_MANIFEST_FILE \
    JS_BINARY__NO_CD_BINDIR=1 \
    JS_BINARY__CHDIR="$work" \
    npm_config_manage_package_manager_versions=false \
    "$pnpm_bin" --dir "$work" install --frozen-lockfile --ignore-scripts --store-dir "$store_dir" --reporter=silent
}

stage_tree() {
  local src="$1"
  local dst="$2"
  mkdir -p "$dst"
  tar -C "$src" --exclude='node_modules' --exclude='out' --exclude='host/web/build' --exclude='host/web/.svelte-kit' -chf - . | tar -xf - -C "$dst"
  chmod -R u+w "$dst"
}

sha256_file() {
  local file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    (cd "$(dirname "$file")" && sha256sum "$(basename "$file")")
  else
    (cd "$(dirname "$file")" && shasum -a 256 "$(basename "$file")")
  fi
}

cmd="${1:?usage: tg_bazel.sh <bundle|web|release_zip|test|tg> ...}"
shift

NODE_DIR="$(resolve_node)"
export PATH="$NODE_DIR:$PATH:/sbin"

case "$cmd" in
bundle)
  src_dir="$1"
  out_zip="$2"
  out_json="$3"
  pnpm_bin="$(resolve_pnpm)"
  ndk_home="$(resolve_ndk)"
  work="$(mktemp -d "${TMPDIR:-/tmp}/tg-bundle.XXXXXX")"
  trap 'rm -rf "$work"' EXIT
  stage_tree "$src_dir" "$work"
  install_deps "$work" "$pnpm_bin"
  (
    cd "$work"
    export ANDROID_NDK_HOME="$ndk_home"
    export TG_VERSION_SUFFIX="${TG_VERSION_SUFFIX:-none}"
    node bin/tg.js dev build --core-only --no-cache
  )
  built_zip="$(find "$work/out" -maxdepth 1 -name 'tinkerglass-*.zip' -print -quit)"
  if [[ -z "$built_zip" || ! -f "$work/out/bundle.json" ]]; then
    echo "tg_bazel: expected out/tinkerglass-*.zip and out/bundle.json" >&2
    exit 1
  fi
  cp "$built_zip" "$out_zip"
  cp "$work/out/bundle.json" "$out_json"
  ;;

web)
  src_dir="$1"
  bundle_zip="$2"
  out_tar="$3"
  pnpm_bin="$(resolve_pnpm)"
  bundle_abs="$(cd "$(dirname "$bundle_zip")" && pwd -P)/$(basename "$bundle_zip")"
  out_abs="$(cd "$(dirname "$out_tar")" && pwd -P)/$(basename "$out_tar")"
  work="$(mktemp -d "${TMPDIR:-/tmp}/tg-web.XXXXXX")"
  trap 'rm -rf "$work"' EXIT
  stage_tree "$src_dir" "$work"
  install_deps "$work" "$pnpm_bin"
  cp "$bundle_abs" "$work/input-bundle.zip"
  chmod 0644 "$work/input-bundle.zip"
  (
    cd "$work"
    export TG_VERSION_SUFFIX="${TG_VERSION_SUFFIX:-none}"
    node bin/tg.js web --build --bundle="$work/input-bundle.zip"
  )
  tar -C "$work/host/web/build" -cf "$out_abs" .
  ;;

release_zip)
  src_dir="$1"
  bundle_zip="$2"
  web_tar="$3"
  out_zip="$4"
  out_sha="$5"
  pnpm_bin="$(resolve_pnpm)"
  bundle_abs="$(cd "$(dirname "$bundle_zip")" && pwd -P)/$(basename "$bundle_zip")"
  web_abs="$(cd "$(dirname "$web_tar")" && pwd -P)/$(basename "$web_tar")"
  work="$(mktemp -d "${TMPDIR:-/tmp}/tg-rel.XXXXXX")"
  trap 'rm -rf "$work"' EXIT
  stage_tree "$src_dir" "$work"
  install_deps "$work" "$pnpm_bin"
  mkdir -p "$work/host/web/build" "$work/out"
  tar -xf "$web_abs" -C "$work/host/web/build"
  zip_name="$(basename "$out_zip")"
  cp "$bundle_abs" "$work/out/$zip_name"
  chmod 0644 "$work/out/$zip_name"
  (
    cd "$work"
    node host/release/pack-release.mjs "out/$zip_name"
  )
  cp "$work/out/$zip_name" "$out_zip"
  sha256_file "$out_zip" >"$out_sha"
  ;;

test)
  src_dir="$1"
  pnpm_bin="$(resolve_pnpm)"
  work="$(mktemp -d "${TMPDIR:-/tmp}/tg-test.XXXXXX")"
  trap 'rm -rf "$work"' EXIT
  stage_tree "$src_dir" "$work"
  install_deps "$work" "$pnpm_bin"
  cd "$work"
  if [[ "$(uname -s)" == "Linux" ]] && command -v gcc >/dev/null 2>&1; then
    ./node_modules/.bin/tsx --test --test-force-exit --import=./host/leftovers.ts \
      "host/**/*.test.ts" "device/**/*.test.ts" "mods/**/*.test.ts"
    bash mods/pcdisplay/bridge/tests/run.sh
  else
    # On non-Linux hosts (macOS), run host/**/*.test.ts; device Linux /proc
    # tests and Linux pcdisplay bridge tests require Linux + gcc.
    ./node_modules/.bin/tsx --test --test-force-exit --import=./host/leftovers.ts \
      "host/**/*.test.ts"
  fi
  ;;

tg)
  ws="${BUILD_WORKSPACE_DIRECTORY:-}"
  if [[ -z "$ws" ]]; then
    echo "tg_bazel: run :cli with bazel run //apps/embedded/tinkerglass:cli -- <args>" >&2
    exit 2
  fi
  ndk_home="$(resolve_ndk)"
  pkg_dir="$ws/$PKG_REL"
  if [[ ! -d "$pkg_dir/node_modules" ]]; then
    pnpm_bin="$(resolve_pnpm)"
    lock_hash="$(shasum -a 256 "$pkg_dir/pnpm-lock.yaml" 2>/dev/null | awk '{print $1}' || sha256sum "$pkg_dir/pnpm-lock.yaml" | awk '{print $1}')"
    deps_cache="${HOME:-/tmp}/.cache/vitruvian-tinkerglass-deps/$lock_hash"
    if [[ ! -d "$deps_cache/node_modules" ]]; then
      mkdir -p "$deps_cache"
      cp "$pkg_dir/package.json" "$pkg_dir/pnpm-workspace.yaml" "$pkg_dir/pnpm-lock.yaml" "$deps_cache/"
      install_deps "$deps_cache" "$pnpm_bin"
    fi
    ln -sfn "$deps_cache/node_modules" "$pkg_dir/node_modules"
  fi
  export ANDROID_NDK_HOME="$ndk_home"
  cd "$pkg_dir"
  exec node bin/tg.js "$@"
  ;;

*)
  echo "tg_bazel: unknown command '$cmd'" >&2
  exit 2
  ;;
esac
