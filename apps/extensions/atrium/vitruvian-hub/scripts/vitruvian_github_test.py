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

"""Unit tests for Vitruvian Hub's vitruvian_github plugin."""

import asyncio
import importlib.util
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import types
import unittest
from unittest import mock

_UPSTREAM = Path(__file__).resolve().parent.parent / "upstream"
_PLUGIN_DIR = _UPSTREAM / "plugins" / "vitruvian_github"


class _HTTPError(Exception):
    pass


class _HTTPForbidden(_HTTPError):
    pass


class _HTTPBadRequest(_HTTPError):
    pass


def _load_plugin_module():
    saved = {name: sys.modules.get(name) for name in list(sys.modules)}

    aiohttp_web = types.ModuleType("aiohttp.web")
    aiohttp_web.HTTPForbidden = _HTTPForbidden
    aiohttp_web.HTTPBadRequest = _HTTPBadRequest
    aiohttp_web.json_response = lambda data, status=200, **_kw: {
        "status": status,
        "data": data,
    }
    aiohttp_mod = types.ModuleType("aiohttp")
    aiohttp_mod.web = aiohttp_web
    sys.modules["aiohttp"] = aiohttp_mod
    sys.modules["aiohttp.web"] = aiohttp_web

    dashhub_pkg = types.ModuleType("dashhub")
    dashhub_api = types.ModuleType("dashhub.api")

    class _Plugin:
        def __init__(self, host=None, folder=None):
            self.host = host
            self.folder = folder
            self.config = {}
            self.error = None
            self.published = []
            self.kicked = 0

        def publish(self, state, part=None):
            self.published.append(state)

        def refresh(self):
            self.kicked += 1

    dashhub_api.Plugin = _Plugin
    dashhub_api.field = lambda key, label, **extra: {
        "key": key,
        "label": label,
        **extra,
    }
    sys.modules["dashhub"] = dashhub_pkg
    sys.modules["dashhub.api"] = dashhub_api

    spec = importlib.util.spec_from_file_location(
        "vitruvian_github_plugin", _PLUGIN_DIR / "plugin.py"
    )
    mod = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    spec.loader.exec_module(mod)

    for name in list(sys.modules):
        if name not in saved and (
            name.startswith("aiohttp") or name.startswith("dashhub")
        ):
            sys.modules.pop(name, None)
    for name, orig in saved.items():
        if orig is not None:
            sys.modules[name] = orig
    return mod


MOD = _load_plugin_module()


def _pr_node(
    number,
    repo="acme/widgets",
    rollup=None,
    queue=None,
    merge="CLEAN",
    updated="2026-12-09T10:00:00Z",
):
    return {
        "number": number,
        "title": f"Change {number}",
        "url": f"https://github.com/{repo}/pull/{number}",
        "isDraft": False,
        "updatedAt": updated,
        "reviewDecision": "REVIEW_REQUIRED",
        "mergeStateStatus": merge,
        "repository": {"nameWithOwner": repo},
        "author": {"login": "octocat"},
        "mergeQueueEntry": queue,
        "commits": {"nodes": [{"commit": {"statusCheckRollup": rollup}}]},
    }


FAILING_ROLLUP = {
    "state": "FAILURE",
    "contexts": {
        "nodes": [
            {
                "__typename": "CheckRun",
                "name": "lint",
                "status": "COMPLETED",
                "conclusion": "SUCCESS",
                "detailsUrl": "https://github.com/acme/widgets/runs/1",
                "checkSuite": {
                    "workflowRun": {
                        "databaseId": 111,
                        "url": "https://github.com/acme/widgets/actions/runs/111",
                    }
                },
            },
            {
                "__typename": "CheckRun",
                "name": "test",
                "status": "COMPLETED",
                "conclusion": "FAILURE",
                "detailsUrl": "https://github.com/acme/widgets/runs/2",
                "checkSuite": {
                    "workflowRun": {
                        "databaseId": 222,
                        "url": "https://github.com/acme/widgets/actions/runs/222",
                    }
                },
            },
            {
                "__typename": "StatusContext",
                "context": "ci/legacy",
                "state": "ERROR",
                "targetUrl": "https://ci.example/1",
            },
        ]
    },
}

