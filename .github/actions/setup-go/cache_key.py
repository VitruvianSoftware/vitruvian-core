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

"""Compute exact actions/setup-go v7.1.0 cache keys and Go cache paths."""

from __future__ import annotations

import argparse
import hashlib
import os
import platform as py_platform
import re
import subprocess
import sys
from pathlib import Path
from typing import Iterable

DEFAULT_DEPENDENCY_PATH = "go.mod"

GO_VERSION_RE = re.compile(r"^[0-9]+\.[0-9]+(\.[0-9]+)?([a-z0-9.]*)?$")

VALID_MODES = frozenset({"auto", "restore", "save"})

# `go 1.26.10` or `toolchain go1.26.10` in a go.mod. Only a full x.y.z version:
# actions/setup-go resolves a bare `go 1.26` to the newest 1.26.x it can find
# online, which a job that installs nothing cannot reproduce.
GO_DIRECTIVE_RE = re.compile(r"^go\s+([0-9]+\.[0-9]+\.[0-9]+)\s*(?://.*)?$")
TOOLCHAIN_DIRECTIVE_RE = re.compile(
    r"^toolchain\s+go([0-9]+\.[0-9]+\.[0-9]+)\s*(?://.*)?$"
)

RUNNER_ARCH_TO_NODE = {
    "X64": "x64",
    "ARM64": "arm64",
    "X86": "ia32",
    "ARM": "arm",
}

MACHINE_TO_NODE = {
    "x86_64": "x64",
    "amd64": "x64",
    "arm64": "arm64",
    "aarch64": "arm64",
    "i386": "ia32",
    "i686": "ia32",
}


def node_arch(runner_arch: str = "") -> str:
    """Map GitHub RUNNER_ARCH (or host machine) to Node process.arch."""
    key = runner_arch.strip().upper()
    if key in RUNNER_ARCH_TO_NODE:
        return RUNNER_ARCH_TO_NODE[key]
    mach = py_platform.machine().strip().lower()
    return MACHINE_TO_NODE.get(mach, mach)


def _segment_matches(pat_seg: str, name: str) -> bool:
    """Match one path segment with `*` and `?` wildcards (dot=true)."""
    if pat_seg == "*":
        return True
    out = ["^"]
    i = 0
    while i < len(pat_seg):
        ch = pat_seg[i]
        if ch == "*":
            out.append(".*")
        elif ch == "?":
            out.append(".")
        elif ch == "[" and "]" in pat_seg[i + 1 :]:
            end = pat_seg.index("]", i + 1)
            cls = pat_seg[i + 1 : end]
            if cls.startswith("!"):
                cls = "^" + cls[1:]
            out.append(f"[{cls}]")
            i = end
        else:
            out.append(re.escape(ch))
        i += 1
    out.append("$")
    return re.match("".join(out), name) is not None


def _match_segments(pat_segs: list[str], rel_segs: list[str]) -> bool:
    """Match segment list `pat_segs` (with `**`) against `rel_segs`."""
    pi = 0
    ri = 0
    star_pi: int | None = None
    star_ri = 0
    while ri < len(rel_segs):
        if pi < len(pat_segs) and pat_segs[pi] == "**":
            star_pi = pi
            star_ri = ri
            pi += 1
        elif pi < len(pat_segs) and _segment_matches(pat_segs[pi], rel_segs[ri]):
            pi += 1
            ri += 1
        elif star_pi is not None:
            pi = star_pi + 1
            star_ri += 1
            ri = star_ri
        else:
            return False
    while pi < len(pat_segs) and pat_segs[pi] == "**":
        pi += 1
    return pi == len(pat_segs)


def _has_wildcard(segment: str) -> bool:
    return any(ch in segment for ch in ("*", "?", "["))


def _parse_patterns(patterns_text: str) -> list[tuple[bool, list[str]]]:
    parsed: list[tuple[bool, list[str]]] = []
    for raw in patterns_text.replace("\r\n", "\n").replace("\r", "\n").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        negate = line.startswith("!")
        pat = line[1:] if negate else line
        pat = pat.replace("\\", "/")
        segs = [s for s in pat.split("/") if s and s != "."]
        if segs:
            parsed.append((negate, segs))
    return parsed


