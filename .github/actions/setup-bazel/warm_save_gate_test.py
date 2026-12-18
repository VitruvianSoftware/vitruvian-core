# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Tests for warm_save_gate.py: skip warm-macos-save only on a certain hit."""

import email.message
import http.server
import os
import sys
import threading
import urllib.error
import urllib.parse

import pytest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import warm_save_gate as gate

API = "https://api.github.com"
REPO = "o/r"
MAIN = "refs/heads/main"
REPO_KEY = "setup-bazel-1-darwin-arm64-repository-full-aaa"
GOMOD_KEY = "bazel-gomod-1-darwin-arm64-bbb"
# The live darwin entry versions on 2026-12-18: sha256 of
# "/Users/runner/.cache/bazel-{repo,gomod}|zstd-without-long|1.0".
REPO_VERSION = "f00eabe8580db70cf4bbf166ae9a5d355cd1efb769e0b84744f737422b88169b"
GOMOD_VERSION = "9ccf7b755007bdc422a6f427259e93777cccd5b66494fe3699e152ccbfa0077b"
OTHER_VERSION = "0" * 64
ENTRIES = [(REPO_KEY, REPO_VERSION), (GOMOD_KEY, GOMOD_VERSION)]
FORCE = [
    ".github/actions/setup-bazel/**",
    ".github/actions/bazel-repo-cache-warm/**",
    ".github/actions/bazel-repo-cache-keys/**",
    ".github/workflows/bazel-repo-cache.yaml",
]
BEFORE = "1" * 40
AFTER = "2" * 40
BOTH = [(REPO_KEY, MAIN, REPO_VERSION), (GOMOD_KEY, MAIN, GOMOD_VERSION)]
ARGS = [
    "--repo", REPO, "--event", "schedule",
    "--key", REPO_KEY, "--version", REPO_VERSION,
    "--key", GOMOD_KEY, "--version", GOMOD_VERSION,
]  # fmt: skip


class FakeApi:
    """Answers the caches and compare endpoints from in-memory state.

    Like GitHub: the caches `key` query is a prefix match, `ref` an exact
    filter, and results are paged by `page` and `per_page` (default 30).
    Cache entries are (key, ref, version) tuples.
    """

    def __init__(self, caches=(), compare=None, fail=None):
        self.caches = list(caches)
        self.compare = compare
        self.fail = fail
        self.urls = []

    def __call__(self, url):
        self.urls.append(url)
        if self.fail:
            raise self.fail
        parsed = urllib.parse.urlparse(url)
        if parsed.path == f"/repos/{REPO}/actions/caches":
            q = urllib.parse.parse_qs(parsed.query)
            prefix, ref = q["key"][0], q["ref"][0]
            per_page = int(q.get("per_page", ["30"])[0])
            page = int(q.get("page", ["1"])[0])
            hits = [
                {"key": k, "ref": r, "version": v}
                for k, r, v in self.caches
                if k.startswith(prefix) and r == ref
            ]
            start = (page - 1) * per_page
            return {
                "total_count": len(hits),
                "actions_caches": hits[start : start + per_page],
            }
        if parsed.path.startswith(f"/repos/{REPO}/compare/"):
            assert self.compare is not None, f"unexpected compare call {url}"
            return self.compare
        raise AssertionError(f"unexpected URL {url}")

    def pages_fetched(self, key):
        pages = []
        for u in self.urls:
            q = urllib.parse.parse_qs(urllib.parse.urlparse(u).query)
            if "/actions/caches" in u and q["key"] == [key]:
                pages.append(int(q["page"][0]))
        return pages


def _decide(api, event="schedule", entries=ENTRIES, before=BEFORE, after=AFTER):
    return gate.decide(api, API, REPO, MAIN, event, list(entries), before, after, FORCE)


def _main(tmp_path, monkeypatch, args=ARGS, http_get=None):
    out = tmp_path / "out"
    monkeypatch.setenv("GITHUB_OUTPUT", str(out))
    assert gate.main(args, http_get=http_get) == 0
    return out.read_text(encoding="utf-8").splitlines()


def _compare(*names, status="ahead"):
    return {"status": status, "files": [{"filename": n} for n in names]}


def _siblings(n):
    """`n` main entries whose keys extend REPO_KEY, so its prefix query returns them."""
    return [(f"{REPO_KEY}{i:05d}", MAIN, REPO_VERSION) for i in range(n)]


def test_schedule_skips_only_when_every_key_and_version_is_on_main():
    run, reason = _decide(FakeApi(BOTH))
    assert run is False, reason


