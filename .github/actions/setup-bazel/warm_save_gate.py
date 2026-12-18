# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Decide whether bazel-repo-cache.yaml's warm-macos-save needs a Mac.

warm-macos-save claims one of the five macOS runners for about 25 minutes,
even when the entries it would save already exist. The warm-macos-gate job
runs this on ubuntu first, with the darwin keys from
./.github/actions/bazel-repo-cache-keys (the same action the warm composite
reads its keys from), and the Mac job runs only when this prints run=true:

- workflow_dispatch: always (someone asked for it).
- Any key is not on refs/heads/main in the Actions caches API with exactly
  the version warm-macos-save would save it under: a miss. actions/cache
  restores only an entry whose version matches, so a same-key entry with a
  different version (another runner home or compression) restores nothing and
  must be saved again.
- A push that changed the warm logic itself (--force-path): the entries exist,
  but the offline proof they were saved with is no longer the one on main, so
  the Mac proves it again. This is the post-merge stand-in for the
  warm-macos-verify job that no longer runs on pull_request.

Everything else that goes wrong (no token, an HTTP or JSON error, a compare
that cannot be read) is a miss: run=true. The script exits 0 and always
writes `run=` to $GITHUB_OUTPUT, so a crash of the gate itself leaves the
output empty, which warm-macos-save also treats as "run".

Standard library only: it runs under the runner's python3 before anything is
installed.
"""

import argparse
import json
import os
import re
import sys
import urllib.parse
import urllib.request

ZERO_SHA = re.compile(r"^0+$")
COMPARE_FILES_CAP = 300  # GitHub's compare endpoint lists at most 300 files.
MAX_CACHE_PAGES = 10


def _http_get_json(url, token):
    req = urllib.request.Request(
        url,
        headers={
            "Accept": "application/vnd.github+json",
            "Authorization": f"Bearer {token}",
            "X-GitHub-Api-Version": "2022-11-28",
            "User-Agent": "vitruvian-warm-save-gate",
        },
    )
    with urllib.request.urlopen(req, timeout=30) as resp:  # noqa: S310 (https API URL)
        return json.loads(resp.read().decode("utf-8"))


def key_present(http_get, api, repo, key, version, ref):
    """True when an entry with exactly `key` and `version` exists on `ref`.

    The `key` query parameter is a prefix match, so the result is filtered to
    the exact key; `ref` is filtered too, because only refs/heads/main entries
    are visible to every ref that restores them; and `version`, because
    actions/cache restores nothing from an entry whose version differs.
    Running out of pages (MAX_CACHE_PAGES) raises, which the caller treats as
    a miss.
    """
    for page in range(1, MAX_CACHE_PAGES + 1):
        query = urllib.parse.urlencode(
            {"key": key, "ref": ref, "per_page": 100, "page": page}
        )
        data = http_get(f"{api}/repos/{repo}/actions/caches?{query}")
        entries = data.get("actions_caches")
        if not isinstance(entries, list):
            raise ValueError(f"caches API answer has no actions_caches list: {data!r}")
        for entry in entries:
            if (
                entry.get("key") == key
                and entry.get("ref") == ref
                and entry.get("version") == version
            ):
                return True
        if len(entries) < 100:
            return False
    raise ValueError(f"more than {MAX_CACHE_PAGES} pages of caches for prefix {key}")


def changed_files(http_get, api, repo, before, after):
    """Files changed by a push, or None when they cannot be listed in full."""
    if not before or not after or ZERO_SHA.match(before):
        return None
    data = http_get(f"{api}/repos/{repo}/compare/{before}...{after}")
    if data.get("status") not in ("ahead", "identical"):
        return None
    files = data.get("files")
    if not isinstance(files, list) or len(files) >= COMPARE_FILES_CAP:
        return None
    names = set()
    for f in files:
        for field in ("filename", "previous_filename"):
            if f.get(field):
                names.add(f[field])
    return sorted(names)


def path_matches(path, pattern):
    """`dir/**` matches anything under dir/; any other pattern matches exactly."""
    if pattern.endswith("/**"):
        return path.startswith(pattern[: -len("**")])
    return path == pattern


def decide(http_get, api, repo, ref, event, entries, before, after, force_paths):
    """Return (run, reason) for `entries`, a list of (key, version) pairs.

    Any exception from http_get propagates to the caller.
    """
    if event == "workflow_dispatch":
        return True, "workflow_dispatch always runs"
    if event not in ("push", "schedule"):
        return True, f"unexpected event {event!r}"
    if not entries or any(not k or not v for k, v in entries):
        return True, "a cache key or version is empty"
    missing = [
        f"{k} (version {v[:12]})"
        for k, v in entries
        if not key_present(http_get, api, repo, k, v, ref)
    ]
    if missing:
        return True, "miss: " + ", ".join(missing)
    if event == "push":
        files = changed_files(http_get, api, repo, before, after)
        if files is None:
            return True, f"could not list the files changed by {before}...{after}"
        touched = [f for f in files if any(path_matches(f, p) for p in force_paths)]
        if touched:
            return True, "push changed the warm logic: " + ", ".join(touched)
    return False, "hit: every key is already saved on " + ref


def _write_output(run, reason):
    reason = " ".join(reason.split())
    print(f"warm-macos-save gate: run={'true' if run else 'false'} ({reason})")
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as f:
            f.write(f"run={'true' if run else 'false'}\n")
            f.write(f"reason={reason}\n")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as f:
            f.write(f"warm-macos-save: **{'runs' if run else 'skipped'}** ({reason})\n")


def main(argv=None, http_get=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", required=True)
    parser.add_argument("--ref", default="refs/heads/main")
    parser.add_argument("--event", required=True)
    parser.add_argument("--before", default="")
    parser.add_argument("--after", default="")
    parser.add_argument("--key", action="append", default=[])
    parser.add_argument(
        "--version",
        action="append",
        default=[],
        help="cache version of the --key at the same position",
    )
    parser.add_argument("--force-path", action="append", default=[])
    args = parser.parse_args(argv)

    api = os.environ.get("GITHUB_API_URL", "https://api.github.com").rstrip("/")
    run, reason = True, "gate did not finish"
    try:
        if http_get is None:
            token = os.environ.get("GH_TOKEN", "")
            if not token:
                raise ValueError("GH_TOKEN is not set")

            def http_get(url):
                return _http_get_json(url, token)

        if len(args.key) != len(args.version):
            raise ValueError(
                f"{len(args.key)} --key but {len(args.version)} --version arguments"
            )
        run, reason = decide(
            http_get,
            api,
            args.repo,
            args.ref,
            args.event,
            list(zip(args.key, args.version)),
            args.before,
            args.after,
            args.force_path,
        )
    except Exception as exc:  # noqa: BLE001 (fail safe: any error is a miss)
        run, reason = True, f"error, treated as a miss: {type(exc).__name__}: {exc}"
    _write_output(run, reason)
    return 0


if __name__ == "__main__":
    sys.exit(main())