def _search_paths(
    patterns: list[tuple[bool, list[str]]], workspace: Path
) -> list[Path]:
    """Match `@actions/glob` `getSearchPaths`: unique non-descendant prefixes in order."""
    candidates: list[Path] = []
    for negate, segs in patterns:
        if negate:
            continue
        static: list[str] = []
        for seg in segs:
            if _has_wildcard(seg):
                break
            static.append(seg)
        sp = workspace.joinpath(*static) if static else workspace
        candidates.append(sp)

    candidate_strs = {os.path.normpath(str(c)) for c in candidates}
    result: list[Path] = []
    seen_included: set[str] = set()
    for sp in candidates:
        norm = os.path.normpath(str(sp))
        if norm in seen_included:
            continue
        has_ancestor = False
        parent = os.path.dirname(norm)
        while parent != norm:
            if parent in candidate_strs:
                has_ancestor = True
                break
            cur = parent
            parent = os.path.dirname(cur)
            if cur == parent:
                break
        if not has_ancestor:
            seen_included.add(norm)
            result.append(sp)
    return result


def _matches_any(rel_segs: list[str], patterns: list[tuple[bool, list[str]]]) -> bool:
    matched = False
    for negate, pat_segs in patterns:
        if _match_segments(pat_segs, rel_segs):
            matched = not negate
    return matched


def _partial_match(rel_segs: list[str], patterns: list[tuple[bool, list[str]]]) -> bool:
    for negate, pat_segs in patterns:
        if negate:
            continue
        # Any prefix of pat_segs up to `**` or matching len(rel_segs)
        if "**" in pat_segs:
            idx = pat_segs.index("**")
            if len(rel_segs) >= idx:
                if _match_segments(pat_segs[:idx], rel_segs[:idx]):
                    return True
            else:
                if _match_segments(pat_segs[: len(rel_segs)], rel_segs):
                    return True
        elif len(rel_segs) <= len(pat_segs):
            if _match_segments(pat_segs[: len(rel_segs)], rel_segs):
                return True
    return False


def _walk_dfs(
    search_path: Path, workspace: Path, patterns: list[tuple[bool, list[str]]]
) -> Iterable[Path]:
    """Walk `search_path` in `@actions/glob` DFS entry order."""
    stack = [search_path]
    while stack:
        item = stack.pop()
        try:
            st = os.lstat(item)
        except OSError:
            continue
        try:
            rel = item.relative_to(workspace)
            rel_segs = list(rel.parts)
        except ValueError:
            rel_segs = []

        if rel_segs:
            is_match = _matches_any(rel_segs, patterns)
            is_partial = is_match or _partial_match(rel_segs, patterns)
            if not is_match and not is_partial:
                continue

        if os.path.isdir(item):
            if rel_segs and not (
                _matches_any(rel_segs, patterns) or _partial_match(rel_segs, patterns)
            ):
                continue
            try:
                children = sorted(os.listdir(item))
            except OSError:
                continue
            for name in reversed(children):
                stack.append(item / name)
        elif os.path.isfile(item):
            if rel_segs and _matches_any(rel_segs, patterns):
                yield item


def hash_file_contents_in_order(contents: Iterable[bytes]) -> str:
    """Compute `@actions/glob` `hashFiles` double-SHA-256 over ordered file bytes."""
    outer = hashlib.sha256()
    count = 0
    for data in contents:
        outer.update(hashlib.sha256(data).digest())
        count += 1
    return outer.hexdigest() if count > 0 else ""