@pytest.mark.parametrize(
    "caches",
    [
        [(GOMOD_KEY, MAIN, GOMOD_VERSION)],
        [(REPO_KEY, MAIN, REPO_VERSION)],
        [],
        # A longer key with the same prefix is not this key.
        [(REPO_KEY + "0", MAIN, REPO_VERSION), (GOMOD_KEY, MAIN, GOMOD_VERSION)],
        # Only refs/heads/main entries are visible to every restore.
        [
            (REPO_KEY, "refs/pull/1/merge", REPO_VERSION),
            (GOMOD_KEY, MAIN, GOMOD_VERSION),
        ],
        # Same key, other version (another runner home or compression):
        # actions/cache restores nothing from it, so it must be saved again.
        [(REPO_KEY, MAIN, OTHER_VERSION), (GOMOD_KEY, MAIN, GOMOD_VERSION)],
        [(REPO_KEY, MAIN, REPO_VERSION), (GOMOD_KEY, MAIN, REPO_VERSION)],
        [(REPO_KEY, MAIN, REPO_VERSION), (GOMOD_KEY, MAIN, None)],
    ],
)
def test_any_missing_key_or_version_runs(caches):
    run, reason = _decide(FakeApi(caches))
    assert run is True
    assert reason.startswith("miss:")


def test_same_key_other_version_alongside_the_right_one_is_a_hit():
    caches = [(REPO_KEY, MAIN, OTHER_VERSION)] + BOTH
    run, reason = _decide(FakeApi(caches))
    assert run is False, reason


def test_any_api_error_runs_through_main(tmp_path, monkeypatch):
    api = FakeApi(BOTH, fail=OSError("HTTP Error 502"))
    lines = _main(tmp_path, monkeypatch, http_get=api)
    assert lines[0] == "run=true"
    assert "treated as a miss" in lines[1]


def test_malformed_caches_answer_runs(tmp_path, monkeypatch):
    lines = _main(
        tmp_path,
        monkeypatch,
        http_get=lambda url: {"message": "Resource not accessible by integration"},
    )
    assert lines[0] == "run=true"


def test_missing_token_runs(tmp_path, monkeypatch):
    monkeypatch.delenv("GH_TOKEN", raising=False)
    assert _main(tmp_path, monkeypatch)[0] == "run=true"


def test_hit_writes_run_false(tmp_path, monkeypatch):
    assert _main(tmp_path, monkeypatch, http_get=FakeApi(BOTH))[0] == "run=false"


def test_key_without_its_version_argument_runs(tmp_path, monkeypatch):
    args = [
        "--repo", REPO, "--event", "schedule",
        "--key", REPO_KEY, "--key", GOMOD_KEY, "--version", GOMOD_VERSION,
    ]  # fmt: skip
    lines = _main(tmp_path, monkeypatch, args=args, http_get=FakeApi(BOTH))
    assert lines[0] == "run=true"


@pytest.mark.parametrize(
    "entries",
    [
        [],
        [(REPO_KEY, "")],
        [("", REPO_VERSION)],
        [(REPO_KEY, REPO_VERSION), (GOMOD_KEY, "")],
    ],
)
def test_no_or_empty_key_or_version_runs(entries):
    run, _ = _decide(FakeApi(BOTH), entries=entries)
    assert run is True


def test_workflow_dispatch_always_runs():
    api = FakeApi(BOTH)
    run, _ = _decide(api, event="workflow_dispatch")
    assert run is True
    assert api.urls == []


@pytest.mark.parametrize("event", ["pull_request", "merge_group", ""])
def test_unexpected_event_runs(event):
    run, _ = _decide(FakeApi(BOTH), event=event)
    assert run is True


def test_push_of_key_inputs_only_skips_on_hit():
    api = FakeApi(BOTH, compare=_compare("MODULE.bazel.lock", "apps/x/main.go"))
    run, reason = _decide(api, event="push")
    assert run is False, reason


@pytest.mark.parametrize(
    "changed",
    [
        ".github/actions/bazel-repo-cache-warm/action.yml",
        ".github/actions/bazel-repo-cache-keys/action.yml",
        ".github/actions/setup-bazel/cache_prune.py",
        ".github/workflows/bazel-repo-cache.yaml",
    ],
)
def test_push_that_changes_the_warm_logic_runs_on_hit(changed):
    api = FakeApi(BOTH, compare=_compare("MODULE.bazel.lock", changed))
    run, reason = _decide(api, event="push")
    assert run is True
    assert changed in reason


def test_push_rename_out_of_the_warm_logic_runs():
    compare = {
        "status": "ahead",
        "files": [
            {
                "filename": "docs/old-action.yml",
                "previous_filename": ".github/actions/bazel-repo-cache-warm/action.yml",
            }
        ],
    }
    run, _ = _decide(FakeApi(BOTH, compare=compare), event="push")
    assert run is True