RESPONSE = {
    "data": {
        "viewer": {"login": "octocat"},
        "authored": {
            "nodes": [
                _pr_node(1, rollup=FAILING_ROLLUP, updated="2026-12-09T09:00:00Z"),
                _pr_node(
                    2,
                    rollup={"state": "SUCCESS", "contexts": {"nodes": []}},
                    queue={"state": "QUEUED", "position": 2},
                    updated="2026-12-09T11:00:00Z",
                ),
                {"not": "a pull request"},
            ]
        },
        "review": {
            "nodes": [
                _pr_node(7, repo="acme/api", rollup=None, merge="BLOCKED"),
                _pr_node(
                    1, rollup=FAILING_ROLLUP
                ),  # duplicate of an authored PR: dropped
            ]
        },
    }
}


def _req(role="control", origin=None, host="127.0.0.1:45286", body=None):
    headers = {} if origin is None else {"Origin": origin}

    async def _json():
        if isinstance(body, Exception):
            raise body
        return body if body is not None else {}

    return types.SimpleNamespace(
        headers=headers,
        host=host,
        get=lambda k: role if k == "role" else None,
        json=_json,
    )


class _FakeProc:
    def __init__(self, returncode=0, stdout=b"", stderr=b""):
        self.returncode = returncode
        self._out = (stdout, stderr)

    async def communicate(self):
        return self._out

    async def wait(self):
        return self.returncode

    def kill(self):
        pass


class ParseTest(unittest.TestCase):
    def test_graphql_response_becomes_state(self):
        state = MOD.parse_graphql(RESPONSE)
        self.assertEqual(state["status"], "ok")
        self.assertEqual(state["viewer"], "octocat")
        self.assertEqual(
            [p["id"] for p in state["prs"]],
            ["acme/widgets#2", "acme/widgets#1", "acme/api#7"],
        )
        self.assertEqual(
            (state["authored_count"], state["review_count"], state["failing_count"]),
            (2, 1, 1),
        )

        failing = state["prs"][1]
        self.assertEqual(failing["checks"], "failure")
        self.assertEqual(failing["failed_run_id"], 222)
        self.assertEqual([f["name"] for f in failing["failing"]], ["test", "ci/legacy"])

        queued = state["prs"][0]
        # position is passed through unchanged: GitHub already counts from 1.
        self.assertEqual(queued["queue"], {"state": "QUEUED", "position": 2})
        self.assertEqual(queued["checks"], "success")
        self.assertIsNone(queued["failed_run_id"])

        review = state["prs"][2]
        self.assertEqual(review["role"], "review")
        self.assertEqual(review["checks"], "none")
        self.assertEqual(review["merge_state"], "BLOCKED")

    def test_graphql_errors_without_data_are_an_error_state(self):
        state = MOD.parse_graphql({"errors": [{"message": "Something broke"}]})
        self.assertEqual(
            state, {"status": "error", "error": "Something broke", "prs": []}
        )
        self.assertEqual(MOD.parse_graphql(None)["status"], "error")

    def test_non_github_urls_are_dropped(self):
        node = _pr_node(3)
        node["url"] = "javascript:alert(1)"
        state = MOD.parse_graphql(
            {"data": {"authored": {"nodes": [node]}, "review": {"nodes": []}}}
        )
        self.assertEqual(state["prs"][0]["url"], "")

    def test_search_args_are_argv_with_validated_filters(self):
        repos = MOD.clean_repos(
            ["acme/widgets", "bad repo; rm -rf /", "acme/widgets", "acme/api"]
        )
        self.assertEqual(repos, ["acme/widgets", "acme/api"])
        self.assertEqual(MOD.clean_login("octo-cat"), "octo-cat")
        self.assertEqual(MOD.clean_login("x author:evil"), "@me")
        self.assertEqual(MOD.clean_login(""), "@me")
        args = MOD.gh_args(repos, "@me")
        self.assertEqual(args[:2], ["api", "graphql"])
        self.assertIn(
            "authored=is:pr is:open archived:false author:@me repo:acme/widgets repo:acme/api",
            args,
        )
        self.assertIn(
            "review=is:pr is:open archived:false review-requested:@me repo:acme/widgets repo:acme/api",
            args,
        )
        self.assertIn("first=20", args)

    def test_failure_classification(self):
        self.assertEqual(
            MOD.classify_failure(
                "To get started with GitHub CLI, please run:  gh auth login"
            ),
            "unauthenticated",
        )
        self.assertEqual(
            MOD.classify_failure("HTTP 401: Bad credentials"), "unauthenticated"
        )
        self.assertEqual(
            MOD.classify_failure("dial tcp: lookup api.github.com: no such host"),
            "offline",
        )
        self.assertEqual(MOD.classify_failure("GraphQL: something else"), "error")