def glob_hash_files(patterns_text: str, workspace: Path) -> tuple[str, int]:
    """Compute `@actions/glob` `hashFiles()` digest for `patterns_text` under `workspace`."""
    resolved_ws = workspace.resolve()
    patterns = _parse_patterns(patterns_text)
    if not patterns:
        return "", 0

    outer = hashlib.sha256()
    count = 0
    for sp in _search_paths(patterns, workspace):
        for matched in _walk_dfs(sp, workspace, patterns):
            try:
                resolved = matched.resolve()
                resolved.relative_to(resolved_ws)
            except (OSError, ValueError):
                continue
            if not resolved.is_file():
                continue
            outer.update(hashlib.sha256(resolved.read_bytes()).digest())
            count += 1
    return (outer.hexdigest(), count) if count > 0 else ("", 0)


def build_cache_key(
    runner_os: str,
    arch: str,
    image_os: str | None,
    go_version: str,
    file_hash: str,
) -> str:
    """Construct the exact `actions/setup-go` v7.1.0 cache primary key."""
    linux_version = (
        f"{image_os if image_os is not None else 'undefined'}-"
        if runner_os == "Linux"
        else ""
    )
    return f"setup-go-{runner_os}-{arch}-{linux_version}go-{go_version}-{file_hash}"


def resolve_go_cache_paths(
    gomodcache_env: str = "", gocache_env: str = ""
) -> tuple[str, str]:
    """Return `(GOMODCACHE, GOCACHE)` in `actions/setup-go` `package-managers.ts` order."""
    gomodcache = (
        gomodcache_env.strip()
        or subprocess.check_output(["go", "env", "GOMODCACHE"], text=True).strip()
    )
    gocache = (
        gocache_env.strip()
        or subprocess.check_output(["go", "env", "GOCACHE"], text=True).strip()
    )
    return gomodcache, gocache


def default_go_cache_paths(environ: dict[str, str]) -> tuple[str, str]:
    """Return Go's own default `(GOMODCACHE, GOCACHE)` on Linux, without running `go`.

    For `install: false`, where no `go` is on PATH. Same order Go uses:
    GOMODCACHE, else the first GOPATH entry + /pkg/mod, else $HOME/go/pkg/mod;
    GOCACHE, else $XDG_CACHE_HOME/go-build, else $HOME/.cache/go-build. On a
    GitHub-hosted runner that is /home/runner/go/pkg/mod and
    /home/runner/.cache/go-build, the paths the warm jobs save from, and the
    paths are part of an actions/cache entry's identity: a different path
    string is a different cache.
    """
    home = environ.get("HOME", "").strip()
    gomodcache = environ.get("GOMODCACHE", "").strip()
    if not gomodcache:
        gopath = environ.get("GOPATH", "").strip().split(os.pathsep)[0]
        if not gopath:
            if not home:
                raise ValueError(
                    "cannot place GOMODCACHE: GOMODCACHE, GOPATH and HOME are all unset"
                )
            gopath = f"{home}/go"
        gomodcache = f"{gopath}/pkg/mod"
    gocache = environ.get("GOCACHE", "").strip()
    if not gocache:
        xdg = environ.get("XDG_CACHE_HOME", "").strip()
        if xdg:
            gocache = f"{xdg}/go-build"
        elif home:
            gocache = f"{home}/.cache/go-build"
        else:
            raise ValueError(
                "cannot place GOCACHE: GOCACHE, XDG_CACHE_HOME and HOME are all unset"
            )
    return gomodcache, gocache


def go_version_from_file(path: Path) -> str:
    """Read the exact Go version a go.mod pins: `toolchain goX.Y.Z`, else `go X.Y.Z`.

    actions/setup-go reads a go.mod the same way (toolchain first). A version
    without a patch number is refused rather than guessed.
    """
    go_version = ""
    toolchain = ""
    for raw in path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        m = TOOLCHAIN_DIRECTIVE_RE.match(line)
        if m:
            toolchain = m.group(1)
            continue
        m = GO_DIRECTIVE_RE.match(line)
        if m:
            go_version = m.group(1)
    version = toolchain or go_version
    if not version:
        raise ValueError(
            f"{path}: no `toolchain goX.Y.Z` or `go X.Y.Z` line with a full version; "
            "install: false needs the exact version the warm job installed"
        )
    return version


