# Copyright (c) 2026 VitruvianSoftware
# SPDX-License-Identifier: MIT

"""Tests for warm_save_gate.py: skip warm-macos-save only on a certain hit."""

import os
import sys
import urllib.parse

import pytest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

import warm_save_gate as gate

API = "https://api.github.com"
REPO = "o/r"
MAIN = "refs/heads/main"
REPO_KEY = "setup-bazel-1-darwin-arm64-repository-full-aaa"
GOMOD_KEY = "bazel-gomod-1-darwin-arm64-bbb"
FORCE = [
    ".github/actions/setup-bazel/**",
    ".github/actions/bazel-repo-cache-warm/**",
    ".github/actions/bazel-repo-cache-keys/**",
    ".github/workflows/bazel-repo-cache.yaml",
]
BEFORE = "1" * 40
AFTER = "2" * 40


class FakeApi:
    """Answers the caches and compare endpoints from in-memory state."""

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
            # Like GitHub: `key` is a prefix match, `ref` an exact filter.
            hits = [
                {"key": k, "ref": r}
                for k, r in self.caches
                if k.startswith(prefix) and r == ref
            ]
            return {"total_count": len(hits), "actions_caches": hits}
        if parsed.path.startswith(f"/repos/{REPO}/compare/"):
            assert self.compare is not None, f"unexpected compare call {url}"
            return self.compare
        raise AssertionError(f"unexpected URL {url}")


def _decide(
    api, event="schedule", keys=(REPO_KEY, GOMOD_KEY), before=BEFORE, after=AFTER
):
    return gate.decide(api, API, REPO, MAIN, event, list(keys), before, after, FORCE)


BOTH = [(REPO_KEY, MAIN), (GOMOD_KEY, MAIN)]


def _compare(*names, status="ahead"):
    return {"status": status, "files": [{"filename": n} for n in names]}


def test_schedule_skips_only_when_every_key_is_on_main():
    run, reason = _decide(FakeApi(BOTH))
    assert run is False, reason


@pytest.mark.parametrize(
    "caches",
    [
        [(GOMOD_KEY, MAIN)],
        [(REPO_KEY, MAIN)],
        [],
        # A longer key with the same prefix is not this key.
        [(REPO_KEY + "0", MAIN), (GOMOD_KEY, MAIN)],
        # Only refs/heads/main entries are visible to every restore.
        [(REPO_KEY, "refs/pull/1/merge"), (GOMOD_KEY, MAIN)],
    ],
)
def test_any_missing_key_runs(caches):
    run, reason = _decide(FakeApi(caches))
    assert run is True
    assert reason.startswith("miss:")


def test_any_api_error_runs_through_main(tmp_path, monkeypatch):
    out = tmp_path / "out"
    monkeypatch.setenv("GITHUB_OUTPUT", str(out))
    api = FakeApi(BOTH, fail=OSError("HTTP Error 502"))
    assert (
        gate.main(
            [
                "--repo",
                REPO,
                "--event",
                "schedule",
                "--key",
                REPO_KEY,
                "--key",
                GOMOD_KEY,
            ],
            http_get=api,
        )
        == 0
    )
    lines = out.read_text(encoding="utf-8").splitlines()
    assert lines[0] == "run=true"
    assert "treated as a miss" in lines[1]


def test_malformed_caches_answer_runs(tmp_path, monkeypatch):
    out = tmp_path / "out"
    monkeypatch.setenv("GITHUB_OUTPUT", str(out))
    assert (
        gate.main(
            ["--repo", REPO, "--event", "schedule", "--key", REPO_KEY],
            http_get=lambda url: {"message": "Resource not accessible by integration"},
        )
        == 0
    )
    assert out.read_text(encoding="utf-8").splitlines()[0] == "run=true"


def test_missing_token_runs(tmp_path, monkeypatch):
    out = tmp_path / "out"
    monkeypatch.setenv("GITHUB_OUTPUT", str(out))
    monkeypatch.delenv("GH_TOKEN", raising=False)
    assert gate.main(["--repo", REPO, "--event", "schedule", "--key", REPO_KEY]) == 0
    assert out.read_text(encoding="utf-8").splitlines()[0] == "run=true"


def test_hit_writes_run_false(tmp_path, monkeypatch):
    out = tmp_path / "out"
    monkeypatch.setenv("GITHUB_OUTPUT", str(out))
    assert (
        gate.main(
            [
                "--repo",
                REPO,
                "--event",
                "schedule",
                "--key",
                REPO_KEY,
                "--key",
                GOMOD_KEY,
            ],
            http_get=FakeApi(BOTH),
        )
        == 0
    )
    assert out.read_text(encoding="utf-8").splitlines()[0] == "run=false"


@pytest.mark.parametrize("keys", [(), (REPO_KEY, "")])
def test_no_or_empty_key_runs(keys):
    run, _ = _decide(FakeApi(BOTH), keys=keys)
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


def test_caches_query_is_exact_and_scoped_to_main():
    api = FakeApi(BOTH)
    _decide(api)
    for url in api.urls:
        q = urllib.parse.parse_qs(urllib.parse.urlparse(url).query)
        assert q["ref"] == [MAIN]
        assert q["key"][0] in (REPO_KEY, GOMOD_KEY)


def test_path_matches():
    assert gate.path_matches("a/b/c", "a/**")
    assert not gate.path_matches("ab/c", "a/**")
    assert gate.path_matches("x.yaml", "x.yaml")
    assert not gate.path_matches("x.yaml.bak", "x.yaml")


if __name__ == "__main__":
    sys.exit(pytest.main([__file__]))