class GhBinaryTest(unittest.TestCase):
    def _exe(self, path):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("#!/bin/sh\nexit 0\n", "utf-8")
        path.chmod(0o755)
        return str(path)

    def test_resolution_order(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            configured = self._exe(root / "conf" / "gh")
            env_bin = self._exe(root / "env" / "gh")
            local = self._exe(root / "home" / ".local" / "bin" / "gh")
            with mock.patch.dict(os.environ, {"GH_BIN": env_bin}):
                self.assertEqual(
                    MOD.gh_binary(configured, home=root / "home"), configured
                )
                self.assertEqual(MOD.gh_binary("", home=root / "home"), env_bin)
                # A relative setting is ignored, never resolved against the working directory.
                self.assertEqual(MOD.gh_binary("gh", home=root / "home"), env_bin)
            with mock.patch.dict(os.environ, {"GH_BIN": ""}):
                self.assertEqual(MOD.gh_binary("", home=root / "home"), local)

    def test_missing_everywhere_is_none(self):
        with (
            tempfile.TemporaryDirectory() as tmp,
            mock.patch.dict(os.environ, {"GH_BIN": ""}),
            mock.patch.object(MOD.shutil, "which", return_value=None),
            mock.patch.object(MOD, "_executable", side_effect=lambda p: False),
        ):
            self.assertIsNone(MOD.gh_binary("", home=tmp))


class PluginTest(unittest.TestCase):
    def setUp(self):
        self.plugin = MOD.VitruvianGitHub(host=None, folder=_PLUGIN_DIR)
        asyncio.run(self.plugin.start())

    def test_missing_cli_publishes_fallback_state(self):
        with mock.patch.object(MOD, "gh_binary", return_value=None):
            asyncio.run(self.plugin.poll())
        self.assertEqual(
            self.plugin.published[-1], {"status": "missing_cli", "prs": []}
        )

    def test_unauthenticated_and_ok_fetch(self):
        calls = []

        async def fake_exec(*argv, **kwargs):
            calls.append((argv, kwargs))
            return _FakeProc(
                1,
                b"",
                b"error: To get started with GitHub CLI, please run:  gh auth login\n",
            )

        with (
            mock.patch.object(MOD, "gh_binary", return_value="/opt/homebrew/bin/gh"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", fake_exec),
        ):
            state = asyncio.run(self.plugin._fetch())
        self.assertEqual(state["status"], "unauthenticated")
        self.assertEqual(calls[0][0][0], "/opt/homebrew/bin/gh")
        self.assertNotIn("shell", calls[0][1])

        async def ok_exec(*argv, **kwargs):
            return _FakeProc(0, json.dumps(RESPONSE).encode(), b"")

        with (
            mock.patch.object(MOD, "gh_binary", return_value="/opt/homebrew/bin/gh"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", ok_exec),
        ):
            asyncio.run(self.plugin.poll())
        self.assertEqual(self.plugin.published[-1]["status"], "ok")

    def test_partial_graphql_errors_keep_data(self):
        payload = dict(RESPONSE, errors=[{"message": "one repo was not readable"}])

        async def exec_(*argv, **kwargs):
            return _FakeProc(
                1, json.dumps(payload).encode(), b"GraphQL: one repo was not readable"
            )

        with (
            mock.patch.object(MOD, "gh_binary", return_value="/usr/local/bin/gh"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", exec_),
        ):
            state = asyncio.run(self.plugin._fetch())
        self.assertEqual(state["status"], "ok")
        self.assertEqual(len(state["prs"]), 3)

    def test_interval_setting_is_clamped(self):
        self.plugin.config = {"interval": 5}
        asyncio.run(self.plugin.configure())
        self.assertEqual(self.plugin.interval, MOD.MIN_INTERVAL)
        self.plugin.config = {"interval": "600"}
        asyncio.run(self.plugin.configure())
        self.assertEqual(self.plugin.interval, 600)
        self.plugin.config = {"interval": "soon"}
        asyncio.run(self.plugin.configure())
        self.assertEqual(self.plugin.interval, MOD.DEFAULT_INTERVAL)

    def test_redact_hides_repo_title_people_and_links(self):
        state = MOD.parse_graphql(RESPONSE)
        redacted = self.plugin.redact("vitruvian_github", state)
        self.assertNotIn("viewer", redacted)
        blob = json.dumps(redacted)
        for secret in (
            "acme",
            "octocat",
            "Change 1",
            "https://",
            "222",
            "lint",
            "ci/legacy",
        ):
            self.assertNotIn(secret, blob)
        self.assertEqual(redacted["failing_count"], 1)
        self.assertEqual(
            [p["checks"] for p in redacted["prs"]], ["success", "failure", "none"]
        )
        self.assertTrue(all(p["redacted"] for p in redacted["prs"]))
        # The original state is untouched and other keys pass through.
        self.assertEqual(state["viewer"], "octocat")
        self.assertEqual(
            self.plugin.redact("vitruvian_github_other", {"x": 1}), {"x": 1}
        )

    def test_actions_require_control_role_and_matching_origin(self):
        for route in (
            self.plugin.refresh_route,
            self.plugin.rerun_route,
            self.plugin.open_route,
        ):
            with self.assertRaises(_HTTPForbidden, msg=f"{route.__name__} view"):
                asyncio.run(route(_req(role="view")))
            with self.assertRaises(_HTTPForbidden, msg=f"{route.__name__} none"):
                asyncio.run(route(_req(role=None)))
            with self.assertRaises(_HTTPForbidden, msg=f"{route.__name__} origin"):
                asyncio.run(route(_req(role="admin", origin="http://evil.example")))

    def test_rerun_only_runs_a_listed_failing_run_as_argv(self):
        self.plugin._last = MOD.parse_graphql(RESPONSE)
        calls = []

        async def fake_exec(*argv, **kwargs):
            calls.append(argv)
            return _FakeProc(0, b"", b"")

        with (
            mock.patch.object(MOD, "gh_binary", return_value="/opt/homebrew/bin/gh"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", fake_exec),
        ):
            unknown = asyncio.run(
                self.plugin.rerun_route(_req(body={"id": "evil/repo#1"}))
            )
            passing = asyncio.run(
                self.plugin.rerun_route(_req(body={"id": "acme/widgets#2"}))
            )
            ok = asyncio.run(
                self.plugin.rerun_route(
                    _req(
                        role="admin",
                        origin="http://127.0.0.1:45286",
                        body={"id": "acme/widgets#1"},
                    )
                )
            )
        self.assertEqual(unknown["status"], 404)
        self.assertEqual(passing["status"], 404)
        self.assertEqual(ok, {"status": 200, "data": {"ok": True}})
        self.assertEqual(
            calls,
            [
                (
                    "/opt/homebrew/bin/gh",
                    "run",
                    "rerun",
                    "222",
                    "--failed",
                    "--repo",
                    "acme/widgets",
                )
            ],
        )
        self.assertEqual(self.plugin.kicked, 1)

    def test_rerun_without_gh_reports_missing_cli(self):
        self.plugin._last = MOD.parse_graphql(RESPONSE)
        with mock.patch.object(MOD, "gh_binary", return_value=None):
            res = asyncio.run(
                self.plugin.rerun_route(_req(body={"id": "acme/widgets#1"}))
            )
        self.assertEqual(res["status"], 503)
        self.assertEqual(res["data"]["error"], "missing_cli")

    def test_bad_body_is_rejected(self):
        with self.assertRaises(_HTTPBadRequest):
            asyncio.run(self.plugin.rerun_route(_req(body=ValueError("not json"))))
        with self.assertRaises(_HTTPBadRequest):
            asyncio.run(self.plugin.open_route(_req(body=["id"])))

    def test_open_only_opens_listed_github_urls(self):
        self.plugin._last = MOD.parse_graphql(RESPONSE)
        calls = []

        async def fake_exec(*argv, **kwargs):
            calls.append(argv)
            return _FakeProc(0)

        with (
            mock.patch.object(MOD.sys, "platform", "darwin"),
            mock.patch.object(MOD.asyncio, "create_subprocess_exec", fake_exec),
        ):
            unknown = asyncio.run(
                self.plugin.open_route(_req(body={"id": "acme/widgets#99"}))
            )
            ok = asyncio.run(self.plugin.open_route(_req(body={"id": "acme/api#7"})))
        self.assertEqual(unknown["status"], 404)
        self.assertEqual(ok["data"], {"ok": True})
        self.assertEqual(
            calls, [("/usr/bin/open", "https://github.com/acme/api/pull/7")]
        )


class HostVisibleTest(unittest.TestCase):
    """Patch 009: view-only screens reach redact() even when the extension id contains "_"."""

    def test_visible_routes_underscore_ids_to_their_plugin(self):
        source = (_UPSTREAM / "server" / "dashhub" / "host.py").read_text("utf-8")
        start = source.index("    def visible(self, data, role, commands=True):")
        end = min(
            source.index(m, start + 1)
            for m in ("\n    def ", "\n    @")
            if m in source[start + 1 :]
        )
        import types as _types

        namespace = {"screens": _types.SimpleNamespace(others=lambda d: d)}
        exec("class Host:\n" + source[start:end], namespace)  # noqa: S102 - our own vendored source
        host = namespace["Host"]()

        class _Media:
            def redact(self, key, value):
                return "media-redacted"

        plugin = MOD.VitruvianGitHub(host=None, folder=_PLUGIN_DIR)
        host.plugins = {"vitruvian_github": plugin, "media": _Media()}
        state = {
            "vitruvian_github": MOD.parse_graphql(RESPONSE),
            "media_lyrics": {"line": "la"},
            "orphan": {"x": 1},
        }
        seen = host.visible(state, "view")
        self.assertNotIn("acme", json.dumps(seen["vitruvian_github"]))
        self.assertEqual(seen["media_lyrics"], "media-redacted")
        self.assertEqual(seen["orphan"], {"x": 1})
        self.assertIs(host.visible(state, "control"), state)


class FilesTest(unittest.TestCase):
    def test_translation_keys_exist_in_en_and_fr(self):
        widget = (_PLUGIN_DIR / "widget.js").read_text("utf-8")
        plugin_py = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        en = json.loads((_PLUGIN_DIR / "locales" / "en.json").read_text("utf-8"))
        fr = json.loads((_PLUGIN_DIR / "locales" / "fr.json").read_text("utf-8"))
        keys = set(
            re.findall(r'"(vitruvian_github\.[a-z0-9_]+)"', widget + "\n" + plugin_py)
        ) - {"vitruvian_github.prs"}
        keys |= {
            f"vitruvian_github.checks_{s}"
            for s in ("success", "failure", "pending", "none")
        }
        self.assertTrue(keys)
        for key in keys:
            self.assertIn(key, en, f"missing {key} in en.json")
            self.assertIn(key, fr, f"missing {key} in fr.json")
        self.assertEqual(set(en), set(fr))

    def test_queue_position_is_shown_as_is(self):
        # GitHub's MergeQueueEntry.position is already 1-based (1 = next to
        # merge), so the widget must not add one before showing it.
        widget = (_PLUGIN_DIR / "widget.js").read_text("utf-8")
        self.assertIn("queue.position", widget)
        self.assertIsNone(re.search(r"queue\.position\s*\+\s*1", widget))

    def test_plugin_shape(self):
        cls = MOD.VitruvianGitHub
        self.assertEqual(cls.id, "vitruvian_github")
        self.assertEqual(cls.category, "agents")
        self.assertTrue(cls.opt_in)
        self.assertEqual(
            {f["key"] for f in cls.settings},
            {"repos", "author_filter", "gh_bin", "interval"},
        )
        self.assertEqual(cls.widgets[0]["type"], "vitruvian_github.prs")

    def test_no_shell_in_plugin(self):
        source = (_PLUGIN_DIR / "plugin.py").read_text("utf-8")
        self.assertNotIn("shell=True", source)
        self.assertNotIn("create_subprocess_shell", source)
        self.assertNotIn("os.system", source)


if __name__ == "__main__":
    unittest.main()