def validate_go_version(raw_value: str) -> str:
    """Validate GO_VERSION is a single-line Go version string."""
    if "\n" in raw_value or "\r" in raw_value:
        raise ValueError(
            f"Invalid GO_VERSION {raw_value!r}: must be a single line with no newline or carriage return"
        )
    if not raw_value or not GO_VERSION_RE.match(raw_value):
        raise ValueError(
            f"Invalid GO_VERSION {raw_value!r}: must match {GO_VERSION_RE.pattern}"
        )
    return raw_value


def validate_mode(raw_mode: str) -> str:
    """Validate SETUP_GO_MODE is one of auto, restore, or save."""
    mode = raw_mode.strip() or "auto"
    if mode not in VALID_MODES:
        raise ValueError(
            f"Invalid SETUP_GO_MODE {raw_mode!r}: expected one of auto, restore, save"
        )
    return mode


def _write_github_output(output_path: Path, values: dict[str, str]) -> None:
    with output_path.open("a", encoding="utf-8") as fh:
        for k, v in values.items():
            fh.write(f"{k}={v}\n")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Compute actions/setup-go cache key and paths"
    )
    parser.add_argument(
        "--github-output", required=True, help="Path to GITHUB_OUTPUT file"
    )
    args = parser.parse_args(argv)

    workspace = Path(os.environ.get("GITHUB_WORKSPACE") or ".").resolve()
    install = os.environ.get("SETUP_GO_INSTALL", "true").strip().lower() or "true"
    try:
        mode = validate_mode(os.environ.get("SETUP_GO_MODE", ""))
        if install not in ("true", "false"):
            raise ValueError(
                f"Invalid SETUP_GO_INSTALL {install!r}: expected true or false"
            )
        if install == "false":
            # Nothing installed, so nothing ran here that could legitimately
            # fill a cache worth saving: restore only.
            if mode != "restore":
                raise ValueError("install: false needs mode: restore")
            version_file = os.environ.get("GO_VERSION_FILE", "").strip()
            if not version_file:
                raise ValueError("install: false needs go-version-file")
            go_version = validate_go_version(
                go_version_from_file(workspace / version_file)
            )
            gomodcache, gocache = default_go_cache_paths(dict(os.environ))
        else:
            go_version = validate_go_version(os.environ.get("GO_VERSION", ""))
    except (ValueError, OSError) as exc:
        print(f"::error::{exc}", file=sys.stderr)
        return 1

    dep_pattern = (
        os.environ.get("CACHE_DEPENDENCY_PATH", "").strip() or DEFAULT_DEPENDENCY_PATH
    )
    file_hash, count = glob_hash_files(dep_pattern, workspace)

    if install != "false":
        gomodcache, gocache = resolve_go_cache_paths(
            os.environ.get("GOMODCACHE_OUT", ""),
            os.environ.get("GOCACHE_OUT", ""),
        )

    if not file_hash:
        print(
            f"::warning::No dependency files matched {dep_pattern!r}; skipping Go cache restore/save",
            file=sys.stderr,
        )
        _write_github_output(
            Path(args.github_output),
            {"key": "", "gomodcache": gomodcache, "gocache": gocache},
        )
        return 0

    runner_os = os.environ.get("RUNNER_OS", "").strip()
    arch = node_arch(os.environ.get("RUNNER_ARCH", ""))
    # ImageOS is set on GitHub-hosted runners only. A self-hosted runner (the
    # homelab merge-queue pool) passes the hosted image name it stands in for,
    # so it computes the key the hosted warm job saved under.
    # Only when unset: setup-go itself renders an unset ImageOS as "undefined"
    # and an empty one as "", and the key must match it character for character.
    image_os = os.environ.get("ImageOS")
    if image_os is None:
        image_os = os.environ.get("IMAGE_OS_FALLBACK") or None
    key = build_cache_key(runner_os, arch, image_os, go_version, file_hash)

    print(f"Go cache key ({count} dependency file(s)): {key}")
    _write_github_output(
        Path(args.github_output),
        {"key": key, "gomodcache": gomodcache, "gocache": gocache},
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