def test_similar_path_outside_a_force_dir_does_not_force():
    api = FakeApi(
        BOTH, compare=_compare(".github/actions/setup-bazel-other/action.yml")
    )
    run, _ = _decide(api, event="push")
    assert run is False


@pytest.mark.parametrize(
    "before,compare",
    [
        ("0" * 40, _compare("README.md")),  # new branch: no before
        ("", _compare("README.md")),
        (BEFORE, _compare("README.md", status="diverged")),  # force push
        (BEFORE, _compare(*[f"f{i}" for i in range(300)])),  # truncated list
        (BEFORE, {"status": "ahead"}),  # no files list
    ],
)
def test_push_whose_files_cannot_be_listed_runs(before, compare):
    run, reason = _decide(FakeApi(BOTH, compare=compare), event="push", before=before)
    assert run is True
    assert "could not list" in reason


def test_miss_does_not_need_the_compare():
    api = FakeApi([], compare=None)
    run, _ = _decide(api, event="push")
    assert run is True
    assert not any("/compare/" in u for u in api.urls)


def test_caches_query_is_exact_scoped_to_main_and_paged_by_100():
    api = FakeApi(BOTH)
    _decide(api)
    assert api.urls
    for url in api.urls:
        q = urllib.parse.parse_qs(urllib.parse.urlparse(url).query)
        assert q["ref"] == [MAIN]
        assert q["key"][0] in (REPO_KEY, GOMOD_KEY)
        assert q["per_page"] == ["100"]


def test_exact_key_on_page_two_is_found():
    # 150 prefix siblings first: the exact key is entry 151, on page 2 of 100.
    api = FakeApi(_siblings(150) + BOTH)
    run, reason = _decide(api)
    assert run is False, reason
    assert api.pages_fetched(REPO_KEY) == [1, 2]


def test_exact_key_with_other_version_on_page_two_is_a_miss():
    api = FakeApi(_siblings(150) + [(REPO_KEY, MAIN, OTHER_VERSION), BOTH[1]])
    run, reason = _decide(api)
    assert run is True
    assert reason.startswith("miss:")
    assert api.pages_fetched(REPO_KEY) == [1, 2]


def test_a_short_page_ends_the_paging():
    # 100 siblings fill page 1 exactly; page 2 is empty, so stop there.
    api = FakeApi(_siblings(100) + [BOTH[1]])
    run, _ = _decide(api)
    assert run is True  # REPO_KEY itself is absent
    assert api.pages_fetched(REPO_KEY) == [1, 2]


def test_ten_page_cap_counts_as_a_miss_and_runs(tmp_path, monkeypatch):
    # 1,005 prefix siblings fill 10 pages of 100; the exact key is on page 11.
    api = FakeApi(_siblings(1005) + BOTH)
    lines = _main(tmp_path, monkeypatch, http_get=api)
    assert lines[0] == "run=true"
    assert "more than 10 pages" in lines[1]
    assert api.pages_fetched(REPO_KEY) == list(range(1, 11))


def test_http_error_403_from_the_real_client_runs(tmp_path, monkeypatch):
    """A real urllib.error.HTTPError(403) through main()'s own urllib client."""
    seen = []

    class Forbidden(http.server.BaseHTTPRequestHandler):
        def do_GET(self):  # noqa: N802 (http.server API)
            seen.append((self.path, self.headers.get("Authorization")))
            body = b'{"message": "Resource not accessible by integration"}'
            self.send_response(403)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, format, *args):  # noqa: A002 (http.server API)
            pass

    server = http.server.HTTPServer(("127.0.0.1", 0), Forbidden)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        monkeypatch.setenv("GH_TOKEN", "t0k")
        monkeypatch.setenv("GITHUB_API_URL", f"http://127.0.0.1:{server.server_port}")
        lines = _main(tmp_path, monkeypatch)
    finally:
        server.shutdown()
        thread.join()
    assert lines[0] == "run=true"
    assert "HTTPError" in lines[1] and "403" in lines[1], lines
    assert seen and seen[0][1] == "Bearer t0k"
    assert seen[0][0].startswith(f"/repos/{REPO}/actions/caches?")


def test_http_error_403_propagates_out_of_decide():
    """decide() must not swallow a 403 into a hit; main() turns it into run=true."""
    err = urllib.error.HTTPError(API, 403, "Forbidden", email.message.Message(), None)
    with pytest.raises(urllib.error.HTTPError):
        _decide(FakeApi(BOTH, fail=err))


def test_path_matches():
    assert gate.path_matches("a/b/c", "a/**")
    assert not gate.path_matches("ab/c", "a/**")
    assert gate.path_matches("x.yaml", "x.yaml")
    assert not gate.path_matches("x.yaml.bak", "x.yaml")


if __name__ == "__main__":
    sys.exit(pytest.main([__file__]))
